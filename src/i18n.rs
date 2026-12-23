//! Messages in the system's language.
//!
//! The catalogues under `i18n/`, one file per language, are embedded in the
//! binary.  They are written in a small subset of Fluent: plain messages,
//! indented continuation lines and `{ $name }` placeholders.  A message that
//! depends on a number is one message per form: `-zero` (optional), `-one`
//! and `-other`.
//!
//! The language follows `LC_ALL`, `LC_MESSAGES` or `LANG`; English is the
//! fallback.  The tests check that both languages have the same messages with
//! the same placeholders, and that the code only asks for messages that exist.

use std::collections::HashMap;
use std::sync::LazyLock;

type Catalogue = HashMap<&'static str, String>;

/// Every language, English (the fallback) first.
const LANGUAGES: &[(&str, &str)] = &[
    ("en", include_str!("../i18n/en.ftl")),
    ("es", include_str!("../i18n/es.ftl")),
];

static FALLBACK: LazyLock<Catalogue> = LazyLock::new(|| parse(LANGUAGES[0].1));

static CURRENT: LazyLock<Catalogue> = LazyLock::new(|| {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    parse(language(&locale))
});

/// The catalogue for a locale such as `es_ES.UTF-8`.
fn language(locale: &str) -> &'static str {
    let code = locale.split(['-', '_', '.', '@']).next().unwrap_or("");
    LANGUAGES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(code))
        .unwrap_or(&LANGUAGES[0])
        .1
}

fn parse(source: &'static str) -> Catalogue {
    let mut messages: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in source.lines() {
        if line.is_empty() || line.starts_with(' ') {
            if let Some((_, lines)) = messages.last_mut() {
                lines.push(line);
            }
        } else if !line.starts_with('#')
            && let Some((id, text)) = line.split_once('=')
        {
            messages.push((id.trim(), vec![text.trim()]));
        }
    }
    messages
        .into_iter()
        .map(|(id, lines)| {
            let (first, rest) = lines.split_first().expect("a message has a first line");
            let indent = rest
                .iter()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.len() - l.trim_start().len())
                .min()
                .unwrap_or(0);
            let mut text = String::from(*first);
            for line in rest {
                text.push('\n');
                text.push_str(line.get(indent..).unwrap_or(""));
            }
            (id, text.trim().to_string())
        })
        .collect()
}

/// Replace the `{ $name }` placeholders of `text`.  Values are inserted as
/// they are: braces in them (a node may have any name) mean nothing.
fn fill(text: &str, args: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{ $") {
        out.push_str(before);
        let (name, tail) = after.split_once(" }").unwrap_or((after, ""));
        if let Some((_, value)) = args.iter().find(|(n, _)| *n == name) {
            out.push_str(value);
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn lookup(id: &str) -> Option<&'static str> {
    CURRENT
        .get(id)
        .or_else(|| FALLBACK.get(id))
        .map(String::as_str)
}

/// A message by its id, or the id itself if there is no such message.  Use
/// [`fl!`](crate::fl).
pub fn text(id: &str, args: &[(&str, String)]) -> String {
    lookup(id).map_or_else(|| id.to_string(), |text| fill(text, args))
}

/// The form of a message for `count`.  Use [`fln!`](crate::fln).
pub fn plural(id: &str, count: usize, args: &[(&str, String)]) -> String {
    let form = match count {
        0 if lookup(&format!("{id}-zero")).is_some() => "zero",
        1 => "one",
        _ => "other",
    };
    text(&format!("{id}-{form}"), args)
}

/// Translate a message: `fl!("id")` or `fl!("id", name = value, ...)`.
#[macro_export]
macro_rules! fl {
    ($id:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::text($id, &[$((stringify!($name), $value.to_string())),*])
    };
}

/// Translate a message that depends on a number, available in it as `$count`.
#[macro_export]
macro_rules! fln {
    ($id:literal, $count:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        let count: usize = $count;
        $crate::i18n::plural(
            $id,
            count,
            &[("count", count.to_string()) $(, (stringify!($name), $value.to_string()))*],
        )
    }};
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const SOURCES: &[&str] = &[
        include_str!("main.rs"),
        include_str!("cli.rs"),
        include_str!("device.rs"),
        include_str!("display.rs"),
        include_str!("link.rs"),
        include_str!("meshcore.rs"),
        include_str!("meshtastic.rs"),
        include_str!("nodes.rs"),
        include_str!("share.rs"),
    ];

    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split("{ $")
            .skip(1)
            .filter_map(|rest| rest.split_once(" }").map(|(name, _)| name))
            .collect()
    }

    /// Ids given to `macro_name` anywhere in the code.
    fn used(macro_name: &str) -> BTreeSet<&'static str> {
        SOURCES
            .iter()
            .flat_map(|source| source.split(macro_name).skip(1))
            .filter_map(|rest| rest.trim_start().strip_prefix('"')?.split('"').next())
            .collect()
    }

    #[test]
    fn translations_match_english() {
        let english = parse(LANGUAGES[0].1);
        assert!(english.len() > 50);
        for (code, source) in &LANGUAGES[1..] {
            let other = parse(source);
            let ids = |c: &Catalogue| c.keys().copied().collect::<BTreeSet<_>>();
            assert_eq!(ids(&english), ids(&other), "{code}");
            for (id, text) in &english {
                assert_eq!(placeholders(text), placeholders(&other[id]), "{code}: {id}");
            }
        }
    }

    #[test]
    fn messages_and_code_match() {
        let english = parse(LANGUAGES[0].1);
        let mut expected: BTreeSet<String> = used("fl!(").iter().map(|s| s.to_string()).collect();
        for id in used("fln!(") {
            expected.insert(format!("{id}-one"));
            expected.insert(format!("{id}-other"));
        }
        let defined: BTreeSet<String> = english
            .keys()
            .filter(|id| !id.ends_with("-zero"))
            .map(|s| s.to_string())
            .collect();
        assert_eq!(defined, expected);
    }

    #[test]
    fn parses_continuation_lines_and_comments() {
        let c =
            parse("# note\na = one\nb =\n    two\n      three\n\n    four\n\n## end\nc = x = y\n");
        assert_eq!(c["a"], "one");
        assert_eq!(c["b"], "two\n  three\n\nfour");
        assert_eq!(c["c"], "x = y");
    }

    #[test]
    fn fills_placeholders_once() {
        let args = [("a", "{ $b }".to_string()), ("b", "B".to_string())];
        assert_eq!(fill("<{ $a }> { $b }{ $b }.", &args), "<{ $b }> BB.");
    }

    #[test]
    fn language_from_locale() {
        assert_eq!(language("es_ES.UTF-8"), LANGUAGES[1].1);
        for locale in ["en_GB.UTF-8", "C.UTF-8", "POSIX", "", "fr_FR"] {
            assert_eq!(language(locale), LANGUAGES[0].1);
        }
    }
}
