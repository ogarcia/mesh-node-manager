//! The part of the MeshCore companion protocol this tool needs.  Pure: bytes
//! in, values out, and the other way round.
//!
//! MeshCore has no schema: the layouts are those of the firmware itself
//! (`examples/companion_radio/MyMesh.cpp`).  Every value is little endian.  A
//! frame is `<` (to the device) or `>` (from it), the length as a u16, and a
//! payload that starts with its code.  Codes from 0x80 on are sent by the
//! device on its own; the others answer the last command.

use crate::link::Framing;

const HEADER: usize = 3;
/// More than any frame the firmware sends; a header saying otherwise is noise.
const MAX_PAYLOAD: usize = 1024;

pub type Key = [u8; 32];

/// Bytes outside a frame are dropped: a device on serial may print its log.
#[derive(Default)]
pub struct Frames {
    buffer: Vec<u8>,
}

impl Framing for Frames {
    fn encode(payload: &[u8]) -> Vec<u8> {
        let len = u16::try_from(payload.len()).expect("commands are short");
        let mut frame = vec![b'<'];
        frame.extend_from_slice(&len.to_le_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        self.buffer.extend_from_slice(data);
        let mut frames = Vec::new();
        let mut at = 0;
        loop {
            let Some(start) = self.buffer[at..].iter().position(|&b| b == b'>') else {
                at = self.buffer.len();
                break;
            };
            at += start;
            let rest = &self.buffer[at..];
            if rest.len() < HEADER {
                break;
            }
            let len = usize::from(u16::from_le_bytes([rest[1], rest[2]]));
            if len == 0 || len > MAX_PAYLOAD {
                at += 1;
                continue;
            }
            let Some(payload) = rest.get(HEADER..HEADER + len) else {
                break;
            };
            frames.push(payload.to_vec());
            at += HEADER + len;
        }
        self.buffer.drain(..at);
        frames
    }
}

pub mod command {
    use super::{Contact, Key};

    /// The protocol version we speak.
    const PROTOCOL_VERSION: u8 = 8;

    /// Open a session.  Answered with `SelfInfo`.
    pub fn app_start() -> Vec<u8> {
        // Seven reserved bytes, then the name of the application.
        let mut command = vec![0x01, 0, 0, 0, 0, 0, 0, 0];
        command.extend_from_slice(env!("CARGO_PKG_NAME").as_bytes());
        command
    }

    /// Answered with `DeviceInfo`.
    pub fn device_query() -> Vec<u8> {
        vec![0x16, PROTOCOL_VERSION]
    }

    /// Answered with `ContactsStart`, each `Contact` and `ContactsEnd`.
    pub fn get_contacts() -> Vec<u8> {
        vec![0x04]
    }

    fn with_key(code: u8, key: &Key) -> Vec<u8> {
        let mut command = vec![code];
        command.extend_from_slice(key);
        command
    }

    /// Answered with `Contact`.
    pub fn get_contact(key: &Key) -> Vec<u8> {
        with_key(0x1e, key)
    }

    /// Answered with `Ok`.
    pub fn remove_contact(key: &Key) -> Vec<u8> {
        with_key(0x0f, key)
    }

    /// Write a contact back whole.  Answered with `Ok`.
    pub fn update_contact(contact: &Contact) -> Vec<u8> {
        let mut command = vec![0x09];
        command.extend_from_slice(contact.record());
        command
    }

    /// Answered with `Time`.
    pub fn get_time() -> Vec<u8> {
        vec![0x05]
    }

    /// Answered with `Ok`, or an error if it would set the clock back.
    pub fn set_time(epoch_secs: u32) -> Vec<u8> {
        let mut command = vec![0x06];
        command.extend_from_slice(&epoch_secs.to_le_bytes());
        command
    }
}

fn bytes_at<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..at + N)?.try_into().ok()
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    bytes_at(data, at).map(u32::from_le_bytes)
}

/// Text up to its first zero.
fn text(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// A contact, kept as the device sent it so that writing it back changes
/// nothing but what is meant to.
///
/// Layout: key (32), type, flags, path length, path (64), name (32), last
/// advert (4), latitude (4), longitude (4) and last change (4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact(Vec<u8>);

impl Contact {
    const FLAGS: usize = 33;
    const FAVORITE: u8 = 1;
    /// Up to the longitude: old firmwares may leave the last change out.
    const MIN_LEN: usize = 143;

    fn parse(record: &[u8]) -> Option<Self> {
        (record.len() >= Self::MIN_LEN).then(|| Contact(record.to_vec()))
    }

    pub fn record(&self) -> &[u8] {
        &self.0
    }

    pub fn key(&self) -> Key {
        bytes_at(&self.0, 0).expect("the length was checked")
    }

    pub fn kind(&self) -> u8 {
        self.0[32]
    }

    pub fn favorite(&self) -> bool {
        self.0[Self::FLAGS] & Self::FAVORITE != 0
    }

    /// The other flags say what telemetry the contact may ask for.
    pub fn set_favorite(&mut self, on: bool) {
        self.0[Self::FLAGS] &= !Self::FAVORITE;
        self.0[Self::FLAGS] |= u8::from(on);
    }

    /// Repeaters on the known route to it; `None` if there is none known.
    pub fn hops(&self) -> Option<u8> {
        // The top two bits are the size of each hop's hash.
        let len = self.0[34];
        (len != 0xff).then_some(len & 0x3f)
    }

    pub fn name(&self) -> String {
        text(&self.0[99..131])
    }

    /// When it last advertised itself, by its own clock.
    pub fn last_advert(&self) -> u32 {
        u32_at(&self.0, 131).unwrap_or(0)
    }

    /// When the device last heard from it (or an application changed it), by
    /// the device's clock.
    pub fn last_modified(&self) -> u32 {
        u32_at(&self.0, 143).unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfInfo {
    pub kind: u8,
    pub key: Key,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    Ok,
    Error(u8),
    /// How many contacts the device has.
    ContactsStart(u32),
    Contact(Contact),
    ContactsEnd,
    SelfInfo(SelfInfo),
    Time(u32),
    DeviceInfo {
        max_contacts: Option<u16>,
    },
    /// Any other, by its code.
    Other(u8),
}

impl Response {
    /// `None` if the payload is too short for what its code says.
    pub fn parse(payload: &[u8]) -> Option<Self> {
        let (&code, data) = payload.split_first()?;
        Some(match code {
            0x00 => Self::Ok,
            0x01 => Self::Error(data.first().copied().unwrap_or(0)),
            0x02 => Self::ContactsStart(u32_at(data, 0)?),
            0x03 => Self::Contact(Contact::parse(data)?),
            0x04 => Self::ContactsEnd,
            0x05 => Self::SelfInfo(SelfInfo {
                kind: *data.first()?,
                key: bytes_at(data, 3)?,
                name: text(data.get(57..)?),
            }),
            0x09 => Self::Time(u32_at(data, 0)?),
            0x0d => Self::DeviceInfo {
                // Halved to fit a byte, since version 3.
                max_contacts: (*data.first()? >= 3)
                    .then(|| data.get(1).map(|&n| u16::from(n) * 2))
                    .flatten(),
            },
            other => Self::Other(other),
        })
    }

    /// Whether the device sent it on its own.
    pub fn is_push(&self) -> bool {
        matches!(self, Self::Other(code) if *code >= 0x80)
    }
}

/// The name of an error code in the firmware.
pub fn error_name(code: u8) -> String {
    match code {
        1 => "UNSUPPORTED_CMD".into(),
        NOT_FOUND => "NOT_FOUND".into(),
        3 => "TABLE_FULL".into(),
        4 => "BAD_STATE".into(),
        5 => "FILE_IO_ERROR".into(),
        6 => "ILLEGAL_ARG".into(),
        other => format!("#{other}"),
    }
}

pub const NOT_FOUND: u8 = 2;

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A contact as the device sends it, without its code.
    pub fn record(first: u8, kind: u8, flags: u8, path_len: u8, name: &str) -> Vec<u8> {
        let mut r = vec![first; 32];
        r.extend_from_slice(&[kind, flags, path_len]);
        r.extend_from_slice(&[0; 64]);
        let mut field = [0; 32];
        field[..name.len()].copy_from_slice(name.as_bytes());
        r.extend_from_slice(&field);
        for value in [1_000u32, 43, 8, 2_000] {
            r.extend_from_slice(&value.to_le_bytes());
        }
        r
    }

    pub fn contact(first: u8, kind: u8, flags: u8, path_len: u8, name: &str) -> Contact {
        Contact::parse(&record(first, kind, flags, path_len, name)).unwrap()
    }

    #[test]
    fn contact_fields() {
        let c = contact(0xab, 2, 0b0111, 0x42, "Farum");
        assert_eq!(c.record().len(), 147);
        assert_eq!((c.key(), c.kind()), ([0xab; 32], 2));
        assert_eq!(c.name(), "Farum");
        assert_eq!(c.hops(), Some(2));
        assert_eq!((c.last_advert(), c.last_modified()), (1_000, 2_000));
        assert!(c.favorite());
        assert_eq!(contact(1, 1, 0, 0xff, "").hops(), None);
    }

    #[test]
    fn favorite_changes_a_single_bit() {
        let before = contact(1, 1, 0b0110, 0, "x");
        let mut after = before.clone();
        after.set_favorite(true);
        assert_eq!(after.record()[33], 0b0111);
        after.set_favorite(false);
        assert_eq!(after, before);
        let command = command::update_contact(&after);
        assert_eq!((command[0], &command[1..]), (0x09, before.record()));
    }

    #[test]
    fn responses() {
        let mut me = vec![0x05, 1, 22, 22];
        me.extend_from_slice(&[7; 32]);
        me.extend_from_slice(&[0; 22]);
        me.extend_from_slice("Solo probando".as_bytes());
        assert_eq!(
            Response::parse(&me),
            Some(Response::SelfInfo(SelfInfo {
                kind: 1,
                key: [7; 32],
                name: "Solo probando".into()
            }))
        );
        assert_eq!(
            Response::parse(&[0x0d, 14, 175, 40]),
            Some(Response::DeviceInfo {
                max_contacts: Some(350)
            })
        );
        assert_eq!(Response::parse(&[0x01, 2]), Some(Response::Error(2)));
        assert_eq!(Response::parse(&[0x03, 1, 2]), None);
        assert_eq!(Response::parse(&[]), None);
        assert!(Response::parse(&[0x88, 1]).unwrap().is_push());
        assert!(!Response::parse(&[0x0a]).unwrap().is_push());
    }

    #[test]
    fn frames_survive_noise_and_any_split() {
        let framed = |payload: &[u8]| {
            let mut frame = Frames::encode(payload);
            frame[0] = b'>';
            frame
        };
        let mut stream = b"boot > \xff\xff".to_vec();
        stream.extend_from_slice(b">\0\0");
        stream.extend_from_slice(&framed(&[1]));
        stream.extend_from_slice(&framed(&[7; 300]));
        let expected = vec![vec![1], vec![7; 300]];
        for size in [1, 3, 7, 1000] {
            let mut parser = Frames::default();
            let got: Vec<_> = stream.chunks(size).flat_map(|c| parser.feed(c)).collect();
            assert_eq!(got, expected);
        }
    }
}
