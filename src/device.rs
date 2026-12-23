//! A device of either network: finding out which one it speaks, and what can
//! be done with it.

use std::time::Duration;

use anyhow::{Result, anyhow};
use tokio::time::{Instant, sleep};

use crate::link::{Framing, Link};
use crate::nodes::{Mesh, Node, NodeFlag, NodeId};
use crate::share::SharedNode;
use crate::{debug, fl, info, meshcore, meshtastic};

/// Where to connect to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Serial device; `None` means auto-detect.
    Serial(Option<String>),
    /// TCP host and port; without one, the usual ports are tried.
    Tcp(String, Option<u16>),
    /// Try serial auto-detection first, then TCP on localhost.
    Auto,
}

/// A concrete device address, once auto-detection has been resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    Serial(String),
    Tcp(String, Option<u16>),
}

/// How a request to the device ended, other than in an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Confirmed,
    /// No answer came in time; it may have been done all the same.
    Unconfirmed,
}

/// What came of adding a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    New(Outcome),
    /// The device knew the node, but not all that the link says.
    Updated(Outcome),
    /// There was nothing to add.
    Already,
}

/// Over serial, a device that restarts as the port is opened takes a while.
const SERIAL_ROUNDS: u32 = 5;
const SERIAL_ROUND: Duration = Duration::from_secs(3);

/// How long to wait for a first answer over TCP, when there is another
/// network to try and when there is not.
const TCP_TRY: Duration = Duration::from_secs(5);
const TCP_LAST_TRY: Duration = Duration::from_secs(10);

/// An open session with a device whose nodes have been read.
pub enum Device {
    Meshtastic(meshtastic::Radio),
    MeshCore(meshcore::Radio),
}

/// What a device answered to a probe.
struct Answer {
    mesh: Mesh,
    /// All it has said so far.
    received: Vec<u8>,
}

/// Wait until the device says something only one network says.
async fn recognise(
    link: &mut Link,
    meshes: &[Mesh],
    received: &mut Vec<u8>,
    deadline: Instant,
) -> Result<Option<Mesh>> {
    while let Some(chunk) = link.receive(deadline).await? {
        debug!("{} byte(s) received while probing", chunk.len());
        received.extend(chunk);
        let recognised = |mesh: &Mesh| match mesh {
            Mesh::Meshtastic => meshtastic::Frames::default()
                .feed(received)
                .iter()
                .any(|p| meshtastic::recognises(p)),
            Mesh::MeshCore => meshcore::Frames::default()
                .feed(received)
                .iter()
                .any(|p| meshcore::recognises(p)),
        };
        if let Some(mesh) = meshes.iter().find(|mesh| recognised(mesh)) {
            return Ok(Some(*mesh));
        }
    }
    Ok(None)
}

/// Probe over serial, for every network at once: both firmwares skip the
/// bytes of the other there.  Opening the port again to try them one by one
/// could restart the device each time.
async fn probe_serial(
    link: &mut Link,
    meshes: &[Mesh],
    hello: &meshtastic::Hello,
) -> Result<Option<Answer>> {
    let mut received = Vec::new();
    for round in 1..=SERIAL_ROUNDS {
        debug!("probing over serial, round {round}");
        if meshes.contains(&Mesh::MeshCore) {
            link.send(&meshcore::hello()).await?;
        }
        if meshes.contains(&Mesh::Meshtastic) {
            link.send(meshtastic::Hello::wake_up()).await?;
            sleep(Duration::from_millis(100)).await;
            link.send(hello.frame()).await?;
        }
        let deadline = Instant::now() + SERIAL_ROUND;
        if let Some(mesh) = recognise(link, meshes, &mut received, deadline).await? {
            return Ok(Some(Answer { mesh, received }));
        }
    }
    Ok(None)
}

/// Probe over TCP for a single network.  Each needs a connection of its own:
/// over WiFi, MeshCore does not skip the bytes of the other but takes them
/// for a frame, and waits for the rest of it.
async fn probe_tcp(
    link: &mut Link,
    mesh: Mesh,
    hello: &meshtastic::Hello,
    timeout: Duration,
) -> Result<Option<Answer>> {
    debug!("probing over TCP for {mesh}");
    match mesh {
        Mesh::Meshtastic => link.send(hello.frame()).await?,
        Mesh::MeshCore => link.send(&meshcore::hello()).await?,
    }
    let mut received = Vec::new();
    let mesh = recognise(link, &[mesh], &mut received, Instant::now() + timeout).await?;
    Ok(mesh.map(|mesh| Answer { mesh, received }))
}

/// The networks and ports to try over TCP, in order.
fn tcp_attempts(port: Option<u16>, mesh: Option<Mesh>) -> Vec<(Mesh, u16)> {
    let default_port = |mesh| match mesh {
        Mesh::Meshtastic => meshtastic::DEFAULT_TCP_PORT,
        Mesh::MeshCore => meshcore::DEFAULT_TCP_PORT,
    };
    let meshes = match (mesh, port) {
        (Some(mesh), _) => vec![mesh],
        (None, None | Some(meshtastic::DEFAULT_TCP_PORT)) => {
            vec![Mesh::Meshtastic, Mesh::MeshCore]
        }
        (None, Some(_)) => vec![Mesh::MeshCore, Mesh::Meshtastic],
    };
    meshes
        .into_iter()
        .map(|mesh| (mesh, port.unwrap_or_else(|| default_port(mesh))))
        .collect()
}

impl Device {
    /// Connect to `endpoint`, of the network `mesh` or of whichever answers,
    /// and read its nodes.  `now` is the current Unix time.
    pub async fn connect(endpoint: &Endpoint, mesh: Option<Mesh>, now: u32) -> Result<Self> {
        let hello = meshtastic::Hello::new();
        let (link, answer) = match endpoint {
            Endpoint::Serial(path) => {
                let meshes =
                    mesh.map_or_else(|| vec![Mesh::MeshCore, Mesh::Meshtastic], |mesh| vec![mesh]);
                let mut link = Link::serial(path).await?;
                let answer = probe_serial(&mut link, &meshes, &hello).await?;
                (
                    link,
                    answer.ok_or_else(|| anyhow!(fl!("error-not-recognised")))?,
                )
            }
            Endpoint::Tcp(host, port) => {
                Self::connect_tcp(host, &tcp_attempts(*port, mesh), &hello).await?
            }
        };
        info!("it is a {} device", answer.mesh);
        Ok(match answer.mesh {
            Mesh::Meshtastic => {
                Device::Meshtastic(meshtastic::Radio::open(link, &answer.received, &hello).await?)
            }
            Mesh::MeshCore => {
                Device::MeshCore(meshcore::Radio::open(link, &answer.received, now).await?)
            }
        })
    }

    async fn connect_tcp(
        host: &str,
        attempts: &[(Mesh, u16)],
        hello: &meshtastic::Hello,
    ) -> Result<(Link, Answer)> {
        let mut error = None;
        for (i, &(mesh, port)) in attempts.iter().enumerate() {
            let last = i + 1 == attempts.len();
            let timeout = if last { TCP_LAST_TRY } else { TCP_TRY };
            let attempt = async {
                let mut link = Link::tcp(host, port).await?;
                let answer = probe_tcp(&mut link, mesh, hello, timeout).await?;
                anyhow::Ok((link, answer))
            };
            match attempt.await {
                Ok((link, Some(answer))) => return Ok((link, answer)),
                Ok((_, None)) => error = Some(anyhow!(fl!("error-not-recognised"))),
                Err(e) => {
                    debug!("{host}:{port} as {mesh}: {e:#}");
                    // Something answering there says more than a closed port.
                    error.get_or_insert(e);
                }
            }
        }
        Err(error.expect("there is always something to try"))
    }

    pub fn mesh(&self) -> Mesh {
        match self {
            Device::Meshtastic(_) => Mesh::Meshtastic,
            Device::MeshCore(_) => Mesh::MeshCore,
        }
    }

    /// The device's own node.
    pub fn own(&self) -> Option<Node> {
        match self {
            Device::Meshtastic(radio) => radio.own(),
            Device::MeshCore(radio) => Some(radio.own()),
        }
    }

    /// The nodes it keeps, besides its own.
    pub fn nodes(&self) -> Vec<Node> {
        match self {
            Device::Meshtastic(radio) => radio.nodes(),
            Device::MeshCore(radio) => radio.nodes(),
        }
    }

    /// How many nodes it can keep, if it says.
    pub fn capacity(&self) -> Option<u16> {
        match self {
            Device::Meshtastic(_) => None,
            Device::MeshCore(radio) => radio.max_contacts(),
        }
    }

    /// Seconds its clock is ahead of ours (behind if negative), if it says.
    pub fn clock_offset(&self) -> Option<i64> {
        match self {
            Device::Meshtastic(_) => None,
            Device::MeshCore(radio) => radio.clock_offset(),
        }
    }

    pub async fn remove(&mut self, id: &NodeId) -> Result<Outcome> {
        match (self, id) {
            (Device::Meshtastic(radio), NodeId::Meshtastic(num)) => radio.remove(*num).await,
            (Device::MeshCore(radio), NodeId::MeshCore(key)) => radio.remove(key).await,
            _ => unreachable!("ids come from the device itself"),
        }
    }

    /// Add a node, which must be of the device's own network.
    pub async fn add(&mut self, node: &SharedNode) -> Result<Added> {
        match (self, node) {
            (Device::Meshtastic(radio), SharedNode::Meshtastic(contact)) => {
                radio.add(contact).await
            }
            (Device::MeshCore(radio), SharedNode::MeshCore(contact)) => radio.add(contact).await,
            (device, node) => Err(anyhow!(fl!(
                "error-link-mesh",
                id = node.id(),
                mesh = node.mesh(),
                device = device.mesh()
            ))),
        }
    }

    pub async fn set_flag(&mut self, id: &NodeId, flag: NodeFlag, on: bool) -> Result<Outcome> {
        match (self, id, flag) {
            (Device::Meshtastic(radio), NodeId::Meshtastic(num), _) => {
                radio.set_flag(*num, flag, on).await
            }
            (Device::MeshCore(radio), NodeId::MeshCore(key), NodeFlag::Favorite) => {
                radio.set_favorite(key, on).await
            }
            _ => Err(anyhow!(fl!(
                "error-not-in-mesh",
                what = "ignore",
                mesh = Mesh::MeshCore
            ))),
        }
    }

    pub async fn set_time(&mut self, epoch_secs: u32) -> Result<Outcome> {
        match self {
            Device::Meshtastic(radio) => radio.set_time(epoch_secs).await,
            Device::MeshCore(radio) => radio.set_time(epoch_secs).await,
        }
    }

    pub async fn close(self) -> Result<()> {
        match self {
            Device::Meshtastic(radio) => radio.close().await,
            Device::MeshCore(radio) => radio.close().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Mesh::{MeshCore, Meshtastic};
    use rstest::rstest;

    #[rstest]
    #[case(None, None, &[(Meshtastic, 4403), (MeshCore, 5000)])]
    #[case(None, Some(MeshCore), &[(MeshCore, 5000)])]
    #[case(Some(4403), None, &[(Meshtastic, 4403), (MeshCore, 4403)])]
    #[case(Some(5000), None, &[(MeshCore, 5000), (Meshtastic, 5000)])]
    #[case(Some(5050), None, &[(MeshCore, 5050), (Meshtastic, 5050)])]
    #[case(Some(5050), Some(Meshtastic), &[(Meshtastic, 5050)])]
    fn attempts(
        #[case] port: Option<u16>,
        #[case] mesh: Option<Mesh>,
        #[case] expected: &[(Mesh, u16)],
    ) {
        assert_eq!(tcp_attempts(port, mesh), expected);
    }
}
