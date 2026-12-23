//! Session with a MeshCore companion device.

mod protocol;

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use tokio::time::Instant;

use crate::device::{Added, Outcome};
use crate::link::{Framed, Framing, Link};
use crate::nodes::{Node, NodeId, NodeType, clean_name};
use crate::{debug, fl, info};
pub use protocol::{COMPANION, Frames, NewContact};
use protocol::{Contact, Key, NOT_FOUND, Response, SelfInfo, command, error_name};

pub const DEFAULT_TCP_PORT: u16 = 5000;

/// Maximum time to wait for the answer to a command.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// Maximum time to wait for the whole list of contacts.
const CONTACTS_TIMEOUT: Duration = Duration::from_secs(60);

/// How far ahead the clock may be and still count as right, in seconds.
const CLOCK_SLACK: i64 = 60;

/// The frame that opens a session.
pub fn hello() -> Vec<u8> {
    Frames::encode(&command::app_start())
}

/// Whether `payload` is what a MeshCore device answers to [`hello`].
pub fn recognises(payload: &[u8]) -> bool {
    matches!(Response::parse(payload), Some(Response::SelfInfo(_)))
}

pub struct Radio {
    link: Framed<Frames>,
    me: SelfInfo,
    max_contacts: Option<u16>,
    /// Seconds the device's clock is ahead of ours.
    clock_offset: Option<i64>,
    contacts: Vec<Contact>,
    /// Our time when the contacts were read.
    now: u32,
}

impl Radio {
    /// Download the contacts, once [`hello`] has been sent.  `received` is
    /// what the device has already answered.
    pub async fn open(link: Link, received: &[u8], now: u32) -> Result<Self> {
        let mut link = Framed::new(link, received);
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        let me = loop {
            let payload = link
                .receive(deadline)
                .await?
                .ok_or_else(|| anyhow!(fl!("error-no-answer")))?;
            if let Some(Response::SelfInfo(me)) = Response::parse(&payload) {
                break me;
            }
        };
        let mut radio = Radio {
            link,
            me,
            max_contacts: None,
            clock_offset: None,
            contacts: Vec::new(),
            now,
        };
        if let Response::DeviceInfo { max_contacts } = radio
            .ask(command::device_query(), |r| {
                matches!(r, Response::DeviceInfo { .. })
            })
            .await?
        {
            radio.max_contacts = max_contacts;
        }
        radio.clock_offset = radio.read_clock().await?;
        radio.read_contacts().await?;
        Ok(radio)
    }

    /// The next answer of the device, leaving out what it says on its own;
    /// `None` if there is none before `deadline`.
    async fn answer(&mut self, deadline: Instant) -> Result<Option<Response>> {
        while let Some(payload) = self.link.receive(deadline).await? {
            match Response::parse(&payload) {
                Some(response) if !response.is_push() => return Ok(Some(response)),
                Some(_) => {}
                None => debug!("unreadable frame, code {:?}", payload.first()),
            }
        }
        Ok(None)
    }

    async fn send(&mut self, command: Vec<u8>) -> Result<()> {
        debug!("command {:#04x}", command[0]);
        // Late answers to an earlier command must not pass for this one's.
        self.link.discard_received();
        self.link.send(&command).await
    }

    /// Send a command and wait for the answer that `expected` recognises, or
    /// an error; `None` if neither arrives in time.
    async fn try_ask(
        &mut self,
        command: Vec<u8>,
        expected: impl Fn(&Response) -> bool,
    ) -> Result<Option<Response>> {
        self.send(command).await?;
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        while let Some(response) = self.answer(deadline).await? {
            if expected(&response) || matches!(response, Response::Error(_)) {
                return Ok(Some(response));
            }
        }
        Ok(None)
    }

    async fn ask(
        &mut self,
        command: Vec<u8>,
        expected: impl Fn(&Response) -> bool,
    ) -> Result<Response> {
        self.try_ask(command, expected)
            .await?
            .ok_or_else(|| anyhow!(fl!("error-no-answer")))
    }

    async fn read_clock(&mut self) -> Result<Option<i64>> {
        let answer = self
            .ask(command::get_time(), |r| matches!(r, Response::Time(_)))
            .await?;
        Ok(match answer {
            Response::Time(time) => Some(i64::from(time) - i64::from(self.now)),
            _ => None,
        })
    }

    async fn read_contacts(&mut self) -> Result<()> {
        self.send(command::get_contacts()).await?;
        let deadline = Instant::now() + CONTACTS_TIMEOUT;
        loop {
            match self.answer(deadline).await? {
                Some(Response::ContactsStart(count)) => debug!("{count} contact(s) announced"),
                Some(Response::Contact(contact)) => self.contacts.push(contact),
                Some(Response::ContactsEnd) => break,
                Some(Response::Error(code)) => return Err(rejected(code)),
                Some(_) => {}
                None => bail!(fl!("error-nodes-timeout")),
            }
        }
        info!("{} contact(s) received", self.contacts.len());
        Ok(())
    }

    pub fn own(&self) -> Node {
        Node {
            name: clean_name(&self.me.name),
            kind: node_type(self.me.kind),
            ..Node::new(NodeId::MeshCore(self.me.key))
        }
    }

    pub fn nodes(&self) -> Vec<Node> {
        self.contacts.iter().map(|c| to_node(c, self.now)).collect()
    }

    pub fn max_contacts(&self) -> Option<u16> {
        self.max_contacts
    }

    pub fn clock_offset(&self) -> Option<i64> {
        self.clock_offset
    }

    fn outcome(answer: Option<Response>) -> Result<Outcome> {
        match answer {
            None => Ok(Outcome::Unconfirmed),
            Some(Response::Error(code)) => Err(rejected(code)),
            Some(_) => Ok(Outcome::Confirmed),
        }
    }

    pub async fn remove(&mut self, key: &Key) -> Result<Outcome> {
        let answer = self
            .try_ask(command::remove_contact(key), |r| *r == Response::Ok)
            .await?;
        // A proxy such as coresplitter lists contacts its device no longer
        // has: not finding one is as good as removing it.
        if answer == Some(Response::Error(NOT_FOUND)) {
            debug!("the device did not have the contact");
            return Ok(Outcome::Confirmed);
        }
        Self::outcome(answer)
    }

    /// Add a contact, unless the device has it already: writing it again would
    /// lose its route and its marks.
    pub async fn add(&mut self, contact: &NewContact) -> Result<Added> {
        if self.contacts.iter().any(|c| c.key() == contact.key) {
            let answer = self
                .ask(
                    command::get_contact(&contact.key),
                    |r| matches!(r, Response::Contact(c) if c.key() == contact.key),
                )
                .await?;
            // A proxy such as coresplitter lists contacts its device no
            // longer has.
            if answer != Response::Error(NOT_FOUND) {
                return Ok(Added::Already);
            }
        }
        let answer = self
            .try_ask(command::add_contact(contact), |r| *r == Response::Ok)
            .await?;
        Self::outcome(answer).map(Added::New)
    }

    /// Set or clear the favorite mark of a contact, which means writing it
    /// back whole.  It is read again first, as it may have changed.
    ///
    /// Its last change is left as it was, as that is also the time it was
    /// last heard.
    pub async fn set_favorite(&mut self, key: &Key, on: bool) -> Result<Outcome> {
        let answer = self
            .ask(
                command::get_contact(key),
                |r| matches!(r, Response::Contact(c) if c.key() == *key),
            )
            .await?;
        let mut contact = match answer {
            Response::Contact(contact) => contact,
            Response::Error(code) => return Err(rejected(code)),
            _ => bail!(fl!("error-no-answer")),
        };
        contact.set_favorite(on);
        let answer = self
            .try_ask(command::update_contact(&contact), |r| *r == Response::Ok)
            .await?;
        Self::outcome(answer)
    }

    /// Set the clock, which the firmware only lets go forward.
    pub async fn set_time(&mut self, epoch_secs: u32) -> Result<Outcome> {
        self.now = epoch_secs;
        match self.read_clock().await? {
            Some(ahead) if ahead > CLOCK_SLACK => bail!(fl!(
                "error-clock-ahead",
                delta = crate::nodes::human_delta(ahead.unsigned_abs())
            )),
            Some(0..) => return Ok(Outcome::Confirmed),
            _ => {}
        }
        let answer = self
            .try_ask(command::set_time(epoch_secs), |r| *r == Response::Ok)
            .await?;
        Self::outcome(answer)
    }

    pub async fn close(self) -> Result<()> {
        self.link.close().await
    }
}

fn rejected(code: u8) -> anyhow::Error {
    anyhow!(fl!("error-rejected", reason = error_name(code)))
}

fn node_type(kind: u8) -> NodeType {
    match kind {
        1 => NodeType::Companion,
        2 => NodeType::Repeater,
        3 => NodeType::Room,
        4 => NodeType::Sensor,
        _ => NodeType::Unknown,
    }
}

fn to_node(contact: &Contact, now: u32) -> Node {
    // The time in its advert is by its own clock, which may say anything;
    // the last change is by the clock of our device.
    let heard = match contact.last_modified() {
        0 => contact.last_advert(),
        time => time,
    };
    Node {
        name: clean_name(&contact.name()),
        kind: node_type(contact.kind()),
        hops: contact.hops(),
        last_heard: (heard != 0).then(|| heard.min(now)),
        favorite: contact.favorite(),
        ..Node::new(NodeId::MeshCore(contact.key()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::tests::{contact, record};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

    const NOW: u32 = 1_800_000_000;

    #[test]
    fn contact_to_node() {
        let n = to_node(&contact(0xab, 2, 1, 1, "Hércules\x1b[31m"), NOW);
        assert_eq!(n.id.to_string(), "abababababab");
        assert_eq!(n.name.as_deref(), Some("Hércules[31m"));
        assert_eq!(n.kind, NodeType::Repeater);
        assert_eq!((n.hops, n.last_heard), (Some(1), Some(2_000)));
        assert!(n.favorite && !n.unknown);
        // Never heard in the future.
        assert_eq!(to_node(&contact(1, 1, 0, 0, "x"), 5).last_heard, Some(5));
    }

    /// A device that expects each command and gives the answers to it.
    async fn device(stream: &mut DuplexStream, script: Vec<(u8, Vec<Vec<u8>>)>) -> Vec<Vec<u8>> {
        let mut commands = Vec::new();
        for (code, answers) in script {
            let mut header = [0; 3];
            stream.read_exact(&mut header).await.unwrap();
            assert_eq!(header[0], b'<');
            let mut command = vec![0; u16::from_le_bytes([header[1], header[2]]).into()];
            stream.read_exact(&mut command).await.unwrap();
            assert_eq!(command[0], code);
            commands.push(command);
            for answer in answers {
                stream.write_all(&framed(&answer)).await.unwrap();
            }
        }
        commands
    }

    fn framed(payload: &[u8]) -> Vec<u8> {
        let mut frame = Frames::encode(payload);
        frame[0] = b'>';
        frame
    }

    fn with_code(code: u8, data: &[u8]) -> Vec<u8> {
        let mut payload = vec![code];
        payload.extend_from_slice(data);
        payload
    }

    fn self_info() -> Vec<u8> {
        let mut me = vec![1, 22, 22];
        me.extend_from_slice(&[7; 32]);
        me.extend_from_slice(&[0; 22]);
        me.extend_from_slice(b"Me");
        framed(&with_code(0x05, &me))
    }

    /// The answers to the commands that open a session.
    fn opening(clock: u32) -> Vec<(u8, Vec<Vec<u8>>)> {
        let push = vec![0x80, 1, 2, 3];
        vec![
            (0x16, vec![vec![0x0d, 14, 175, 40]]),
            (
                0x05,
                vec![push.clone(), with_code(0x09, &clock.to_le_bytes())],
            ),
            (
                0x04,
                vec![
                    vec![0x02, 2, 0, 0, 0],
                    with_code(0x03, &record(0xaa, 1, 0b0110, 0xff, "Ana")),
                    push,
                    with_code(0x03, &record(0xbb, 3, 0, 0, "Sala")),
                    vec![0x04, 0, 0, 0, 0],
                ],
            ),
        ]
    }

    #[tokio::test]
    async fn session() {
        let mut script = opening(NOW - 3_600);
        script.extend([
            (0x0f, vec![vec![0x00]]),
            (0x0f, vec![vec![0x01, NOT_FOUND]]),
            (0x0f, vec![vec![0x01, 5]]),
            (
                0x1e,
                vec![with_code(0x03, &record(0xaa, 1, 0b0110, 0xff, "Ana"))],
            ),
            (0x09, vec![vec![0x83], vec![0x00]]),
            (0x05, vec![with_code(0x09, &(NOW - 9).to_le_bytes())]),
            (0x06, vec![vec![0x00]]),
            (0x05, vec![with_code(0x09, &(NOW + 9_000).to_le_bytes())]),
        ]);
        let (ours, mut theirs) = tokio::io::duplex(4096);
        let device = tokio::spawn(async move { device(&mut theirs, script).await });

        let mut radio = Radio::open(Link::new(ours), &self_info(), NOW)
            .await
            .unwrap();
        assert_eq!(radio.own().name.as_deref(), Some("Me"));
        assert_eq!(radio.max_contacts(), Some(350));
        assert_eq!(radio.clock_offset(), Some(-3_600));
        let kinds: Vec<_> = radio.nodes().iter().map(|n| n.kind).collect();
        assert_eq!(kinds, [NodeType::Companion, NodeType::Room]);

        assert_eq!(radio.remove(&[1; 32]).await.unwrap(), Outcome::Confirmed);
        assert_eq!(radio.remove(&[2; 32]).await.unwrap(), Outcome::Confirmed);
        let error = radio.remove(&[3; 32]).await.unwrap_err().to_string();
        assert!(error.contains("FILE_IO_ERROR"));
        let done = radio.set_favorite(&[0xaa; 32], true).await.unwrap();
        assert_eq!(done, Outcome::Confirmed);
        assert_eq!(radio.set_time(NOW).await.unwrap(), Outcome::Confirmed);
        assert!(radio.set_time(NOW).await.is_err());

        let commands = device.await.unwrap();
        assert_eq!(
            commands[7],
            with_code(0x09, &record(0xaa, 1, 0b0111, 0xff, "Ana"))
        );
    }

    #[tokio::test]
    async fn adds_only_what_is_missing() {
        let mut script = opening(NOW);
        script.extend([
            (0x09, vec![vec![0x00]]),
            (
                0x1e,
                vec![with_code(0x03, &record(0xaa, 1, 0, 0xff, "Ana"))],
            ),
            // Listed, but no longer there.
            (0x1e, vec![vec![0x01, NOT_FOUND]]),
            (0x09, vec![vec![0x00]]),
            (0x09, vec![vec![0x01, 3]]),
        ]);
        let (ours, mut theirs) = tokio::io::duplex(4096);
        let device = tokio::spawn(async move { device(&mut theirs, script).await });
        let mut radio = Radio::open(Link::new(ours), &self_info(), NOW)
            .await
            .unwrap();
        let new = |first| NewContact::new([first; 32], 1, "Ana").unwrap();
        let confirmed = Added::New(Outcome::Confirmed);
        assert_eq!(radio.add(&new(1)).await.unwrap(), confirmed);
        assert_eq!(radio.add(&new(0xaa)).await.unwrap(), Added::Already);
        assert_eq!(radio.add(&new(0xbb)).await.unwrap(), confirmed);
        let error = radio.add(&new(2)).await.unwrap_err().to_string();
        assert!(error.contains("TABLE_FULL"));
        device.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn silence_is_not_success() {
        let mut script = opening(NOW);
        script.push((0x0f, vec![]));
        let (ours, mut theirs) = tokio::io::duplex(4096);
        // Keep the connection open after the last command.
        let device = tokio::spawn(async move {
            device(&mut theirs, script).await;
            std::future::pending::<()>().await;
        });
        let mut radio = Radio::open(Link::new(ours), &self_info(), NOW)
            .await
            .unwrap();
        let done = radio.remove(&[1; 32]).await.unwrap();
        assert_eq!(done, Outcome::Unconfirmed);
        device.abort();
    }
}
