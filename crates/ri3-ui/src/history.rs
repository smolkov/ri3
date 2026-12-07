//! History files of the runner and the command panel:
//! `$XDG_STATE_HOME/ri3/<name>` (default `~/.local/state`), one entry per
//! line, most recent first, at most [`MAX`].

use std::path::{Path, PathBuf};

pub const MAX: usize = 20;

/// The path of history file `name`, such as `runner-history`.
pub fn path(name: &str) -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let state = var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("ri3").join(name))
}

/// The entries in the file, most recent first; none when it cannot be
/// read.
pub fn read(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|text| parse(&text))
        .unwrap_or_default()
}

fn parse(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The history after using `entry`: it goes to the top, entries that
/// `keep` refuses (applications that are gone, lines that no longer
/// parse) are dropped, and it keeps [`MAX`].
pub fn pushed(history: &[String], entry: &str, keep: impl Fn(&str) -> bool) -> Vec<String> {
    std::iter::once(entry)
        .chain(history.iter().map(String::as_str).filter(|h| *h != entry))
        .filter(|h| keep(h))
        .take(MAX)
        .map(str::to_owned)
        .collect()
}

/// Writes the history, creating its directory.
pub fn write(path: &Path, history: &[String]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = history.join("\n");
    text.push('\n');
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn pushed_goes_to_the_top_and_refused_entries_are_dropped() {
        let history = parse("b\n\na\n gone \nc\n");
        assert_eq!(history, ["b", "a", "gone", "c"]);
        let known: HashSet<&str> = ["a", "b", "c"].into();
        let keep = |h: &str| known.contains(h);
        assert_eq!(pushed(&history, "a", keep), ["a", "b", "c"]);
        assert_eq!(pushed(&[], "c", keep), ["c"]);
    }

    #[test]
    fn at_most_twenty() {
        let ids: Vec<String> = (0..30).map(|i| i.to_string()).collect();
        let h = pushed(&ids[..25], "29", |_| true);
        assert_eq!(h.len(), MAX);
        assert_eq!(h[0], "29");
        assert_eq!(h[1], "0");
        assert_eq!(h[19], "18");
    }

    #[test]
    fn written_and_read_back() {
        let dir = std::env::temp_dir().join(format!("ri3-ui-history-{}", std::process::id()));
        let path = dir.join("ri3/runner-history");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(read(&path).is_empty());
        write(&path, &["a".into(), "b".into()]).unwrap();
        assert_eq!(read(&path), ["a", "b"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
