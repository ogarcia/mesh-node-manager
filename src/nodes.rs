//! Pure node-selection logic — no I/O, no display.
//!
//! Turns the nodes a device keeps into a [`Plan`]: the list of nodes to show
//! and which of them are scheduled for removal, following the user's
//! [`Selection`].

use std::cmp::Reverse;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use clap::ValueEnum;

/// The networks a device may belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Mesh {
    Meshtastic,
    #[value(name = "meshcore")]
    MeshCore,
}

impl fmt::Display for Mesh {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Mesh::Meshtastic => "Meshtastic",
            Mesh::MeshCore => "MeshCore",
        })
    }
}

/// What a node is: its type in MeshCore, its role in Meshtastic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
pub enum NodeType {
    #[value(alias = "chat")]
    Companion,
    Room,
    Repeater,
    Sensor,
    Client,
    ClientMute,
    ClientHidden,
    ClientBase,
    Router,
    RouterLate,
    RouterClient,
    Tracker,
    Tak,
    TakTracker,
    LostAndFound,
    Unknown,
}

impl NodeType {
    /// Whether nodes of `mesh` can be of this type.
    pub fn exists_in(self, mesh: Mesh) -> bool {
        match self {
            NodeType::Repeater | NodeType::Sensor | NodeType::Unknown => true,
            NodeType::Companion | NodeType::Room => mesh == Mesh::MeshCore,
            _ => mesh == Mesh::Meshtastic,
        }
    }
}

/// The name it has in the command line.
impl fmt::Display for NodeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.to_possible_value().expect("no type is skipped");
        f.write_str(value.get_name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NodeId {
    Meshtastic(u32),
    /// The public key.
    MeshCore([u8; 32]),
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl NodeId {
    /// The whole id, where [`Display`](fmt::Display) shortens it.
    pub fn full(&self) -> String {
        match self {
            NodeId::Meshtastic(_) => self.to_string(),
            NodeId::MeshCore(key) => hex(key),
        }
    }

    fn matches(&self, reference: &NodeRef) -> bool {
        match self {
            NodeId::Meshtastic(num) => reference.num == Some(*num),
            NodeId::MeshCore(key) => reference
                .prefix
                .as_ref()
                .is_some_and(|prefix| hex(key).starts_with(prefix)),
        }
    }
}

/// `!aabbccdd` in Meshtastic; in MeshCore, the first six bytes of the key, as
/// the protocol itself shortens it.
impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeId::Meshtastic(num) => write!(f, "!{num:08x}"),
            NodeId::MeshCore(key) => f.write_str(&hex(&key[..6])),
        }
    }
}

/// A node as the user names it.  What it means depends on the network, which
/// is not known until the device answers: in Meshtastic, a node number
/// (`!aabbccdd`, `0xaabbccdd` or decimal); in MeshCore, the start of a public
/// key in hexadecimal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRef {
    text: String,
    num: Option<u32>,
    prefix: Option<String>,
}

impl NodeRef {
    /// Shorter than this, the start of a key says too little.
    const MIN_PREFIX: usize = 2;
    const MAX_PREFIX: usize = 64;
}

impl FromStr for NodeRef {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, ()> {
        let text = value.trim();
        let marked = text.strip_prefix('!').or_else(|| text.strip_prefix("0x"));
        let digits = marked.unwrap_or(text);
        // The number parsers also take a sign.
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(());
        }
        let num = match marked {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => digits.parse().ok(),
        };
        let prefix = (Self::MIN_PREFIX..=Self::MAX_PREFIX)
            .contains(&digits.len())
            .then(|| digits.to_lowercase());
        if num.is_none() && prefix.is_none() {
            return Err(());
        }
        Ok(NodeRef {
            text: text.to_string(),
            num,
            prefix,
        })
    }
}

impl fmt::Display for NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Marks a device keeps on its nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeFlag {
    Favorite,
    /// Only in Meshtastic.
    Ignored,
}

/// A node a device keeps, whatever its network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: NodeId,
    pub name: Option<String>,
    /// Only in Meshtastic.
    pub short_name: Option<String>,
    /// Only in Meshtastic.
    pub hw_model: Option<String>,
    pub kind: NodeType,
    /// Repeaters on the route to it.  Only in MeshCore, where a node may have
    /// no known route.
    pub hops: Option<u8>,
    /// Unix time it was last heard, `None` when the device never recorded one
    /// (e.g. it had no valid clock at the time).
    pub last_heard: Option<u32>,
    /// The device never received a complete NodeInfo for this node.  Only in
    /// Meshtastic.
    pub unknown: bool,
    pub favorite: bool,
    pub ignored: bool,
    /// Matches the selection but is kept because it is a favorite or ignored.
    pub protected: bool,
    /// Scheduled for removal.
    pub delete: bool,
}

impl Node {
    /// A node of which only the id is known.
    pub fn new(id: NodeId) -> Self {
        Node {
            id,
            name: None,
            short_name: None,
            hw_model: None,
            kind: NodeType::Unknown,
            hops: None,
            last_heard: None,
            unknown: false,
            favorite: false,
            ignored: false,
            protected: false,
            delete: false,
        }
    }
}

/// A name as it can be shown: anyone on the air chooses their own, so control
/// characters, which a terminal would obey, are dropped.
pub fn clean_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Which nodes the user wants removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Filter(Filter),
    /// Exactly these nodes.
    Explicit(Vec<NodeRef>),
}

/// Nodes matching every given criterion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub unknown: bool,
    /// Any of these; empty means any type.
    pub types: Vec<NodeType>,
    pub older_than: Option<Duration>,
    /// With `older_than`, also match nodes with no last-heard time.
    pub include_never: bool,
}

impl Filter {
    pub fn matches(&self, node: &Node, now: u64) -> bool {
        let stale = self.older_than.is_none_or(|age| match node.last_heard {
            Some(t) => now.saturating_sub(t.into()) > age.as_secs(),
            None => self.include_never,
        });
        let of_type = self.types.is_empty() || self.types.contains(&node.kind);
        (!self.unknown || node.unknown) && of_type && stale
    }
}

/// Why a node named by the user is left alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skip {
    NotFound(NodeRef),
    /// Several nodes have a key that starts like that.
    Ambiguous(NodeRef, Vec<NodeId>),
    Own(NodeId),
    Favorite(NodeId),
    Ignored(NodeId),
}

/// Find the node `reference` names among `nodes`.
pub fn find<'a>(
    reference: &NodeRef,
    own: Option<&Node>,
    nodes: &'a [Node],
) -> Result<&'a Node, Skip> {
    let own = own.filter(|n| n.id.matches(reference));
    let found: Vec<&Node> = nodes.iter().filter(|n| n.id.matches(reference)).collect();
    match (own, found.as_slice()) {
        (None, []) => Err(Skip::NotFound(reference.clone())),
        (None, [node]) => Ok(node),
        (Some(own), []) => Err(Skip::Own(own.id)),
        _ => Err(Skip::Ambiguous(
            reference.clone(),
            own.into_iter().chain(found).map(|n| n.id).collect(),
        )),
    }
}

/// Result of applying a [`Selection`] to the nodes of a device.
#[derive(Debug, Default)]
pub struct Plan {
    /// Every node to display, without the device's own (only the requested
    /// ones for [`Selection::Explicit`]).
    pub nodes: Vec<Node>,
    /// Requested nodes that will not be removed.
    pub skipped: Vec<Skip>,
}

impl Plan {
    pub fn to_delete(&self) -> impl Iterator<Item = &Node> {
        self.nodes.iter().filter(|n| n.delete)
    }

    pub fn delete_count(&self) -> usize {
        self.to_delete().count()
    }

    pub fn protected_count(&self) -> usize {
        self.nodes.iter().filter(|n| n.protected).count()
    }

    /// Nodes that `--older-than` left alone only because they have no
    /// last-heard time.
    pub fn never_heard_kept(&self, selection: &Selection) -> usize {
        let Selection::Filter(filter) = selection else {
            return 0;
        };
        if filter.older_than.is_none() || filter.include_never {
            return 0;
        }
        let with_never = Filter {
            include_never: true,
            ..filter.clone()
        };
        self.nodes
            .iter()
            .filter(|n| n.last_heard.is_none() && with_never.matches(n, 0))
            .count()
    }
}

/// Build the removal plan for `nodes`, which do not include the device's
/// `own`.
///
/// `now` is the current Unix time.  Favorites and ignored nodes are never
/// removed: the device keeps both marks with the node, so removing it would
/// also drop them.
pub fn plan(own: Option<&Node>, nodes: Vec<Node>, selection: &Selection, now: u64) -> Plan {
    let mut plan = Plan::default();
    match selection {
        Selection::Filter(filter) => {
            plan.nodes = nodes;
            for node in &mut plan.nodes {
                let matches = filter.matches(node, now);
                node.protected = matches && (node.favorite || node.ignored);
                node.delete = matches && !node.protected;
            }
        }
        Selection::Explicit(references) => {
            for reference in references {
                let mut node = match find(reference, own, &nodes) {
                    Ok(node) => node.clone(),
                    Err(skip) => {
                        if !plan.skipped.contains(&skip) {
                            plan.skipped.push(skip);
                        }
                        continue;
                    }
                };
                if plan.nodes.iter().any(|n| n.id == node.id) {
                    continue;
                }
                if node.favorite {
                    plan.skipped.push(Skip::Favorite(node.id));
                } else if node.ignored {
                    plan.skipped.push(Skip::Ignored(node.id));
                }
                node.protected = node.favorite || node.ignored;
                node.delete = !node.protected;
                plan.nodes.push(node);
            }
        }
    }
    plan
}

/// Column to sort the node table by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum SortKey {
    #[default]
    Date,
    Name,
    Id,
    Type,
    Hardware,
}

/// Sort nodes in place.
///
/// Dates sort newest first (never heard last) and text columns A→Z;
/// `reverse` flips either order.  Ties keep a stable order by id.
pub fn sort_nodes(nodes: &mut [Node], key: SortKey, reverse: bool) {
    let text = |s: &Option<String>| s.as_deref().map(str::to_lowercase);
    nodes.sort_by_key(|n| n.id);
    match key {
        SortKey::Date => nodes.sort_by_key(|n| Reverse(n.last_heard)),
        // Nodes without the field go last in A→Z order.
        SortKey::Name => nodes.sort_by_key(|n| (n.name.is_none(), text(&n.name))),
        SortKey::Hardware => nodes.sort_by_key(|n| (n.hw_model.is_none(), text(&n.hw_model))),
        SortKey::Type => {
            nodes.sort_by_key(|n| (n.kind == NodeType::Unknown, n.kind.to_string()));
        }
        SortKey::Id => {}
    }
    if reverse {
        nodes.reverse();
    }
}

/// Format a duration in seconds as e.g. `3d 2h 15m`, omitting zero parts
/// but never returning an empty string.
pub fn human_delta(secs: u64) -> String {
    let (days, hours, minutes) = (secs / 86_400, secs % 86_400 / 3_600, secs % 3_600 / 60);
    let mut parts = Vec::new();
    if days > 0 {
        parts.push(format!("{days}d"));
    }
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if minutes > 0 || parts.is_empty() {
        parts.push(format!("{minutes}m"));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const NOW: u64 = 1_800_000_000;

    fn node(num: u32, unknown: bool, days_ago: Option<u32>) -> Node {
        Node {
            name: (!unknown).then(|| format!("Node {num}")),
            hw_model: (!unknown).then(|| "HELTEC_V3".to_string()),
            kind: if unknown {
                NodeType::Unknown
            } else {
                NodeType::Client
            },
            last_heard: days_ago.map(|d| NOW as u32 - d * 86_400),
            unknown,
            ..Node::new(NodeId::Meshtastic(num))
        }
    }

    fn own() -> Node {
        node(1, false, None)
    }

    /// Known and unknown nodes heard recently, long ago and never.
    fn nodes() -> Vec<Node> {
        let mut nodes = vec![
            node(0x10, false, Some(1)),
            node(0x11, false, Some(30)),
            node(0x12, false, None),
            node(0x20, true, Some(1)),
            node(0x21, true, Some(30)),
            node(0x22, true, None),
        ];
        nodes[1].kind = NodeType::Router;
        nodes
    }

    fn meshcore(start: &[u8]) -> Node {
        let mut key = [0x55; 32];
        key[..start.len()].copy_from_slice(start);
        Node::new(NodeId::MeshCore(key))
    }

    fn nums<'a>(nodes: impl IntoIterator<Item = &'a Node>) -> Vec<u32> {
        nodes
            .into_iter()
            .map(|n| match n.id {
                NodeId::Meshtastic(num) => num,
                NodeId::MeshCore(_) => panic!("not a number"),
            })
            .collect()
    }

    fn filter(
        unknown: bool,
        types: &[NodeType],
        older_days: Option<u64>,
        include_never: bool,
    ) -> Selection {
        Selection::Filter(Filter {
            unknown,
            types: types.to_vec(),
            older_than: older_days.map(|d| Duration::from_secs(d * 86_400)),
            include_never,
        })
    }

    fn reference(text: &str) -> NodeRef {
        text.parse().unwrap()
    }

    #[rstest]
    #[case::unknown(filter(true, &[], None, false), &[0x20, 0x21, 0x22])]
    #[case::older(filter(false, &[], Some(7), false), &[0x11, 0x21])]
    #[case::older_never(filter(false, &[], Some(7), true), &[0x11, 0x12, 0x21, 0x22])]
    #[case::unknown_older(filter(true, &[], Some(7), false), &[0x21])]
    #[case::unknown_older_never(filter(true, &[], Some(7), true), &[0x21, 0x22])]
    #[case::one_type(filter(false, &[NodeType::Router], None, false), &[0x11])]
    #[case::types(filter(false, &[NodeType::Router, NodeType::Client], None, false),
        &[0x10, 0x11, 0x12])]
    #[case::type_older(filter(false, &[NodeType::Client], Some(7), false), &[])]
    #[case::type_older_never(filter(false, &[NodeType::Client], Some(7), true), &[0x12])]
    fn filter_selection(#[case] selection: Selection, #[case] expected: &[u32]) {
        let plan = plan(Some(&own()), nodes(), &selection, NOW);
        assert_eq!(nums(plan.to_delete()), expected);
        assert_eq!(plan.nodes.len(), 6);
    }

    #[test]
    fn favorites_and_ignored_are_protected() {
        let mut nodes = nodes();
        nodes[3].favorite = true;
        nodes[4].ignored = true;
        let plan = plan(None, nodes, &filter(true, &[], None, false), NOW);
        assert_eq!(nums(plan.to_delete()), [0x22]);
        assert_eq!(plan.protected_count(), 2);
    }

    #[rstest]
    #[case::older(filter(false, &[], Some(7), false), 2)]
    #[case::other_criteria_count(filter(true, &[], Some(7), false), 1)]
    #[case::included(filter(false, &[], Some(7), true), 0)]
    #[case::no_age(filter(true, &[], None, false), 0)]
    fn never_heard_kept(#[case] selection: Selection, #[case] expected: usize) {
        let plan = plan(None, nodes(), &selection, NOW);
        assert_eq!(plan.never_heard_kept(&selection), expected);
    }

    #[test]
    fn explicit_selection() {
        let mut nodes = nodes();
        nodes[1].favorite = true;
        nodes[2].ignored = true;
        let refs = ["!10", "16", "!11", "!12", "!1", "!99", "!99"].map(reference);
        let plan = plan(Some(&own()), nodes, &Selection::Explicit(refs.into()), NOW);
        assert_eq!(nums(plan.to_delete()), [0x10]);
        assert_eq!(nums(&plan.nodes), [0x10, 0x11, 0x12]);
        assert_eq!(
            plan.skipped,
            [
                Skip::Favorite(NodeId::Meshtastic(0x11)),
                Skip::Ignored(NodeId::Meshtastic(0x12)),
                Skip::Own(NodeId::Meshtastic(1)),
                Skip::NotFound(reference("!99")),
            ]
        );
    }

    #[test]
    fn keys_are_found_by_their_start() {
        let own = meshcore(&[0xaa, 0x01]);
        let nodes = [
            meshcore(&[0xbb, 0x10]),
            meshcore(&[0xbb, 0x20]),
            meshcore(&[0xaa, 0x02]),
        ];
        let find = |text: &str| find(&reference(text), Some(&own), &nodes).map(|n| n.id);

        assert_eq!(find("bb1"), Ok(nodes[0].id));
        assert_eq!(find("BB20"), Ok(nodes[1].id));
        assert_eq!(find(&nodes[2].id.full()), Ok(nodes[2].id));
        assert_eq!(find("aa01"), Err(Skip::Own(own.id)));
        assert_eq!(find("cc"), Err(Skip::NotFound(reference("cc"))));
        assert_eq!(
            find("bb"),
            Err(Skip::Ambiguous(
                reference("bb"),
                vec![nodes[0].id, nodes[1].id]
            ))
        );
        // Not even the device's own node is chosen over another.
        assert_eq!(
            find("aa"),
            Err(Skip::Ambiguous(reference("aa"), vec![own.id, nodes[2].id]))
        );
    }

    #[rstest]
    #[case("!aabbccdd", Some(0xaabbccdd), Some("aabbccdd"))]
    #[case("0x10", Some(16), Some("10"))]
    #[case("42", Some(42), Some("42"))]
    #[case("7", Some(7), None)]
    #[case("AABBCCDDEEFF", None, Some("aabbccddeeff"))]
    fn reference_valid(#[case] text: &str, #[case] num: Option<u32>, #[case] prefix: Option<&str>) {
        let r = reference(text);
        assert_eq!((r.num, r.prefix.as_deref()), (num, prefix));
    }

    #[rstest]
    #[case("")]
    #[case("!")]
    #[case("!zz")]
    #[case("node")]
    #[case("+7")]
    #[case("a")]
    #[case("a".repeat(65))]
    fn reference_invalid(#[case] text: impl AsRef<str>) {
        assert!(text.as_ref().parse::<NodeRef>().is_err());
    }

    #[test]
    fn names_cannot_drive_the_terminal() {
        assert_eq!(clean_name(" a\x1b[2J\nb ").as_deref(), Some("a[2Jb"));
        assert_eq!(clean_name("\0 "), None);
    }

    fn sorted(key: SortKey, reverse: bool) -> Vec<u32> {
        let mut nodes = nodes();
        sort_nodes(&mut nodes, key, reverse);
        nums(&nodes)
    }

    #[rstest]
    #[case(SortKey::Date, &[0x10, 0x20, 0x11, 0x21, 0x12, 0x22])]
    #[case(SortKey::Name, &[0x10, 0x11, 0x12, 0x20, 0x21, 0x22])]
    #[case(SortKey::Id, &[0x10, 0x11, 0x12, 0x20, 0x21, 0x22])]
    #[case(SortKey::Type, &[0x10, 0x12, 0x11, 0x20, 0x21, 0x22])]
    #[case(SortKey::Hardware, &[0x10, 0x11, 0x12, 0x20, 0x21, 0x22])]
    fn sorting(#[case] key: SortKey, #[case] expected: &[u32]) {
        assert_eq!(sorted(key, false), expected);
        let reversed: Vec<u32> = expected.iter().rev().copied().collect();
        assert_eq!(sorted(key, true), reversed);
    }

    #[rstest]
    #[case(0, "0m")]
    #[case(59, "0m")]
    #[case(60, "1m")]
    #[case(3_600, "1h")]
    #[case(86_400, "1d")]
    #[case(3 * 86_400 + 2 * 3_600 + 15 * 60, "3d 2h 15m")]
    #[case(86_400 + 60, "1d 1m")]
    fn human_delta_formats(#[case] secs: u64, #[case] expected: &str) {
        assert_eq!(human_delta(secs), expected);
    }
}
