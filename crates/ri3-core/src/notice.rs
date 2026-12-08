//! Notices (RFC 0013): short messages `ri3-status` shows in a corner of
//! the focused output, and the texts `ri3` sends for its own. See
//! `spec/status-bar.md`, "Notices".

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The longest notice text, in characters; longer text is cut with `…`.
pub const MAX_TEXT: usize = 500;
/// The most config warnings a reload notice lists.
pub const MAX_WARNINGS: usize = 5;

/// How important a notice is: its colour and how long it stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Info,
    Warning,
    /// Stays until clicked.
    Error,
}

impl Level {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    /// How long a notice of this level stays, for `[notices] timeout`
    /// `base`: info `base`, warning twice that, error until clicked.
    pub fn timeout(self, base: Duration) -> Option<Duration> {
        match self {
            Self::Info => Some(base),
            Self::Warning => Some(base * 2),
            Self::Error => None,
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A notice: its level and plain text. The first line is the title.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    pub level: Level,
    pub text: String,
}

impl Notice {
    pub fn new(level: Level, text: impl AsRef<str>) -> Self {
        Self {
            level,
            text: cut(text.as_ref()),
        }
    }

    /// After a good `reload`: `info`, or `warning` with one line per
    /// config warning, at most [`MAX_WARNINGS`].
    pub fn reloaded(warnings: &[String]) -> Self {
        if warnings.is_empty() {
            return Self::new(Level::Info, "Config reloaded");
        }
        let mut text = String::from("Config reloaded with warnings");
        for w in warnings.iter().take(MAX_WARNINGS) {
            text.push('\n');
            text.push_str(w);
        }
        if warnings.len() > MAX_WARNINGS {
            text.push_str(&format!("\n… and {} more", warnings.len() - MAX_WARNINGS));
        }
        Self::new(Level::Warning, text)
    }

    /// A `reload` that failed: the line and the reason.
    pub fn reload_failed(error: &str) -> Self {
        Self::new(
            Level::Error,
            format!("Config not reloaded\n{error}; the old config stays"),
        )
    }

    /// A `[[startup]]` program that could not start.
    pub fn startup_failed(command: &str, reason: &str) -> Self {
        Self::new(Level::Error, format!("`{command}` cannot start\n{reason}"))
    }
}

/// `text` without control characters but line breaks and tabs, cut to
/// [`MAX_TEXT`] characters with `…`.
pub fn cut(text: &str) -> String {
    let clean = text
        .trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t');
    let mut out: String = clean.clone().take(MAX_TEXT).collect();
    if clean.count() > MAX_TEXT {
        out.pop();
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_to_the_limit() {
        let long = "x".repeat(MAX_TEXT + 10);
        let c = cut(&long);
        assert_eq!(c.chars().count(), MAX_TEXT);
        assert!(c.ends_with('…'));
        let exact = "y".repeat(MAX_TEXT);
        assert_eq!(cut(&exact), exact);
        assert_eq!(cut("  a\u{7}b\nc  "), "ab\nc");
    }

    #[test]
    fn reload_texts() {
        assert_eq!(
            Notice::reloaded(&[]),
            Notice {
                level: Level::Info,
                text: "Config reloaded".into()
            }
        );
        let warnings: Vec<String> = (1..=7).map(|i| format!("w{i}")).collect();
        let n = Notice::reloaded(&warnings);
        assert_eq!(n.level, Level::Warning);
        assert_eq!(
            n.text,
            "Config reloaded with warnings\nw1\nw2\nw3\nw4\nw5\n… and 2 more"
        );
        let n = Notice::reloaded(&warnings[..2]);
        assert_eq!(n.text, "Config reloaded with warnings\nw1\nw2");
        let n = Notice::reload_failed("line 12: expected `=`");
        assert_eq!(n.level, Level::Error);
        assert_eq!(
            n.text,
            "Config not reloaded\nline 12: expected `=`; the old config stays"
        );
    }

    #[test]
    fn timeouts_by_level() {
        let base = Duration::from_secs(3);
        assert_eq!(Level::Info.timeout(base), Some(base));
        assert_eq!(Level::Warning.timeout(base), Some(Duration::from_secs(6)));
        assert_eq!(Level::Error.timeout(base), None);
    }
}
