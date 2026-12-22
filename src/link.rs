//! Byte streams to a device, over serial or TCP.

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use anyhow::{Result, anyhow};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_serial::{SerialPort, SerialPortBuilderExt, SerialPortType};

use crate::{debug, fl, info};

const BAUD: u32 = 115_200;

/// Maximum time to wait for a TCP connection to open.
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Stream for T {}

/// An open connection.  A task of its own reads it all the time, so that the
/// device is never blocked while the user thinks an answer over.
pub struct Link {
    writer: WriteHalf<Box<dyn Stream>>,
    incoming: UnboundedReceiver<io::Result<Vec<u8>>>,
    reader: JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Link {
    pub fn new(stream: impl Stream) -> Self {
        let (mut read, writer) = tokio::io::split(Box::new(stream) as Box<dyn Stream>);
        let (tx, incoming) = unbounded_channel();
        let reader = tokio::spawn(async move {
            let mut buf = vec![0; 4096];
            loop {
                let chunk = match read.read(&mut buf).await {
                    Ok(0) => return,
                    Ok(n) => Ok(buf[..n].to_vec()),
                    Err(e) => Err(e),
                };
                let failed = chunk.is_err();
                if tx.send(chunk).is_err() || failed {
                    return;
                }
            }
        });
        Link {
            writer,
            incoming,
            reader,
        }
    }

    pub async fn serial(path: &str) -> Result<Self> {
        info!("connecting via serial to {path}");
        let mut port = tokio_serial::new(path, BAUD).open_native_async()?;
        // Assert both DTR and RTS, as pyserial does.  DTR alone drives GPIO0
        // low through the usual ESP32 auto-reset circuit: that is the user
        // button on many boards, so the device sees a long press, and a
        // reboot in that state lands in the bootloader.  RTS alone would hold
        // it in reset, hence DTR first.
        if let Err(e) = port
            .write_data_terminal_ready(true)
            .and_then(|()| port.write_request_to_send(true))
        {
            debug!("cannot raise DTR and RTS: {e}");
        }
        Ok(Self::new(port))
    }

    pub async fn tcp(host: &str, port: u16) -> Result<Self> {
        info!("connecting via TCP to {host}:{port}");
        let stream = timeout(TCP_CONNECT_TIMEOUT, TcpStream::connect((host, port)))
            .await
            .map_err(|_| anyhow!(fl!("error-tcp-timeout")))??;
        stream.set_nodelay(true)?;
        Ok(Self::new(stream))
    }

    pub async fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.writer.write_all(bytes).await?;
        self.writer.flush().await?;
        Ok(())
    }

    /// The next bytes received; `None` if none arrive before `deadline`.
    pub async fn receive(&mut self, deadline: Instant) -> Result<Option<Vec<u8>>> {
        match timeout_at(deadline, self.incoming.recv()).await {
            Err(_) => Ok(None),
            Ok(Some(chunk)) => Ok(Some(chunk?)),
            Ok(None) => Err(anyhow!(fl!("error-connection-closed"))),
        }
    }

    pub async fn close(mut self) -> Result<()> {
        // A serial port has nothing to shut down, and a device may hang up
        // first: either way the connection is over.
        if let Err(e) = self.writer.shutdown().await {
            debug!("closing the connection: {e}");
        }
        Ok(())
    }
}

/// How a protocol wraps its messages in a byte stream.
pub trait Framing: Default {
    fn encode(payload: &[u8]) -> Vec<u8>;
    /// Take in received bytes and return the payloads they complete.
    fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>>;
}

/// A link that carries whole messages.
pub struct Framed<F> {
    link: Link,
    framing: F,
    ready: VecDeque<Vec<u8>>,
}

impl<F: Framing> Framed<F> {
    /// `received` are bytes already read from the link.
    pub fn new(link: Link, received: &[u8]) -> Self {
        let mut framing = F::default();
        let ready = framing.feed(received).into();
        Framed {
            link,
            framing,
            ready,
        }
    }

    pub async fn send(&mut self, payload: &[u8]) -> Result<()> {
        self.link.send(&F::encode(payload)).await
    }

    /// The next message; `None` if none arrives before `deadline`.
    pub async fn receive(&mut self, deadline: Instant) -> Result<Option<Vec<u8>>> {
        loop {
            if let Some(payload) = self.ready.pop_front() {
                return Ok(Some(payload));
            }
            let Some(chunk) = self.link.receive(deadline).await? else {
                return Ok(None);
            };
            self.ready.extend(self.framing.feed(&chunk));
        }
    }

    /// Forget every message received so far.
    pub fn discard_received(&mut self) {
        while let Ok(Ok(chunk)) = self.link.incoming.try_recv() {
            self.framing.feed(&chunk);
        }
        self.ready.clear();
    }

    pub async fn close(self) -> Result<()> {
        self.link.close().await
    }
}

/// USB vendor ids of the serial bridges and MCUs found on LoRa boards.
const KNOWN_VIDS: &[u16] = &[
    0x10c4, // Silicon Labs CP210x
    0x1a86, // WCH CH340 / CH9102
    0x0403, // FTDI
    0x303a, // Espressif native USB
    0x239a, // Adafruit (nRF52 / RAK bootloaders)
    0x2886, // Seeed
    0x2e8a, // Raspberry Pi RP2040
];

/// List USB serial ports, likely LoRa boards first.
///
/// Only USB ports are considered, which leaves out the built-in `/dev/ttyS*`
/// UARTs that the generic enumeration also reports.  Ports from vendors not
/// in [`KNOWN_VIDS`] are kept, after the known ones, so unusual boards still
/// work.
pub fn serial_ports() -> Result<Vec<String>> {
    let mut ports: Vec<_> = tokio_serial::available_ports()?
        .into_iter()
        .filter_map(|p| match p.port_type {
            SerialPortType::UsbPort(usb) => Some((p.port_name, usb)),
            _ => None,
        })
        .collect();
    ports.sort_by_key(|(name, usb)| (!KNOWN_VIDS.contains(&usb.vid), name.clone()));

    for (name, usb) in &ports {
        debug!(
            "serial candidate {name} ({:04x}:{:04x} {})",
            usb.vid,
            usb.pid,
            usb.product.as_deref().unwrap_or("?")
        );
    }
    Ok(ports.into_iter().map(|(name, _)| name).collect())
}
