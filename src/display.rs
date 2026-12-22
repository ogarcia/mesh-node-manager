//! Terminal output: banner, panels and the node table.

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::nodes::{Mesh, Node, human_delta};
use crate::term::{self, paint, truncate, width};
use crate::{fl, fln};

/// Print `text` inside a rounded box drawn in `style`.
pub fn panel(text: &str, style: &str) {
    let inner = text.lines().map(width).max().unwrap_or(0);
    let edge = "─".repeat(inner + 2);
    let bar = paint("│", style);
    println!("{}", paint(format!("╭{edge}╮"), style));
    for line in text.lines() {
        let pad = " ".repeat(inner - width(line));
        println!("{bar} {line}{pad} {bar}");
    }
    println!("{}", paint(format!("╰{edge}╯"), style));
}

pub fn banner() {
    panel(
        &format!(
            "{}\n{}",
            paint("Mesh Node Manager", term::BOLD_CYAN),
            paint(fl!("app-tagline"), term::DIM)
        ),
        term::CYAN,
    );
    println!();
}

/// Format a Unix timestamp in the local time zone.
fn format_time(epoch_secs: u32) -> String {
    Timestamp::from_second(epoch_secs.into())
        .map(|ts| {
            ts.to_zoned_datetime(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| "?".into())
}

/// A piece of the table: its text and its style.
type Cell = (String, &'static str);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Right,
}

struct Column {
    title: String,
    align: Align,
    /// Whether it may be cut to fit the terminal.
    flexible: bool,
}

/// Below this, cutting a column further leaves nothing to read.
const MIN_FLEXIBLE: usize = 8;

fn fit(widths: &mut [usize], columns: &[Column], terminal: usize) {
    // Each column has a space on each side and a border before it.
    let total = |widths: &[usize]| widths.iter().sum::<usize>() + 3 * widths.len() + 1;
    while total(widths) > terminal {
        let widest = (0..widths.len())
            .filter(|&i| columns[i].flexible && widths[i] > MIN_FLEXIBLE)
            .max_by_key(|&i| widths[i]);
        let Some(i) = widest else { return };
        widths[i] -= 1;
    }
}

/// Lay out a table with rounded borders, a line below the header and none
/// between rows.
fn table(columns: &[Column], rows: &[Vec<Cell>], terminal: Option<usize>) -> String {
    let mut widths: Vec<usize> = columns.iter().map(|c| width(&c.title)).collect();
    for row in rows {
        for (w, (text, _)) in widths.iter_mut().zip(row) {
            *w = (*w).max(width(text));
        }
    }
    if let Some(terminal) = terminal {
        fit(&mut widths, columns, terminal);
    }

    let border = |left: &str, middle: &str, right: &str| {
        let segments: Vec<String> = widths.iter().map(|w| "─".repeat(w + 2)).collect();
        format!("{left}{}{right}\n", segments.join(middle))
    };
    let line = |cells: &mut dyn Iterator<Item = (&str, &'static str)>| {
        let mut out = String::from("│");
        for ((text, style), (column, &w)) in cells.zip(columns.iter().zip(&widths)) {
            let text = truncate(text, w);
            let pad = " ".repeat(w.saturating_sub(width(&text)));
            let text = paint(text, style);
            out.push_str(&match column.align {
                Align::Left => format!(" {text}{pad} │"),
                Align::Right => format!(" {pad}{text} │"),
            });
        }
        out.push('\n');
        out
    };

    let mut out = border("╭", "┬", "╮");
    out.push_str(&line(
        &mut columns
            .iter()
            .map(|c| (c.title.as_str(), term::BOLD_MAGENTA)),
    ));
    out.push_str(&border("├", "┼", "┤"));
    for row in rows {
        out.push_str(&line(&mut row.iter().map(|(t, s)| (t.as_str(), *s))));
    }
    out.push_str(&border("╰", "┴", "╯"));
    out
}

/// A text of a node, or a dash if it has none.
///
/// Drops the emoji variation selector (U+FE0F): terminals do not agree on
/// how wide symbols such as ☢️ or ⛰️ are, which breaks the table borders.
/// Without the selector they are one-column text symbols everywhere.
fn text(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "—".to_string(), |t| t.replace('\u{FE0F}', ""))
}

fn route(node: &Node) -> String {
    match node.hops {
        None => "—".into(),
        Some(0) => fl!("route-direct"),
        Some(hops) => fln!("route-hops", hops.into()),
    }
}

fn row(mesh: Mesh, index: usize, node: &Node, is_own: bool, now: u64) -> Vec<Cell> {
    let marker = if is_own {
        ("★", term::CYAN)
    } else if node.delete {
        ("✗", term::BOLD_RED)
    } else if node.favorite {
        ("♥", term::MAGENTA)
    } else if node.ignored {
        ("⊘", term::GREY)
    } else {
        ("·", term::GREY)
    };
    let id = if node.unknown {
        format!("{} ✦", node.id)
    } else {
        node.id.to_string()
    };
    let dash = || "—".to_string();
    let (last, ago) = match node.last_heard {
        Some(t) => (format_time(t), human_delta(now.saturating_sub(t.into()))),
        None if is_own => (dash(), dash()),
        None => (dash(), fl!("never-heard")),
    };
    let own_colour = if node.delete { term::RED } else { term::PLAIN };

    let mut cells = vec![
        (index.to_string(), term::GREY),
        (marker.0.to_string(), marker.1),
        (id, term::CYAN),
        (text(&node.name), own_colour),
    ];
    match mesh {
        Mesh::Meshtastic => cells.extend([
            (text(&node.short_name), term::YELLOW),
            (node.kind.to_string(), term::PLAIN),
            (text(&node.hw_model), term::BLUE),
        ]),
        Mesh::MeshCore => cells.extend([
            (node.kind.to_string(), term::YELLOW),
            (if is_own { dash() } else { route(node) }, term::BLUE),
        ]),
    }
    cells.extend([(last, term::GREEN), (ago, own_colour)]);
    cells
}

fn columns(mesh: Mesh) -> Vec<Column> {
    let column = |title| Column {
        title,
        align: Align::Left,
        flexible: false,
    };
    let flexible = |title| Column {
        flexible: true,
        ..column(title)
    };
    let mut columns = vec![
        Column {
            align: Align::Right,
            ..column("#".to_string())
        },
        column(String::new()),
    ];
    match mesh {
        Mesh::Meshtastic => columns.extend([
            column(fl!("col-id")),
            flexible(fl!("col-long-name")),
            column(fl!("col-short-name")),
            column(fl!("col-type")),
            flexible(fl!("col-hardware")),
        ]),
        Mesh::MeshCore => columns.extend([
            column(fl!("col-key")),
            flexible(fl!("col-name")),
            column(fl!("col-type")),
            column(fl!("col-route")),
        ]),
    }
    columns.extend([column(fl!("col-last-heard")), column(fl!("col-ago"))]);
    columns
}

/// Print the node table: own node first as row 0, then favorites, then the
/// rest of `nodes` in the given order, with the ones to delete last.
pub fn nodes_table(mesh: Mesh, own: Option<&Node>, nodes: &[Node], now: u64) {
    let group = |n: &Node| match (n.delete, n.favorite) {
        (true, _) => 2,
        (false, true) => 0,
        (false, false) => 1,
    };
    let mut ordered: Vec<&Node> = nodes.iter().collect();
    ordered.sort_by_key(|n| group(n));

    let rows: Vec<_> = own
        .map(|n| row(mesh, 0, n, true, now))
        .into_iter()
        .chain(
            ordered
                .iter()
                .enumerate()
                .map(|(i, n)| row(mesh, i + 1, n, false, now)),
        )
        .collect();
    print!("{}", table(&columns(mesh), &rows, term::columns()));

    // Explain only the markers that appear in this table.
    let any = |test: fn(&Node) -> bool| nodes.iter().any(test);
    let legend: Vec<String> = [
        (own.is_some(), "★", fl!("legend-own")),
        (any(|n| n.delete), "✗", fl!("legend-delete")),
        (any(|n| n.favorite), "♥", fl!("legend-favorite")),
        (any(|n| n.ignored), "⊘", fl!("legend-ignored")),
        (
            any(|n| n.unknown) || own.is_some_and(|n| n.unknown),
            "✦",
            fl!("legend-unknown"),
        ),
    ]
    .into_iter()
    .filter_map(|(present, marker, text)| present.then(|| format!("{marker} {text}")))
    .collect();
    if !legend.is_empty() {
        println!("{}", paint(legend.join(" · "), term::DIM));
    }
    println!();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(terminal: Option<usize>) -> String {
        let columns = [
            Column {
                title: "#".into(),
                align: Align::Right,
                flexible: false,
            },
            Column {
                title: "Name".into(),
                align: Align::Left,
                flexible: true,
            },
        ];
        let rows = [
            vec![("1".into(), ""), ("🐙 Octopus garden".into(), "")],
            vec![("10".into(), ""), ("Ana".into(), "")],
        ];
        table(&columns, &rows, terminal)
    }

    #[test]
    fn table_layout() {
        assert_eq!(
            sample(None),
            "\
╭────┬───────────────────╮
│  # │ Name              │
├────┼───────────────────┤
│  1 │ 🐙 Octopus garden │
│ 10 │ Ana               │
╰────┴───────────────────╯
"
        );
    }

    #[test]
    fn table_fits_the_terminal() {
        let out = sample(Some(20));
        assert!(out.lines().all(|l| width(l) == 20), "{out}");
        assert!(out.contains("│ 🐙 Octopu… │") || out.contains("…"));
        // It is never cut to nothing.
        assert_eq!(width(sample(Some(5)).lines().next().unwrap()), 17);
    }
}
