//! Recently started applications: `$XDG_STATE_HOME/ri3/runner-history`
//! (default `~/.local/state`), one desktop id per line, most recent
//! first, at most [`MAX`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const MAX: usize = 20;

pub fn path() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let state = var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("ri3").join("runner-history"))
}

/// The ids in the file, most recent first; none when it cannot be read.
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

/// The history after starting `id`: it goes to the top, ids of
/// applications that are gone are dropped, and it keeps [`MAX`].
pub fn started(history: &[String], id: &str, known: &HashSet<&str>) -> Vec<String> {
    std::iter::once(id)
        .chain(history.iter().map(String::as_str).filter(|h| *h != id))
        .filter(|h| known.contains(h))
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

    #[test]
    fn started_goes_to_the_top_and_gone_ids_are_dropped() {
        let history = parse("b\n\na\n gone \nc\n");
        assert_eq!(history, ["b", "a", "gone", "c"]);
        let known: HashSet<&str> = ["a", "b", "c"].into();
        assert_eq!(started(&history, "a", &known), ["a", "b", "c"]);
        assert_eq!(started(&[], "c", &known), ["c"]);
    }

    #[test]
    fn at_most_twenty() {
        let ids: Vec<String> = (0..30).map(|i| i.to_string()).collect();
        let known: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let h = started(&ids[..25], "29", &known);
        assert_eq!(h.len(), MAX);
        assert_eq!(h[0], "29");
        assert_eq!(h[1], "0");
        assert_eq!(h[19], "18");
    }

    #[test]
    fn written_and_read_back() {
        let dir = std::env::temp_dir().join(format!("ri3-run-history-{}", std::process::id()));
        let path = dir.join("ri3/runner-history");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(read(&path).is_empty());
        write(&path, &["a".into(), "b".into()]).unwrap();
        assert_eq!(read(&path), ["a", "b"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
