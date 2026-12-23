//! Session with a Meshtastic device.
//!
//! The device sends its nodedb during the config handshake.  Admin requests
//! (node removal, flags, clock) are packets addressed to the device itself.

mod frame;

/// Generated from the files vendored under `protobufs/`.
#[allow(clippy::all, dead_code, rustdoc::all)]
mod protobufs {
    include!(concat!(env!("OUT_DIR"), "/meshtastic.rs"));
}

use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use prost::Message;
use tokio::time::Instant;

use crate::device::{Added, Outcome};
use crate::link::{Framed, Framing, Link};
use crate::nodes::{Node, NodeFlag, NodeId, NodeType, clean_name};
use crate::{debug, fl, info};
pub use frame::Frames;
pub use protobufs::SharedContact;
use protobufs::config::device_config::Role;
use protobufs::{
    AdminMessage, Data, FromRadio, HardwareModel, MeshPacket, NodeInfo, PortNum, Routing, ToRadio,
    admin_message, from_radio, mesh_packet, routing, to_radio,
};

pub const DEFAULT_TCP_PORT: u16 = 4403;

/// Maximum time to wait for the device to finish sending its config and
/// nodedb.  Large nodedbs over serial can take a while.
const CONFIG_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum time to wait for the device to acknowledge an admin request.
const ACK_TIMEOUT: Duration = Duration::from_secs(10);

/// A random number, as packet ids and config requests need.
fn random_id() -> u32 {
    let bytes = RandomState::new().build_hasher().finish().to_le_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]).max(1)
}

/// The request that starts the config handshake.
pub struct Hello {
    id: u32,
    frame: Vec<u8>,
}

impl Hello {
    pub fn new() -> Self {
        loop {
            let id = random_id();
            let frame = Frames::encode(&to_radio(to_radio::PayloadVariant::WantConfigId(id)));
            // While probing, a MeshCore device may read this too: it must not
            // find the start of one of its own frames in it.  And the
            // firmware gives a special meaning to a few small numbers.
            if id > 0x00ff_ffff && !frame.contains(&b'<') {
                return Hello { id, frame };
            }
        }
    }

    pub fn frame(&self) -> &[u8] {
        &self.frame
    }

    /// Bytes that wake a sleeping device up, over serial.
    pub fn wake_up() -> &'static [u8] {
        &[frame::START2; 32]
    }
}

/// Whether `payload` comes from a Meshtastic device.
pub fn recognises(payload: &[u8]) -> bool {
    FromRadio::decode(payload).is_ok_and(|m| m.payload_variant.is_some())
}

/// Read a contact as links share it; `None` if it is not one the firmware
/// would take.
pub fn shared_contact(bytes: &[u8]) -> Option<SharedContact> {
    let contact = SharedContact::decode(bytes).ok()?;
    let key = &contact.user.as_ref()?.public_key;
    (contact.node_num != 0 && matches!(key.len(), 0 | 32)).then_some(contact)
}

fn to_radio(variant: to_radio::PayloadVariant) -> Vec<u8> {
    ToRadio {
        payload_variant: Some(variant),
    }
    .encode_to_vec()
}

pub struct Radio {
    link: Framed<Frames>,
    my_node_num: u32,
    nodes: BTreeMap<u32, NodeInfo>,
}

impl Radio {
    /// Download the nodedb, once `hello` has been sent.  `received` is what
    /// the device has already answered.
    pub async fn open(link: Link, received: &[u8], hello: &Hello) -> Result<Self> {
        let mut radio = Radio {
            link: Framed::new(link, received),
            my_node_num: 0,
            nodes: BTreeMap::new(),
        };
        radio.read_config(hello.id).await?;
        Ok(radio)
    }

    async fn receive(&mut self, deadline: Instant) -> Result<Option<from_radio::PayloadVariant>> {
        while let Some(payload) = self.link.receive(deadline).await? {
            match FromRadio::decode(payload.as_slice()) {
                Ok(message) if message.payload_variant.is_some() => {
                    return Ok(message.payload_variant);
                }
                Ok(_) => {}
                Err(e) => debug!("unreadable message: {e}"),
            }
        }
        Ok(None)
    }

    async fn read_config(&mut self, config_id: u32) -> Result<()> {
        use from_radio::PayloadVariant as P;
        let deadline = Instant::now() + CONFIG_TIMEOUT;
        loop {
            let message = self
                .receive(deadline)
                .await?
                .ok_or_else(|| anyhow!(fl!("error-nodes-timeout")))?;
            match message {
                P::MyInfo(info) => {
                    debug!("own node !{:08x}", info.my_node_num);
                    self.my_node_num = info.my_node_num;
                }
                P::NodeInfo(node) => {
                    debug!("node !{:08x}", node.num);
                    self.nodes.insert(node.num, node);
                }
                P::ConfigCompleteId(id) if id == config_id => break,
                _ => {}
            }
        }
        info!("config complete: {} node(s)", self.nodes.len());
        if self.my_node_num == 0 {
            bail!(fl!("error-no-own-node"));
        }
        Ok(())
    }

    pub fn own(&self) -> Option<Node> {
        self.nodes.get(&self.my_node_num).map(to_node)
    }

    /// Every node but the device's own.
    pub fn nodes(&self) -> Vec<Node> {
        self.nodes
            .values()
            .filter(|n| n.num != self.my_node_num)
            .map(to_node)
            .collect()
    }

    pub async fn remove(&mut self, num: u32) -> Result<Outcome> {
        self.request(admin_message::PayloadVariant::RemoveByNodenum(num))
            .await
    }

    /// Add a node, or complete what the device knows of it.
    pub async fn add(&mut self, contact: &SharedContact) -> Result<Added> {
        let known = self.nodes.get(&contact.node_num);
        if let Some(node) = known
            && let Some(user) = node.user.as_ref()
        {
            let key = contact.user.as_ref().map_or(&[][..], |u| &u.public_key);
            if key.is_empty() || key == user.public_key {
                return Ok(Added::Already);
            }
            // The firmware would not replace it, and would not say so.
            if node.is_key_manually_verified && !contact.manually_verified {
                bail!(fl!("error-key-verified"));
            }
        }
        let added = if known.is_some() {
            Added::Updated
        } else {
            Added::New
        };
        self.request(admin_message::PayloadVariant::AddContact(contact.clone()))
            .await
            .map(added)
    }

    pub async fn set_flag(&mut self, num: u32, flag: NodeFlag, on: bool) -> Result<Outcome> {
        use admin_message::PayloadVariant as P;
        self.request(match (flag, on) {
            (NodeFlag::Favorite, true) => P::SetFavoriteNode(num),
            (NodeFlag::Favorite, false) => P::RemoveFavoriteNode(num),
            (NodeFlag::Ignored, true) => P::SetIgnoredNode(num),
            (NodeFlag::Ignored, false) => P::RemoveIgnoredNode(num),
        })
        .await
    }

    pub async fn set_time(&mut self, epoch_secs: u32) -> Result<Outcome> {
        self.request(admin_message::PayloadVariant::SetTimeOnly(epoch_secs))
            .await
    }

    /// Send an admin request to the device and wait for its acknowledgement.
    async fn request(&mut self, request: admin_message::PayloadVariant) -> Result<Outcome> {
        debug!("admin request {request:?}");
        let id = random_id();
        let admin = AdminMessage {
            payload_variant: Some(request),
            ..Default::default()
        };
        let packet = MeshPacket {
            from: self.my_node_num,
            to: self.my_node_num,
            id,
            payload_variant: Some(mesh_packet::PayloadVariant::Decoded(Data {
                portnum: PortNum::AdminApp as i32,
                payload: admin.encode_to_vec(),
                want_response: true,
                ..Default::default()
            })),
            ..Default::default()
        };
        self.link
            .send(&to_radio(to_radio::PayloadVariant::Packet(packet)))
            .await?;
        self.wait_for_ack(id).await
    }

    /// Wait for the routing packet that answers `request_id`.
    async fn wait_for_ack(&mut self, request_id: u32) -> Result<Outcome> {
        let deadline = Instant::now() + ACK_TIMEOUT;
        while let Some(message) = self.receive(deadline).await? {
            let from_radio::PayloadVariant::Packet(packet) = message else {
                continue;
            };
            let Some(mesh_packet::PayloadVariant::Decoded(data)) = packet.payload_variant else {
                continue;
            };
            if data.request_id != request_id || data.portnum != PortNum::RoutingApp as i32 {
                continue;
            }
            return match Routing::decode(data.payload.as_slice())?.variant {
                Some(routing::Variant::ErrorReason(code)) if code != 0 => {
                    let reason = routing::Error::try_from(code)
                        .map_or_else(|_| code.to_string(), |e| e.as_str_name().to_string());
                    Err(anyhow!(fl!("error-rejected", reason = reason)))
                }
                _ => Ok(Outcome::Confirmed),
            };
        }
        info!("no acknowledgement for request {request_id:#x}");
        Ok(Outcome::Unconfirmed)
    }

    pub async fn close(mut self) -> Result<()> {
        // Lets a device on serial go back to printing its log.
        let bye = to_radio(to_radio::PayloadVariant::Disconnect(true));
        if let Err(e) = self.link.send(&bye).await {
            debug!("saying goodbye: {e:#}");
        }
        self.link.close().await
    }
}

fn node_type(role: i32) -> NodeType {
    match Role::try_from(role) {
        Ok(Role::Client) => NodeType::Client,
        Ok(Role::ClientMute) => NodeType::ClientMute,
        Ok(Role::ClientHidden) => NodeType::ClientHidden,
        Ok(Role::ClientBase) => NodeType::ClientBase,
        Ok(Role::Router) => NodeType::Router,
        Ok(Role::RouterLate) => NodeType::RouterLate,
        #[allow(deprecated)]
        Ok(Role::RouterClient) => NodeType::RouterClient,
        #[allow(deprecated)]
        Ok(Role::Repeater) => NodeType::Repeater,
        Ok(Role::Tracker) => NodeType::Tracker,
        Ok(Role::Sensor) => NodeType::Sensor,
        Ok(Role::Tak) => NodeType::Tak,
        Ok(Role::TakTracker) => NodeType::TakTracker,
        Ok(Role::LostAndFound) => NodeType::LostAndFound,
        Err(_) => NodeType::Unknown,
    }
}

fn to_node(info: &NodeInfo) -> Node {
    let user = info.user.as_ref();
    let hw_model = user
        .map(|u| u.hw_model)
        .filter(|&hw| hw != HardwareModel::Unset as i32);
    Node {
        name: user.and_then(|u| clean_name(&u.long_name)),
        short_name: user.and_then(|u| clean_name(&u.short_name)),
        kind: user.map_or(NodeType::Unknown, |u| node_type(u.role)),
        hw_model: hw_model.map(|hw| {
            HardwareModel::try_from(hw)
                .map_or_else(|_| format!("#{hw}"), |m| m.as_str_name().to_string())
        }),
        last_heard: (info.last_heard != 0).then_some(info.last_heard),
        // Without a complete NodeInfo there is no hardware model.
        unknown: hw_model.is_none(),
        favorite: info.is_favorite,
        ignored: info.is_ignored,
        ..Node::new(NodeId::Meshtastic(info.num))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protobufs::{MyNodeInfo, User};
    use rstest::rstest;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

    fn info(num: u32, hw: Option<HardwareModel>, last_heard: u32) -> NodeInfo {
        NodeInfo {
            num,
            user: hw.map(|hw| User {
                long_name: format!("Node {num}"),
                hw_model: hw as i32,
                role: Role::RouterLate as i32,
                ..Default::default()
            }),
            last_heard,
            ..Default::default()
        }
    }

    #[test]
    fn known_node() {
        let n = to_node(&info(0xaabbccdd, Some(HardwareModel::Tbeam), 42));
        assert_eq!(n.id.to_string(), "!aabbccdd");
        assert_eq!(n.name.as_deref(), Some("Node 2864434397"));
        assert_eq!(n.short_name, None);
        assert_eq!(n.hw_model.as_deref(), Some("TBEAM"));
        assert_eq!(n.kind, NodeType::RouterLate);
        assert_eq!(n.last_heard, Some(42));
        assert!(!n.unknown);
    }

    #[rstest]
    #[case::no_user(None, NodeType::Unknown)]
    #[case::hw_unset(Some(HardwareModel::Unset), NodeType::RouterLate)]
    fn unknown_node(#[case] hw: Option<HardwareModel>, #[case] kind: NodeType) {
        let n = to_node(&info(5, hw, 0));
        assert!(n.unknown);
        assert_eq!((n.hw_model, n.last_heard, n.kind), (None, None, kind));
    }

    #[test]
    fn hello_cannot_be_taken_for_meshcore() {
        for _ in 0..2_000 {
            assert!(!Hello::new().frame().contains(&b'<'));
        }
    }

    fn from_radio(variant: from_radio::PayloadVariant) -> Vec<u8> {
        Frames::encode(
            &FromRadio {
                payload_variant: Some(variant),
                ..Default::default()
            }
            .encode_to_vec(),
        )
    }

    async fn open(hello: &Hello) -> (Radio, DuplexStream) {
        use from_radio::PayloadVariant as P;
        let (ours, device) = tokio::io::duplex(4096);
        let mut received = from_radio(P::MyInfo(MyNodeInfo {
            my_node_num: 1,
            ..Default::default()
        }));
        received.extend(from_radio(P::NodeInfo(info(1, None, 0))));
        received.extend(from_radio(P::NodeInfo(info(2, None, 0))));
        // The end of some other handshake is not ours.
        received.extend(from_radio(P::ConfigCompleteId(7)));
        received.extend(from_radio(P::NodeInfo(info(3, None, 0))));
        received.extend(from_radio(P::ConfigCompleteId(hello.id)));
        let radio = Radio::open(Link::new(ours), &received, hello).await;
        (radio.unwrap(), device)
    }

    #[tokio::test]
    async fn reads_the_nodedb() {
        let (radio, _device) = open(&Hello::new()).await;
        assert_eq!(radio.own().unwrap().id, NodeId::Meshtastic(1));
        let ids: Vec<_> = radio.nodes().iter().map(|n| n.id).collect();
        assert_eq!(ids, [NodeId::Meshtastic(2), NodeId::Meshtastic(3)]);
    }

    /// Answer the next request with a routing `error`.
    async fn answer(device: &mut DuplexStream, error: routing::Error) -> AdminMessage {
        let mut parser = Frames::default();
        let mut buf = [0; 1024];
        let request = loop {
            let n = device.read(&mut buf).await.unwrap();
            if let Some(payload) = parser.feed(&buf[..n]).pop() {
                break ToRadio::decode(payload.as_slice()).unwrap();
            }
        };
        let Some(to_radio::PayloadVariant::Packet(packet)) = request.payload_variant else {
            panic!("not a packet");
        };
        let Some(mesh_packet::PayloadVariant::Decoded(data)) = packet.payload_variant else {
            panic!("not decoded");
        };
        let routing = Routing {
            variant: Some(routing::Variant::ErrorReason(error as i32)),
            ..Default::default()
        };
        // Another request's acknowledgement first.
        for request_id in [packet.id.wrapping_add(1), packet.id] {
            let ack = MeshPacket {
                payload_variant: Some(mesh_packet::PayloadVariant::Decoded(Data {
                    portnum: PortNum::RoutingApp as i32,
                    payload: routing.encode_to_vec(),
                    request_id,
                    ..Default::default()
                })),
                ..Default::default()
            };
            device
                .write_all(&from_radio(from_radio::PayloadVariant::Packet(ack)))
                .await
                .unwrap();
        }
        AdminMessage::decode(data.payload.as_slice()).unwrap()
    }

    fn contact(num: u32, key: &[u8]) -> SharedContact {
        SharedContact {
            node_num: num,
            user: Some(User {
                long_name: "Ana".into(),
                public_key: key.to_vec(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn shared_contacts_are_checked() {
        let read = |c: SharedContact| shared_contact(&c.encode_to_vec());
        for key in [&[][..], &[7; 32]] {
            assert_eq!(read(contact(5, key)), Some(contact(5, key)));
        }
        assert_eq!(read(contact(5, &[7; 31])), None);
        assert_eq!(read(contact(0, &[7; 32])), None);
        assert_eq!(shared_contact(&[0xff]), None);
    }

    #[tokio::test]
    async fn adds_or_completes_nodes() {
        let (mut radio, mut device) = open(&Hello::new()).await;
        let new = contact(9, &[7; 32]);
        let (done, request) =
            tokio::join!(radio.add(&new), answer(&mut device, routing::Error::None));
        assert_eq!(done.unwrap(), Added::New(Outcome::Confirmed));
        assert_eq!(
            request.payload_variant,
            Some(admin_message::PayloadVariant::AddContact(new.clone()))
        );

        // Known only by its number.
        let partial = contact(2, &[]);
        let (done, _) = tokio::join!(
            radio.add(&partial),
            answer(&mut device, routing::Error::None)
        );
        assert_eq!(done.unwrap(), Added::Updated(Outcome::Confirmed));

        let mut known = info(9, Some(HardwareModel::Tbeam), 0);
        known.user = new.user.clone();
        known.is_key_manually_verified = true;
        radio.nodes.insert(9, known);
        for key in [&[][..], &[7; 32]] {
            assert_eq!(radio.add(&contact(9, key)).await.unwrap(), Added::Already);
        }
        assert!(radio.add(&contact(9, &[8; 32])).await.is_err());
    }

    #[tokio::test]
    async fn requests_are_acknowledged_or_rejected() {
        let (mut radio, mut device) = open(&Hello::new()).await;
        let (done, request) =
            tokio::join!(radio.remove(2), answer(&mut device, routing::Error::None));
        assert_eq!(done.unwrap(), Outcome::Confirmed);
        assert_eq!(
            request.payload_variant,
            Some(admin_message::PayloadVariant::RemoveByNodenum(2))
        );
        let (done, _) = tokio::join!(
            radio.set_flag(2, NodeFlag::Ignored, true),
            answer(&mut device, routing::Error::NotAuthorized)
        );
        assert!(done.unwrap_err().to_string().contains("NOT_AUTHORIZED"));
    }
}
