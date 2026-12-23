//! Command-line interface.
//!
//! The arguments are declared with clap's derive API; [`command`] then
//! overlays the translated help texts, which have to be set at runtime.

use std::time::Duration;

use clap::error::ErrorKind;
use clap::{
    ArgAction, Args, Command, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum,
};

use crate::device::Target;
use crate::fl;
use crate::nodes::{Filter, Mesh, NodeRef, NodeType, SortKey};
use crate::share::{LinkError, SharedNode};

/// Environment variables that say what the connection options do not.
const ENV_SERIAL: &str = "MESH_NODE_MANAGER_SERIAL";
const ENV_TCP: &str = "MESH_NODE_MANAGER_TCP";
const ENV_MESH: &str = "MESH_NODE_MANAGER_MESH";

#[derive(Parser, Debug)]
#[command(name = "mesh-node-manager", version)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    disable_help_subcommand = true
)]
pub struct Cli {
    #[arg(short, long, global = true, visible_alias = "port", value_name = "DEVICE",
          num_args = 0..=1, default_missing_value = "", conflicts_with = "tcp")]
    pub serial: Option<String>,

    #[arg(short, long, global = true, visible_alias = "host", value_name = "HOST",
          num_args = 0..=1, default_missing_value = "localhost", value_parser = parse_host)]
    pub tcp: Option<(String, Option<u16>)>,

    #[arg(short, long, global = true, value_enum, value_name = "MESH")]
    pub mesh: Option<Mesh>,

    #[arg(short, long, global = true, action = ArgAction::Count)]
    pub verbose: u8,

    #[arg(short, long, global = true, action = ArgAction::Help)]
    help: Option<bool>,

    #[arg(short = 'V', long, action = ArgAction::Version)]
    version: Option<bool>,

    /// What to do; lists the nodes when omitted.
    #[command(subcommand)]
    pub command: Option<Cmd>,
}

#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
#[command(disable_help_flag = true)]
pub enum Cmd {
    List(ListArgs),
    Clean(CleanArgs),
    Remove(RemoveArgs),
    Add(AddArgs),
    Favorite(NodeArgs),
    Unfavorite(NodeArgs),
    Ignore(NodeArgs),
    Unignore(NodeArgs),
    SetTime,
}

impl Default for Cmd {
    fn default() -> Self {
        Cmd::List(ListArgs::default())
    }
}

/// Selection by type.
#[derive(Args, Debug, Clone, Default, PartialEq, Eq)]
pub struct TypeArgs {
    #[arg(
        short = 'T',
        long = "type",
        value_enum,
        value_name = "TYPE",
        value_delimiter = ','
    )]
    pub types: Vec<NodeType>,
}

#[derive(Args, Debug, Clone, Default, PartialEq, Eq)]
pub struct ListArgs {
    #[command(flatten)]
    pub types: TypeArgs,

    #[command(flatten)]
    pub view: ViewArgs,
}

/// Table sorting.
#[derive(Args, Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewArgs {
    #[arg(long, value_enum, default_value_t)]
    pub sort_by: SortKey,

    #[arg(long)]
    pub reverse: bool,
}

/// Confirmation for commands that remove nodes.
#[derive(Args, Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfirmArgs {
    #[arg(short = 'n', long, conflicts_with = "yes")]
    pub dry_run: bool,

    #[arg(short, long)]
    pub yes: bool,
}

#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct CleanArgs {
    #[arg(short, long)]
    pub unknown: bool,

    #[command(flatten)]
    pub types: TypeArgs,

    #[arg(short, long, value_name = "DURATION", value_parser = parse_duration)]
    pub older_than: Option<Duration>,

    #[arg(long, requires = "older_than")]
    pub include_never: bool,

    #[command(flatten)]
    pub view: ViewArgs,

    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

impl CleanArgs {
    /// The nodes to select in `mesh`.
    ///
    /// With no criterion at all, those partially known.  MeshCore has none
    /// such, and nothing else would be safe to assume: it is an error.
    pub fn filter(&self, mesh: Mesh) -> Result<Filter, String> {
        if self.unknown && mesh == Mesh::MeshCore {
            return Err(fl!("error-not-in-mesh", what = "--unknown", mesh = mesh));
        }
        let types = self.types.checked(mesh)?;
        let nothing = !self.unknown && types.is_empty() && self.older_than.is_none();
        if nothing && mesh == Mesh::MeshCore {
            return Err(fl!("error-no-criterion"));
        }
        Ok(Filter {
            unknown: self.unknown || nothing,
            types,
            older_than: self.older_than,
            include_never: self.include_never,
        })
    }
}

impl TypeArgs {
    /// The types given, all of which must exist in `mesh`.
    pub fn checked(&self, mesh: Mesh) -> Result<Vec<NodeType>, String> {
        match self.types.iter().find(|t| !t.exists_in(mesh)) {
            Some(t) => Err(fl!(
                "error-not-in-mesh",
                what = format!("--type {t}"),
                mesh = mesh
            )),
            None => Ok(self.types.clone()),
        }
    }
}

#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct RemoveArgs {
    #[arg(value_name = "NODE", required = true, num_args = 1.., value_parser = parse_node)]
    pub nodes: Vec<NodeRef>,

    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct NodeArgs {
    #[arg(value_name = "NODE", required = true, num_args = 1.., value_parser = parse_node)]
    pub nodes: Vec<NodeRef>,
}

#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct AddArgs {
    #[arg(value_name = "LINK", required = true, num_args = 1.., value_parser = parse_link)]
    pub links: Vec<SharedNode>,
}

impl Cli {
    pub fn target(&self) -> Target {
        match (&self.serial, &self.tcp) {
            (_, Some((host, port))) => Target::Tcp(host.clone(), *port),
            (Some(dev), _) if dev.is_empty() => Target::Serial(None),
            (Some(dev), _) => Target::Serial(Some(dev.clone())),
            (None, None) => Target::Auto,
        }
    }

    /// Fill in from the environment what the command line leaves out.
    ///
    /// clap could read the variables itself, but it would take one of them
    /// and the opposite option for a conflict, when the option has to win.
    fn with_env(mut self, var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let var = |name| var(name).filter(|value| !value.trim().is_empty());
        if self.serial.is_none() && self.tcp.is_none() {
            self.serial = var(ENV_SERIAL);
            self.tcp = var(ENV_TCP)
                .map(|host| parse_host(&host).map_err(|e| format!("{ENV_TCP}: {e}")))
                .transpose()?;
            if self.serial.is_some() && self.tcp.is_some() {
                return Err(fl!("error-env-both", serial = ENV_SERIAL, tcp = ENV_TCP));
            }
        }
        if self.mesh.is_none() {
            self.mesh = var(ENV_MESH)
                .map(|mesh| {
                    Mesh::from_str(mesh.trim(), true)
                        .map_err(|_| format!("{ENV_MESH}: {}", fl!("error-mesh", value = mesh)))
                })
                .transpose()?;
        }
        Ok(self)
    }

    pub fn action(&self) -> Cmd {
        self.command.clone().unwrap_or_default()
    }
}

/// Parse the process arguments and environment, exiting with a usage error if
/// they are invalid.
pub fn parse() -> Cli {
    let matches = command().get_matches();
    Cli::from_arg_matches(&matches)
        .unwrap_or_else(|e| e.exit())
        .with_env(|name| std::env::var(name).ok())
        .unwrap_or_else(|e| command().error(ErrorKind::ValueValidation, e).exit())
}

/// The clap command with translated help texts.
pub fn command() -> Command {
    localize(
        Cli::command()
            .about(fl!("about"))
            .after_help(fl!("help-examples"))
            .subcommand_help_heading(fl!("heading-commands")),
    )
}

/// Translate the help of `cmd`, its arguments and its subcommands.
fn localize(cmd: Command) -> Command {
    let template = format!(
        "{{about-with-newline}}\n{} {{usage}}\n\n{{all-args}}{{after-help}}",
        fl!("help-usage")
    );
    let mut cmd = cmd.help_template(template);

    let args: Vec<String> = cmd
        .get_arguments()
        .map(|a| a.get_id().to_string())
        .collect();
    for id in args {
        if let Some((help, heading)) = arg_help(&id) {
            cmd = cmd.mut_arg(id, |a| a.help(help).help_heading(heading));
        }
    }

    let subcommands: Vec<String> = cmd
        .get_subcommands()
        .map(|s| s.get_name().to_string())
        .collect();
    for name in subcommands {
        let about = command_about(&name);
        cmd = cmd.mut_subcommand(name, |s| localize(s.about(about)));
    }
    cmd
}

/// Translated help text and section heading of an argument.
fn arg_help(id: &str) -> Option<(String, String)> {
    let connection = fl!("heading-connection");
    let with_env = |help, name| format!("{help} [env: {name}]");
    let selection = fl!("heading-selection");
    let output = fl!("heading-output");
    let action = fl!("heading-action");
    let arguments = fl!("heading-arguments");
    Some(match id {
        "serial" => (with_env(fl!("help-serial"), ENV_SERIAL), connection),
        "tcp" => (with_env(fl!("help-tcp"), ENV_TCP), connection),
        "mesh" => (with_env(fl!("help-mesh"), ENV_MESH), connection),
        "types" => (fl!("help-type"), selection),
        "verbose" => (fl!("help-verbose"), output),
        "help" => (fl!("help-help"), output),
        "version" => (fl!("help-version"), output),
        "sort_by" => (fl!("help-sort-by"), output),
        "reverse" => (fl!("help-reverse"), output),
        "unknown" => (fl!("help-unknown"), selection),
        "older_than" => (fl!("help-older-than"), selection),
        "include_never" => (fl!("help-include-never"), selection),
        "dry_run" => (fl!("help-dry-run"), action),
        "yes" => (fl!("help-yes"), action),
        "nodes" => (fl!("help-nodes"), arguments),
        "links" => (fl!("help-links"), arguments),
        _ => return None,
    })
}

/// Translated one-line description of a subcommand.
fn command_about(name: &str) -> String {
    match name {
        "list" => fl!("cmd-list"),
        "clean" => fl!("cmd-clean"),
        "remove" => fl!("cmd-remove"),
        "add" => fl!("cmd-add"),
        "favorite" => fl!("cmd-favorite"),
        "unfavorite" => fl!("cmd-unfavorite"),
        "ignore" => fl!("cmd-ignore"),
        "unignore" => fl!("cmd-unignore"),
        "set-time" => fl!("cmd-set-time"),
        _ => String::new(),
    }
}

/// Parse a duration such as `30m`, `24h`, `7d` or `2w`.
pub fn parse_duration(value: &str) -> Result<Duration, String> {
    let v = value.trim().to_lowercase();
    let invalid = || fl!("error-duration", value = value);
    let (amount, unit) = v
        .split_at_checked(v.len().saturating_sub(1))
        .ok_or_else(invalid)?;
    let secs: u64 = match unit {
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        "w" => 604_800,
        _ => return Err(invalid()),
    };
    if amount.is_empty() || !amount.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    let amount: u64 = amount.parse().map_err(|_| invalid())?;
    amount
        .checked_mul(secs)
        .map(Duration::from_secs)
        .ok_or_else(invalid)
}

/// Parse `host`, `host:port` or `scheme://host[:port]` into host and port.
/// IPv6 addresses need brackets when a port is given (`[fe80::1]:4403`).
pub fn parse_host(value: &str) -> Result<(String, Option<u16>), String> {
    let invalid = || fl!("error-host", value = value);
    let raw = value.trim();
    let raw = raw.split_once("://").map_or(raw, |(_, rest)| rest);
    let raw = raw.trim_end_matches('/');
    let (host, port) = match raw.rsplit_once(':') {
        // An IPv6 address without brackets has several colons and no port.
        Some((h, p)) if !h.contains(':') || h.ends_with(']') => {
            (h, Some(p.parse().map_err(|_| invalid())?))
        }
        _ => (raw, None),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(['/', ' ']) {
        return Err(invalid());
    }
    Ok((host.to_lowercase(), port))
}

fn parse_node(value: &str) -> Result<NodeRef, String> {
    value
        .parse()
        .map_err(|()| fl!("error-node-id", value = value))
}

fn parse_link(value: &str) -> Result<SharedNode, String> {
    value.parse().map_err(|e| match e {
        LinkError::Channel => fl!("error-link-channel"),
        LinkError::Invalid => fl!("error-link"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn parse_from(args: &[&str]) -> Result<Cli, clap::Error> {
        let argv = std::iter::once("mesh-node-manager").chain(args.iter().copied());
        let matches = command().try_get_matches_from(argv)?;
        Cli::from_arg_matches(&matches)
    }

    fn cmd(args: &[&str]) -> Cmd {
        parse_from(args).unwrap().action()
    }

    fn err_kind(args: &[&str]) -> ErrorKind {
        parse_from(args).unwrap_err().kind()
    }

    #[test]
    fn command_is_valid() {
        command().debug_assert();
    }

    fn assert_localized(cmd: &Command) {
        for arg in cmd.get_arguments() {
            let id = arg.get_id();
            assert!(
                arg.get_help().is_some(),
                "{}: {id} has no help",
                cmd.get_name()
            );
            assert!(
                arg.get_help_heading().is_some(),
                "{}: {id} has no heading",
                cmd.get_name()
            );
        }
        for sub in cmd.get_subcommands() {
            assert!(
                sub.get_about().is_some_and(|a| !a.to_string().is_empty()),
                "{} has no about",
                sub.get_name()
            );
            assert_localized(sub);
        }
    }

    #[test]
    fn everything_has_translated_help() {
        let mut cmd = command();
        cmd.build();
        assert_localized(&cmd);
    }

    #[rstest]
    #[case("30m", 30 * 60)]
    #[case("24h", 24 * 3_600)]
    #[case("7d", 7 * 86_400)]
    #[case("2w", 14 * 86_400)]
    #[case(" 7D ", 7 * 86_400)]
    #[case("0d", 0)]
    fn duration_valid(#[case] value: &str, #[case] secs: u64) {
        assert_eq!(parse_duration(value), Ok(Duration::from_secs(secs)));
    }

    #[rstest]
    #[case("")]
    #[case("d")]
    #[case("7")]
    #[case("7x")]
    #[case("-7d")]
    #[case("+7d")]
    #[case("7.5d")]
    #[case("7 d")]
    #[case("1ñ")]
    #[case("99999999999999999999w")]
    fn duration_invalid(#[case] value: &str) {
        assert!(parse_duration(value).is_err());
    }

    #[rstest]
    #[case("Node.local", "node.local", None)]
    #[case("192.168.1.10", "192.168.1.10", None)]
    #[case("192.168.1.10:5000", "192.168.1.10", Some(5000))]
    #[case("http://10.0.0.1", "10.0.0.1", None)]
    #[case("HTTP://10.0.0.1:1234/", "10.0.0.1", Some(1234))]
    #[case("[fe80::1]:4000", "fe80::1", Some(4000))]
    #[case("fe80::1", "fe80::1", None)]
    fn host_valid(#[case] value: &str, #[case] host: &str, #[case] port: Option<u16>) {
        assert_eq!(parse_host(value), Ok((host.to_string(), port)));
    }

    #[rstest]
    #[case("")]
    #[case("   ")]
    #[case("http://")]
    #[case(":4403")]
    #[case("host:abc")]
    #[case("host:99999")]
    #[case("http://host/path")]
    fn host_invalid(#[case] value: &str) {
        assert!(parse_host(value).is_err());
    }

    #[test]
    fn no_command_lists() {
        let cli = parse_from(&[]).unwrap();
        assert!(matches!(cli.target(), Target::Auto));
        assert_eq!(cli.action(), Cmd::List(ListArgs::default()));
        assert_eq!((cli.verbose, cli.mesh), (0, None));
    }

    #[rstest]
    #[case(&["-s"])]
    #[case(&["--serial"])]
    #[case(&["--port"])]
    #[case(&["list", "-s"])]
    fn serial_autodetect(#[case] args: &[&str]) {
        assert!(matches!(
            parse_from(args).unwrap().target(),
            Target::Serial(None)
        ));
    }

    #[rstest]
    #[case(&["-s", "/dev/ttyUSB0"])]
    #[case(&["--serial=/dev/ttyUSB0"])]
    #[case(&["--port", "/dev/ttyUSB0", "clean"])]
    #[case(&["clean", "-s", "/dev/ttyUSB0"])]
    fn serial_device(#[case] args: &[&str]) {
        let Target::Serial(Some(dev)) = parse_from(args).unwrap().target() else {
            panic!("expected serial target");
        };
        assert_eq!(dev, "/dev/ttyUSB0");
    }

    #[rstest]
    #[case(&["-t"], "localhost", None)]
    #[case(&["--tcp"], "localhost", None)]
    #[case(&["--host"], "localhost", None)]
    #[case(&["-t", "192.168.1.10"], "192.168.1.10", None)]
    #[case(&["--tcp", "192.168.1.10:5000", "list"], "192.168.1.10", Some(5000))]
    #[case(&["set-time", "--host", "http://node.local:1234"], "node.local", Some(1234))]
    fn tcp(#[case] args: &[&str], #[case] host: &str, #[case] port: Option<u16>) {
        let Target::Tcp(h, p) = parse_from(args).unwrap().target() else {
            panic!("expected TCP target");
        };
        assert_eq!((h.as_str(), p), (host, port));
    }

    #[test]
    fn serial_flag_does_not_swallow_next_flag() {
        let cli = parse_from(&["-s", "-v"]).unwrap();
        assert!(matches!(cli.target(), Target::Serial(None)));
        assert_eq!(cli.verbose, 1);
    }

    #[test]
    fn list_sorting() {
        let Cmd::List(list) = cmd(&["list", "--sort-by", "name", "--reverse"]) else {
            panic!("expected list");
        };
        assert_eq!(list.view.sort_by, SortKey::Name);
        assert!(list.view.reverse);
    }

    fn clean(args: &[&str]) -> CleanArgs {
        let argv: Vec<&str> = std::iter::once("clean")
            .chain(args.iter().copied())
            .collect();
        match cmd(&argv) {
            Cmd::Clean(c) => c,
            other => panic!("expected clean, got {other:?}"),
        }
    }

    #[test]
    fn add_takes_links() {
        let link = format!(
            "meshcore://contact/add?name=Ana&public_key={}",
            "ab".repeat(32)
        );
        let Cmd::Add(args) = cmd(&["add", &link, &link]) else {
            panic!("not add");
        };
        assert_eq!(args.links.len(), 2);
        for args in [&["add"][..], &["add", "!aabbccdd"]] {
            assert!(parse_from(args).is_err());
        }
    }

    /// The command line `args` with the variables `env` set.
    fn with_env(args: &[&str], env: &[(&str, &str)]) -> Result<Cli, String> {
        parse_from(args).unwrap().with_env(|name| {
            let found = env.iter().find(|(n, _)| *n == name);
            found.map(|(_, value)| value.to_string())
        })
    }

    #[rstest]
    #[case::serial(&[], &[(ENV_SERIAL, "/dev/ttyACM0")], Target::Serial(Some("/dev/ttyACM0".into())))]
    #[case::tcp(&[], &[(ENV_TCP, "node.local:5050")], Target::Tcp("node.local".into(), Some(5050)))]
    #[case::empty_is_unset(&[], &[(ENV_SERIAL, ""), (ENV_TCP, " ")], Target::Auto)]
    #[case::option_wins(&["-t", "a"], &[(ENV_TCP, "b")], Target::Tcp("a".into(), None))]
    #[case::opposite_option_wins(&["-s"], &[(ENV_TCP, "b")], Target::Serial(None))]
    #[case::ignored_when_overridden(&["-t", "a"], &[(ENV_SERIAL, "x"), (ENV_TCP, "b:c")],
        Target::Tcp("a".into(), None))]
    fn target_from_env(
        #[case] args: &[&str],
        #[case] env: &[(&str, &str)],
        #[case] expected: Target,
    ) {
        assert_eq!(with_env(args, env).unwrap().target(), expected);
    }

    #[test]
    fn mesh_from_env() {
        let env = [(ENV_MESH, "MeshCore")];
        assert_eq!(with_env(&[], &env).unwrap().mesh, Some(Mesh::MeshCore));
        let cli = with_env(&["-m", "meshtastic"], &env).unwrap();
        assert_eq!(cli.mesh, Some(Mesh::Meshtastic));
    }

    #[rstest]
    #[case(&[(ENV_SERIAL, "/dev/ttyACM0"), (ENV_TCP, "a")], ENV_SERIAL)]
    #[case(&[(ENV_TCP, "a:b")], ENV_TCP)]
    #[case(&[(ENV_MESH, "lorawan")], ENV_MESH)]
    fn invalid_env(#[case] env: &[(&str, &str)], #[case] named: &str) {
        assert!(with_env(&[], env).unwrap_err().contains(named));
    }

    #[test]
    fn mesh_is_global() {
        let cli = parse_from(&["list", "-m", "meshcore"]).unwrap();
        assert_eq!(cli.mesh, Some(Mesh::MeshCore));
    }

    #[rstest]
    #[case(&["-T", "repeater,room"])]
    #[case(&["--type", "repeater", "--type", "room"])]
    fn several_types(#[case] args: &[&str]) {
        let types = clean(args).types;
        let expected = vec![NodeType::Repeater, NodeType::Room];
        assert_eq!(types.checked(Mesh::MeshCore), Ok(expected));
        assert!(types.checked(Mesh::Meshtastic).is_err());
    }

    #[test]
    fn clean_without_criteria() {
        let c = clean(&[]);
        let unknown = Filter {
            unknown: true,
            ..Filter::default()
        };
        assert_eq!(c.filter(Mesh::Meshtastic), Ok(unknown));
        assert!(c.filter(Mesh::MeshCore).is_err());
        assert_eq!(c.view, ViewArgs::default());
        assert_eq!(c.confirm, ConfirmArgs::default());
    }

    #[rstest]
    #[case(Mesh::Meshtastic)]
    #[case(Mesh::MeshCore)]
    fn a_criterion_replaces_the_default(#[case] mesh: Mesh) {
        let older_than = Some(Duration::from_secs(30 * 86_400));
        assert_eq!(
            clean(&["--older-than", "30d"]).filter(mesh),
            Ok(Filter {
                older_than,
                ..Filter::default()
            })
        );
        assert_eq!(
            clean(&["--type", "sensor"]).filter(mesh),
            Ok(Filter {
                types: vec![NodeType::Sensor],
                ..Filter::default()
            })
        );
    }

    #[test]
    fn criteria_combine() {
        let c = clean(&[
            "-u",
            "-o",
            "2w",
            "-T",
            "router",
            "--include-never",
            "-n",
            "--sort-by",
            "id",
        ]);
        assert_eq!(
            c.filter(Mesh::Meshtastic),
            Ok(Filter {
                unknown: true,
                types: vec![NodeType::Router],
                older_than: Some(Duration::from_secs(14 * 86_400)),
                include_never: true
            })
        );
        assert!(c.filter(Mesh::MeshCore).is_err());
        assert!(c.confirm.dry_run);
        assert_eq!(c.view.sort_by, SortKey::Id);
    }

    #[test]
    fn remove_takes_nodes_and_confirmation() {
        let Cmd::Remove(r) = cmd(&["remove", "!0000000a", "11", "0xc", "-y"]) else {
            panic!("expected remove");
        };
        assert_eq!(
            r.nodes,
            ["!0000000a", "11", "0xc"].map(|n| n.parse().unwrap())
        );
        assert!(r.confirm.yes && !r.confirm.dry_run);
    }

    #[rstest]
    #[case("favorite")]
    #[case("unfavorite")]
    #[case("ignore")]
    #[case("unignore")]
    fn flag_commands_take_nodes(#[case] name: &str) {
        let nodes = match cmd(&[name, "!0000000a", "11"]) {
            Cmd::Favorite(n) | Cmd::Unfavorite(n) | Cmd::Ignore(n) | Cmd::Unignore(n) => n.nodes,
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(nodes, ["!0000000a", "11"].map(|n| n.parse().unwrap()));
    }

    #[test]
    fn set_time() {
        assert_eq!(cmd(&["set-time"]), Cmd::SetTime);
    }

    #[rstest]
    #[case(&["remove"])]
    #[case(&["favorite"])]
    #[case(&["unignore"])]
    fn node_commands_require_nodes(#[case] args: &[&str]) {
        assert_eq!(err_kind(args), ErrorKind::MissingRequiredArgument);
    }

    #[rstest]
    #[case(&["-s", "-t"])]
    #[case(&["clean", "-n", "-y"])]
    #[case(&["remove", "10", "-n", "-y"])]
    fn conflicts(#[case] args: &[&str]) {
        assert_eq!(err_kind(args), ErrorKind::ArgumentConflict);
    }

    #[test]
    fn include_never_requires_older_than() {
        assert_eq!(
            err_kind(&["clean", "--include-never"]),
            ErrorKind::MissingRequiredArgument
        );
    }

    #[rstest]
    #[case(&["clean", "--older-than", "7x"])]
    #[case(&["-t", "host:abc"])]
    #[case(&["remove", "!zz"])]
    #[case(&["list", "--sort-by", "colour"])]
    #[case(&["list", "--type", "toaster"])]
    #[case(&["--mesh", "lorawan"])]
    fn invalid_values(#[case] args: &[&str]) {
        assert!(matches!(
            err_kind(args),
            ErrorKind::ValueValidation | ErrorKind::InvalidValue
        ));
    }

    #[rstest]
    #[case(&["clean", "-n", "--dry-run"])]
    #[case(&["list", "-o", "7d"])]
    #[case(&["favorite", "10", "-y"])]
    #[case(&["help"])]
    fn rejected(#[case] args: &[&str]) {
        assert!(parse_from(args).is_err());
    }

    #[test]
    fn verbose_count() {
        assert_eq!(parse_from(&["-vv"]).unwrap().verbose, 2);
        assert_eq!(parse_from(&["clean", "-v", "-v", "-v"]).unwrap().verbose, 3);
    }
}
