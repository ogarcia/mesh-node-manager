//! Terminal basics: colours, text width and diagnostics.

use std::io::IsTerminal;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU8, Ordering};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// SGR parameters of the styles in use.
pub const BOLD: &str = "1";
pub const DIM: &str = "2";
pub const RED: &str = "31";
pub const GREEN: &str = "32";
pub const YELLOW: &str = "33";
pub const BLUE: &str = "34";
pub const MAGENTA: &str = "35";
pub const CYAN: &str = "36";
pub const GREY: &str = "90";
pub const BOLD_RED: &str = "1;31";
pub const BOLD_GREEN: &str = "1;32";
pub const BOLD_YELLOW: &str = "1;33";
pub const BOLD_MAGENTA: &str = "1;35";
pub const BOLD_CYAN: &str = "1;36";
pub const PLAIN: &str = "";

fn wants_colour(is_terminal: bool) -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if set("NO_COLOR") {
        return false;
    }
    set("CLICOLOR_FORCE") || (is_terminal && std::env::var_os("TERM").is_none_or(|t| t != "dumb"))
}

static STDOUT_COLOUR: LazyLock<bool> =
    LazyLock::new(|| wants_colour(std::io::stdout().is_terminal()));
static STDERR_COLOUR: LazyLock<bool> =
    LazyLock::new(|| wants_colour(std::io::stderr().is_terminal()));

fn styled(text: &str, style: &str, enabled: bool) -> String {
    if enabled && !style.is_empty() && !text.is_empty() {
        format!("\x1b[{style}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// `text` in `style`, for standard output.
pub fn paint(text: impl AsRef<str>, style: &str) -> String {
    styled(text.as_ref(), style, *STDOUT_COLOUR)
}

/// `text` in `style`, for standard error.
pub fn paint_err(text: impl AsRef<str>, style: &str) -> String {
    styled(text.as_ref(), style, *STDERR_COLOUR)
}

/// Columns `text` takes on screen, not counting its colours.
pub fn width(text: &str) -> usize {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("\x1b[") {
        plain.push_str(before);
        rest = after.split_once('m').map_or("", |(_, tail)| tail);
    }
    plain.push_str(rest);
    plain.width()
}

/// Cut plain `text` to at most `max` columns, marking the cut with `…`.
pub fn truncate(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        used += c.width().unwrap_or(0);
        if used >= max {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

/// Columns of the terminal, `None` when the output is not one.
pub fn columns() -> Option<usize> {
    terminal_size::terminal_size_of(std::io::stdout()).map(|(w, _)| w.0.into())
}

static VERBOSITY: AtomicU8 = AtomicU8::new(0);

pub fn set_verbosity(level: u8) {
    VERBOSITY.store(level, Ordering::Relaxed);
}

pub fn verbosity() -> u8 {
    VERBOSITY.load(Ordering::Relaxed)
}

/// Connection details, shown with `-v`.
#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => {
        if $crate::term::verbosity() >= 1 { eprintln!("[info] {}", format_args!($($arg)*)) }
    };
}

/// Debug output, shown with `-vv`.
#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => {
        if $crate::term::verbosity() >= 2 { eprintln!("[debug] {}", format_args!($($arg)*)) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_ignores_colours() {
        assert_eq!(width(&styled("año", RED, true)), 3);
        assert_eq!(width("🐙 x"), 4);
    }

    #[test]
    fn truncate_counts_columns() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "ab…");
        assert_eq!(truncate("🐙🐙🐙", 4), "🐙…");
    }
}
