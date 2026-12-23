//! Links that share a node, as the applications of each network make them.
//!
//! - Meshtastic: `https://meshtastic.org/v/#` and a `SharedContact` protobuf
//!   in base64.
//! - MeshCore: `meshcore://contact/add?name=…&public_key=…&type=…`, or
//!   `meshcore://` and a whole advert packet in hexadecimal.

use std::fmt;
use std::str::FromStr;

use crate::nodes::{Mesh, NodeId};
use crate::{meshcore, meshtastic};

/// The node a link shares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SharedNode {
    Meshtastic(Box<meshtastic::SharedContact>),
    MeshCore(meshcore::NewContact),
}

/// Why a link is of no use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    /// It shares channels, not a node.
    Channel,
    Invalid,
}

impl SharedNode {
    pub fn mesh(&self) -> Mesh {
        match self {
            SharedNode::Meshtastic(_) => Mesh::Meshtastic,
            SharedNode::MeshCore(_) => Mesh::MeshCore,
        }
    }

    pub fn id(&self) -> NodeId {
        match self {
            SharedNode::Meshtastic(contact) => NodeId::Meshtastic(contact.node_num),
            SharedNode::MeshCore(contact) => NodeId::MeshCore(contact.key),
        }
    }

    /// The name as the link gives it, not fit to be shown as it is.
    pub fn name(&self) -> &str {
        match self {
            SharedNode::Meshtastic(contact) => {
                contact.user.as_ref().map_or("", |user| &user.long_name)
            }
            SharedNode::MeshCore(contact) => &contact.name,
        }
    }
}

impl FromStr for SharedNode {
    type Err = LinkError;

    fn from_str(link: &str) -> Result<Self, LinkError> {
        let link = link.trim();
        if let Some(rest) = strip_prefix_ignore_case(link, "meshcore://") {
            return parse_meshcore(rest).map(SharedNode::MeshCore);
        }
        parse_meshtastic(link).map(|contact| SharedNode::Meshtastic(Box::new(contact)))
    }
}

impl fmt::Display for SharedNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.id().fmt(f)
    }
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let start = text.get(..prefix.len())?;
    start
        .eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

fn parse_meshtastic(link: &str) -> Result<meshtastic::SharedContact, LinkError> {
    let mut rest = link;
    for prefix in ["https://", "http://", "www."] {
        rest = strip_prefix_ignore_case(rest, prefix).unwrap_or(rest);
    }
    let rest = strip_prefix_ignore_case(rest, "meshtastic.org/").ok_or(LinkError::Invalid)?;
    let (path, data) = rest.split_once('#').ok_or(LinkError::Invalid)?;
    let kind = path.split(['/', '?']).next().unwrap_or_default();
    match kind.to_ascii_lowercase().as_str() {
        "v" => base64(data)
            .and_then(|bytes| meshtastic::shared_contact(&bytes))
            .ok_or(LinkError::Invalid),
        "e" => Err(LinkError::Channel),
        _ => Err(LinkError::Invalid),
    }
}

/// Parse what follows `meshcore://`.
fn parse_meshcore(rest: &str) -> Result<meshcore::NewContact, LinkError> {
    let Some((path, query)) = rest.split_once('?') else {
        return hex(rest)
            .and_then(|packet| meshcore::NewContact::from_advert(&packet))
            .ok_or(LinkError::Invalid);
    };
    match path.trim_end_matches('/').to_ascii_lowercase().as_str() {
        "contact/add" => contact_from_query(query).ok_or(LinkError::Invalid),
        "channel/add" => Err(LinkError::Channel),
        _ => Err(LinkError::Invalid),
    }
}

fn contact_from_query(query: &str) -> Option<meshcore::NewContact> {
    let field = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| percent_decode(value))
    };
    let key = hex(&field("public_key")?)?.try_into().ok()?;
    let kind = match field("type") {
        Some(kind) => kind.parse().ok()?,
        None => meshcore::COMPANION,
    };
    meshcore::NewContact::new(key, kind, &field("name")?)
}

/// Decode a form value: `+` is a space, and `%` precedes a byte in
/// hexadecimal.
fn percent_decode(value: &str) -> String {
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let escaped = tail
            .get(..2)
            .filter(|_| first == b'%')
            .and_then(|digits| hex(std::str::from_utf8(digits).ok()?));
        rest = match escaped {
            Some(byte) => {
                bytes.extend(byte);
                &tail[2..]
            }
            None => {
                bytes.push(if first == b'+' { b' ' } else { first });
                tail
            }
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn hex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text
        .chars()
        .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
        .collect();
    let (pairs, []) = digits.as_deref()?.as_chunks::<2>() else {
        return None;
    };
    Some(pairs.iter().map(|[high, low]| high << 4 | low).collect())
}

/// Decode base64 in either of its alphabets, padded or not.
fn base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    if text.len() % 4 == 1 {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut buffer, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        buffer = buffer << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits & 0xff) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// The example in MeshCore's own documentation.
    const KEY: &str = "9cd8fcf22a47333b591d96a2b848b73f457b1bb1a3ea2453a885f9e5787765b1";
    /// Node 0x0000abcd, "Ñandú" and a key, as meshview shares it.
    const MESHTASTIC: &str = "https://meshtastic.org/v/#CM3XAhJBCgkhMDAwMGFiY2QSB8ORYW5kw7oaA8ORRCgrOAJCIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4fSAA";

    fn meshcore(link: &str) -> meshcore::NewContact {
        match link.parse().unwrap() {
            SharedNode::MeshCore(contact) => contact,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn meshtastic_contact() {
        let node: SharedNode = MESHTASTIC.parse().unwrap();
        assert_eq!((node.mesh(), node.name()), (Mesh::Meshtastic, "Ñandú"));
        assert_eq!(node.id(), NodeId::Meshtastic(0xabcd));
        let data = MESHTASTIC.split_once('#').unwrap().1;
        for link in [
            format!("meshtastic.org/v#{data}"),
            format!("HTTP://www.Meshtastic.org/V/?x=1#{data}=="),
        ] {
            assert_eq!(link.parse(), Ok(node.clone()), "{link}");
        }
    }

    #[test]
    fn meshcore_contact() {
        let link = format!("meshcore://contact/add?name=Example+Contact&public_key={KEY}&type=1");
        let contact = meshcore(&link);
        assert_eq!(
            (contact.name.as_str(), contact.kind),
            ("Example Contact", 1)
        );
        assert_eq!(NodeId::MeshCore(contact.key).full(), KEY);

        let key = KEY.to_uppercase();
        let link =
            format!(" MeshCore://contact/add/?type=2&public_key={key}&name=A%20Coru%C3%B1a%2B");
        let contact = meshcore(&link);
        assert_eq!((contact.name.as_str(), contact.kind), ("A Coruña+", 2));
        let link = format!("meshcore://contact/add?name=100%&public_key={KEY}");
        let contact = meshcore(&link);
        assert_eq!((contact.name.as_str(), contact.kind), ("100%", 1));
    }

    #[test]
    fn meshcore_card() {
        // An advert, flooded and with no path: key, time, signature, a
        // repeater with a place and a name.
        let card = format!(
            "meshcore://1100{KEY}01020304{}92{}{}{}",
            "ab".repeat(64),
            "40420f00",
            "80841eff",
            "466172756d"
        );
        let contact = meshcore(&card);
        assert_eq!((contact.name.as_str(), contact.kind), ("Farum", 2));
        assert_eq!(contact.place, (1_000_000, -14_777_216));
        assert_eq!(NodeId::MeshCore(contact.key).full(), KEY);
    }

    #[rstest]
    #[case::channel("https://meshtastic.org/e/#CgMSAQESBggBQANIAQ", LinkError::Channel)]
    #[case::channel_to_add("https://meshtastic.org/e/?add=true#CgMSAQE", LinkError::Channel)]
    #[case::meshcore_channel("meshcore://channel/add?name=P&secret=8b33", LinkError::Channel)]
    #[case::empty("", LinkError::Invalid)]
    #[case::other_site("https://example.org/v/#CM3XAg", LinkError::Invalid)]
    #[case::no_data("https://meshtastic.org/v/#", LinkError::Invalid)]
    #[case::not_base64("https://meshtastic.org/v/#a*b", LinkError::Invalid)]
    #[case::no_user("https://meshtastic.org/v/#CM3XAg", LinkError::Invalid)]
    // What is left of a link whose `&` the shell took for its own.
    #[case::cut("meshcore://contact/add?name=Ana", LinkError::Invalid)]
    #[case::short_key("meshcore://contact/add?name=Ana&public_key=9cd8", LinkError::Invalid)]
    #[case::bad_type(&format!("meshcore://contact/add?name=A&type=9&public_key={KEY}"), LinkError::Invalid)]
    #[case::no_name(&format!("meshcore://contact/add?name=&public_key={KEY}"), LinkError::Invalid)]
    #[case::short_card("meshcore://110001", LinkError::Invalid)]
    #[case::odd_card("meshcore://110", LinkError::Invalid)]
    fn rejected(#[case] link: &str, #[case] error: LinkError) {
        assert_eq!(link.parse::<SharedNode>(), Err(error));
    }
}
