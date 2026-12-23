//! Mesh Node Manager — inspect and clean the nodes a Meshtastic or MeshCore
//! device keeps.

mod cli;
mod device;
mod display;
mod i18n;
mod link;
mod meshcore;
mod meshtastic;
mod nodes;
mod share;
mod term;

use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};

use cli::{Cli, Cmd, ConfirmArgs, ListArgs, ViewArgs};
use device::{Added, Device, Endpoint, Outcome, Target};
use nodes::{Filter, Mesh, NodeFlag, NodeRef, NodeType, Selection, Skip, human_delta};
use share::SharedNode;
use term::{paint, paint_err};

fn main() -> ExitCode {
    let cli = cli::parse();

    term::set_verbosity(cli.verbose);

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return fail(&e.into()),
    };
    match runtime.block_on(run(&cli)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => fail(&e),
    }
}

fn fail(error: &anyhow::Error) -> ExitCode {
    eprintln!("{} {error:#}", paint_err(fl!("error"), term::BOLD_RED));
    ExitCode::FAILURE
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The current time as devices keep it.
fn device_now() -> u32 {
    u32::try_from(now()).unwrap_or(u32::MAX)
}

/// Connect and run the requested command.  Returns whether every requested
/// action succeeded.
async fn run(cli: &Cli) -> Result<bool> {
    display::banner();

    let endpoint = resolve_endpoint(&cli.target())?;
    let mut device = Device::connect(&endpoint, cli.mesh, device_now())
        .await
        .map_err(|e| e.context(fl!("error-connect")))?;

    let result = execute(cli.action(), &mut device).await;
    // Always release the serial port or socket, but report the first error.
    let closed = device.close().await;
    let ok = result?;
    closed?;
    Ok(ok)
}

/// Turn the requested target into a concrete endpoint, auto-detecting the
/// serial port when needed.
fn resolve_endpoint(target: &Target) -> Result<Endpoint> {
    let endpoint = match target {
        Target::Tcp(host, port) => Endpoint::Tcp(host.clone(), *port),
        Target::Serial(Some(dev)) => Endpoint::Serial(dev.clone()),
        Target::Serial(None) | Target::Auto => {
            let ports = link::serial_ports()?;
            match ports.first() {
                Some(port) => {
                    if ports.len() > 1 {
                        println!(
                            "{}",
                            paint(
                                fl!("serial-multiple", ports = ports.join(", "), port = port),
                                term::YELLOW
                            )
                        );
                    }
                    Endpoint::Serial(port.clone())
                }
                None if matches!(target, Target::Auto) => {
                    println!("{}", paint(fl!("serial-none-fallback"), term::YELLOW));
                    Endpoint::Tcp("localhost".into(), None)
                }
                None => return Err(anyhow!(fl!("error-no-serial"))),
            }
        }
    };
    let address = match &endpoint {
        Endpoint::Serial(dev) => fl!("connecting-serial", device = dev),
        Endpoint::Tcp(host, Some(port)) => {
            fl!("connecting-tcp", address = format!("{host}:{port}"))
        }
        Endpoint::Tcp(host, None) => fl!("connecting-tcp", address = host),
    };
    println!("{}", paint(address, term::CYAN));
    Ok(endpoint)
}

async fn execute(command: Cmd, device: &mut Device) -> Result<bool> {
    use NodeFlag::{Favorite, Ignored};
    match command {
        Cmd::List(args) => {
            list(device, &args)?;
            Ok(true)
        }
        Cmd::Clean(args) => {
            let filter = args.filter(device.mesh()).map_err(|e| anyhow!(e))?;
            remove_nodes(
                device,
                &Selection::Filter(filter),
                &args.view,
                &args.confirm,
            )
            .await
        }
        Cmd::Remove(args) => {
            let selection = Selection::Explicit(args.nodes);
            remove_nodes(device, &selection, &ViewArgs::default(), &args.confirm).await
        }
        Cmd::Add(args) => add_nodes(device, &args.links).await,
        Cmd::Favorite(args) => change_flag(device, Favorite, true, &args.nodes).await,
        Cmd::Unfavorite(args) => change_flag(device, Favorite, false, &args.nodes).await,
        Cmd::Ignore(args) => change_flag(device, Ignored, true, &args.nodes).await,
        Cmd::Unignore(args) => change_flag(device, Ignored, false, &args.nodes).await,
        Cmd::SetTime => Ok(set_time(device).await),
    }
}

/// How far off a clock may be before it is worth a word, in seconds.
const CLOCK_TOLERANCE: u64 = 300;

fn print_summary(device: &Device, count: usize) {
    let mesh = device.mesh();
    // A proxy such as coresplitter may keep more nodes than its device can.
    let capacity = device.capacity().filter(|&c| count <= c.into());
    let summary = match capacity {
        Some(capacity) => fln!("summary-capacity", count, mesh = mesh, capacity = capacity),
        None => fln!("summary", count, mesh = mesh),
    };
    println!("{}", paint(summary, term::CYAN));
    if let Some(offset) = device.clock_offset()
        && offset.unsigned_abs() > CLOCK_TOLERANCE
    {
        let delta = human_delta(offset.unsigned_abs());
        let note = if offset < 0 {
            fl!("note-clock-behind", delta = delta)
        } else {
            fl!("note-clock-ahead", delta = delta)
        };
        println!("{}", paint(note, term::YELLOW));
    }
    println!();
}

fn no_nodes() {
    display::panel(&paint(fl!("no-nodes"), term::YELLOW), term::YELLOW);
}

/// Show the nodes the device keeps.
fn list(device: &Device, args: &ListArgs) -> Result<()> {
    let filter = Filter {
        types: args.types.checked(device.mesh()).map_err(|e| anyhow!(e))?,
        ..Filter::default()
    };
    let now = now();
    let mut nodes = device.nodes();
    print_summary(device, nodes.len());
    if nodes.is_empty() {
        no_nodes();
        return Ok(());
    }
    nodes.retain(|n| filter.matches(n, now));
    if nodes.is_empty() {
        display::panel(&fl!("no-nodes-of-type"), term::YELLOW);
        return Ok(());
    }
    if !filter.types.is_empty() {
        println!("{}", paint(fln!("of-type", nodes.len()), term::BOLD));
    }
    nodes::sort_nodes(&mut nodes, args.view.sort_by, args.view.reverse);
    display::nodes_table(device.mesh(), device.own().as_ref(), &nodes, now);
    Ok(())
}

/// Show the nodes matching `selection` and remove them after confirmation.
async fn remove_nodes(
    device: &mut Device,
    selection: &Selection,
    view: &ViewArgs,
    confirmation: &ConfirmArgs,
) -> Result<bool> {
    let now = now();
    let own = device.own();
    let nodes = device.nodes();
    print_summary(device, nodes.len());
    if nodes.is_empty() && matches!(selection, Selection::Filter(_)) {
        no_nodes();
        return Ok(true);
    }

    let mut plan = nodes::plan(own.as_ref(), nodes, selection, now);
    nodes::sort_nodes(&mut plan.nodes, view.sort_by, view.reverse);
    let to_delete = plan.delete_count();
    println!(
        "{}",
        paint(selection_title(selection, to_delete), term::BOLD)
    );
    if plan.nodes.is_empty() {
        println!();
    } else {
        let own = own
            .as_ref()
            .filter(|_| matches!(selection, Selection::Filter(_)));
        display::nodes_table(device.mesh(), own, &plan.nodes, now);
    }

    print_notes(&plan, selection);

    if to_delete == 0 {
        if matches!(selection, Selection::Explicit(_)) {
            display::panel(&fl!("nothing-to-delete"), term::YELLOW);
        } else {
            display::panel(
                &format!(
                    "{} {}",
                    paint(fl!("all-clean"), term::BOLD_GREEN),
                    fl!("nothing-to-delete")
                ),
                term::GREEN,
            );
        }
        return Ok(true);
    }

    if confirmation.dry_run {
        display::panel(
            &format!(
                "{} {}",
                paint(fl!("dry-run"), term::BOLD_YELLOW),
                fln!("dry-run-summary", to_delete)
            ),
            term::YELLOW,
        );
        return Ok(true);
    }

    if !confirmation.yes && !confirm(fln!("confirm", to_delete)).await? {
        println!("{}", paint(fl!("cancelled"), term::YELLOW));
        return Ok(true);
    }

    let mut ok = true;
    let mut removed = 0;
    for node in plan.to_delete() {
        let name = node.name.as_deref().unwrap_or("—");
        match device.remove(&node.id).await {
            Ok(Outcome::Confirmed) => {
                removed += 1;
                println!(
                    "  {} {}",
                    paint("✓", term::GREEN),
                    fl!("removed", id = node.id, name = name)
                );
            }
            Ok(Outcome::Unconfirmed) => {
                removed += 1;
                println!(
                    "  {} {}",
                    paint("?", term::YELLOW),
                    fl!("removed-unconfirmed", id = node.id, name = name)
                );
            }
            Err(e) => {
                ok = false;
                println!(
                    "  {} {}",
                    paint("✗", term::RED),
                    fl!("remove-failed", id = node.id, error = format!("{e:#}"))
                );
            }
        }
    }
    println!();
    display::panel(
        &fln!("result", to_delete, removed = removed),
        if removed == to_delete {
            term::GREEN
        } else {
            term::YELLOW
        },
    );
    Ok(ok)
}

/// Add the nodes that links share.  Returns whether every one was added, or
/// was there already.
async fn add_nodes(device: &mut Device, links: &[SharedNode]) -> Result<bool> {
    let mesh = device.mesh();
    // Nothing is added if any is of the other network.
    if let Some(node) = links.iter().find(|n| n.mesh() != mesh) {
        return Err(anyhow!(fl!(
            "error-link-mesh",
            id = node.id(),
            mesh = node.mesh(),
            device = mesh
        )));
    }

    let own = device.own();
    let mut ok = true;
    let mut favorites = false;
    let mut seen = Vec::new();
    for node in links {
        let id = node.id();
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        if own.as_ref().is_some_and(|own| own.id == id) {
            println!("{}", paint(fl!("skip-own", id = id), term::YELLOW));
            continue;
        }
        let name = nodes::clean_name(node.name()).unwrap_or_else(|| "—".into());
        let (outcome, message) = match device.add(node).await {
            Ok(Added::New(outcome)) => (outcome, fl!("added", id = id, name = name)),
            Ok(Added::Updated(outcome)) => (outcome, fl!("add-updated", id = id, name = name)),
            Ok(Added::Already) => {
                let message = fl!("add-already", id = id, name = name);
                println!("{}", paint(message, term::YELLOW));
                continue;
            }
            Err(e) => {
                ok = false;
                println!(
                    "  {} {}",
                    paint("✗", term::RED),
                    fl!("add-failed", id = id, name = name, error = format!("{e:#}"))
                );
                continue;
            }
        };
        match outcome {
            Outcome::Confirmed => println!("  {} {message}", paint("✓", term::GREEN)),
            Outcome::Unconfirmed => println!(
                "  {} {}",
                paint("?", term::YELLOW),
                fl!("add-unconfirmed", id = id, name = name)
            ),
        }
        if let SharedNode::Meshtastic(contact) = node {
            if contact.should_ignore {
                println!(
                    "{}",
                    paint(fl!("note-added-ignored", id = id), term::YELLOW)
                );
            } else {
                favorites = true;
            }
        }
    }
    // The firmware does it for them not to be the first to go when it runs
    // out of room, but in this role, where favorites mean something else.
    let client_base = own.is_some_and(|own| own.kind == NodeType::ClientBase);
    if favorites && !client_base {
        println!();
        println!("{}", paint(fl!("note-added-favorite"), term::YELLOW));
    }
    Ok(ok)
}

/// Set (`on`) or clear a flag on each of the nodes named.  Returns whether
/// every change succeeded.
async fn change_flag(
    device: &mut Device,
    flag: NodeFlag,
    on: bool,
    references: &[NodeRef],
) -> Result<bool> {
    let mesh = device.mesh();
    if flag == NodeFlag::Ignored && mesh == Mesh::MeshCore {
        let what = if on { "ignore" } else { "unignore" };
        return Err(anyhow!(fl!("error-not-in-mesh", what = what, mesh = mesh)));
    }

    let own = device.own();
    let nodes = device.nodes();
    let mut ok = true;
    let mut seen = Vec::new();
    for reference in references {
        let node = match nodes::find(reference, own.as_ref(), &nodes) {
            Ok(node) => node,
            Err(skip) => {
                println!("{}", paint(skip_text(&skip), term::YELLOW));
                continue;
            }
        };
        let id = node.id;
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);

        let current = match flag {
            NodeFlag::Favorite => node.favorite,
            NodeFlag::Ignored => node.ignored,
        };
        if current == on {
            let msg = match (flag, on) {
                (NodeFlag::Favorite, true) => fl!("favorite-already", id = id),
                (NodeFlag::Favorite, false) => fl!("favorite-not", id = id),
                (NodeFlag::Ignored, true) => fl!("ignore-already", id = id),
                (NodeFlag::Ignored, false) => fl!("ignore-not", id = id),
            };
            println!("{}", paint(msg, term::YELLOW));
            continue;
        }

        let name = node.name.as_deref().unwrap_or("—");
        match device.set_flag(&id, flag, on).await {
            Ok(Outcome::Confirmed) => {
                let msg = match (flag, on) {
                    (NodeFlag::Favorite, true) => fl!("favorite-added", id = id, name = name),
                    (NodeFlag::Favorite, false) => fl!("favorite-removed", id = id, name = name),
                    (NodeFlag::Ignored, true) => fl!("ignore-added", id = id, name = name),
                    (NodeFlag::Ignored, false) => fl!("ignore-removed", id = id, name = name),
                };
                println!("  {} {msg}", paint("✓", term::GREEN));
            }
            Ok(Outcome::Unconfirmed) => println!(
                "  {} {}",
                paint("?", term::YELLOW),
                fl!("flag-unconfirmed", id = id, name = name)
            ),
            Err(e) => {
                ok = false;
                println!(
                    "  {} {}",
                    paint("✗", term::RED),
                    fl!("flag-failed", id = id, error = format!("{e:#}"))
                );
            }
        }
    }
    Ok(ok)
}

/// Set the device clock to the system time.
async fn set_time(device: &mut Device) -> bool {
    match device.set_time(device_now()).await {
        Ok(Outcome::Confirmed) => println!("{}", paint(fl!("time-set"), term::GREEN)),
        Ok(Outcome::Unconfirmed) => {
            println!("{}", paint(fl!("time-set-unconfirmed"), term::YELLOW));
        }
        Err(e) => {
            eprintln!("{} {e:#}", paint_err(fl!("error-set-time"), term::RED));
            return false;
        }
    }
    true
}

fn selection_title(selection: &Selection, count: usize) -> String {
    let criteria = match selection {
        Selection::Explicit(_) => fl!("criteria-explicit"),
        Selection::Filter(filter) => {
            let mut criteria = Vec::new();
            if filter.unknown {
                criteria.push(fl!("criteria-unknown"));
            }
            if !filter.types.is_empty() {
                let types: Vec<String> = filter.types.iter().map(ToString::to_string).collect();
                criteria.push(fl!("criteria-type", types = types.join(", ")));
            }
            if let Some(age) = filter.older_than {
                let age = human_delta(age.as_secs());
                criteria.push(if filter.include_never {
                    fl!("criteria-older-or-never", age = age)
                } else {
                    fl!("criteria-older", age = age)
                });
            }
            criteria.join(" + ")
        }
    };
    format!("{} — {criteria}", fln!("to-delete", count))
}

/// Why a node named by the user is left alone.
fn skip_text(skip: &Skip) -> String {
    match skip {
        Skip::NotFound(reference) => fl!("skip-not-found", id = reference),
        Skip::Ambiguous(reference, ids) => {
            let ids: Vec<String> = ids.iter().map(|id| format!("  {}", id.full())).collect();
            fl!("skip-ambiguous", id = reference, ids = ids.join("\n"))
        }
        Skip::Own(id) => fl!("skip-own", id = id),
        Skip::Favorite(id) => fl!("skip-favorite", id = id),
        Skip::Ignored(id) => fl!("skip-ignored", id = id),
    }
}

/// Explain nodes that were left out of the removal.
fn print_notes(plan: &nodes::Plan, selection: &Selection) {
    let mut notes: Vec<String> = plan.skipped.iter().map(skip_text).collect();
    if matches!(selection, Selection::Filter(_)) {
        let protected = plan.protected_count();
        if protected > 0 {
            notes.push(fln!("note-protected", protected));
        }
    }
    let never = plan.never_heard_kept(selection);
    if never > 0 {
        notes.push(fln!("note-never-heard", never));
    }
    for note in &notes {
        println!("{}", paint(note, term::YELLOW));
    }
    if !notes.is_empty() {
        println!();
    }
}

/// Ask a yes/no question on the terminal; anything but an explicit yes
/// (including end of input) is a no.
async fn confirm(question: String) -> Result<bool> {
    // On a thread of its own: the connection is still being read meanwhile.
    tokio::task::spawn_blocking(move || {
        print!("{} {} ", paint(question, term::BOLD), fl!("confirm-hint"));
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        let answer = answer.trim().to_lowercase();
        Ok(!answer.is_empty()
            && fl!("confirm-yes-answers")
                .split(',')
                .any(|yes| yes.trim() == answer))
    })
    .await?
}
