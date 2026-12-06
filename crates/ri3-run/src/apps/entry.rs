//! Reading a `.desktop` file's `[Desktop Entry]` group, as the Desktop
//! Entry Specification says: `key=value` lines, escapes in strings and
//! lists, and localized keys such as `Name[de]`.

use std::collections::HashMap;

/// The `[Desktop Entry]` group: raw values by key, the locale in the key
/// (`Name[de_DE]`) included.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    values: HashMap<String, String>,
}

impl Entry {
    /// Parses a file's text. Only `[Desktop Entry]` is kept; a file
    /// without it, or with a line that is neither a comment, a group nor
    /// `key=value`, is an error.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut values = HashMap::new();
        let mut group: Option<&str> = None;
        let mut seen = false;
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                group = Some(name);
                seen |= name == "Desktop Entry";
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("line {}: not `key=value`", n + 1));
            };
            match group {
                None => return Err(format!("line {}: a key before any group", n + 1)),
                Some("Desktop Entry") => {
                    // The first value of a key counts.
                    values
                        .entry(key.trim().to_owned())
                        .or_insert_with(|| value.trim().to_owned());
                }
                Some(_) => {}
            }
        }
        if !seen {
            return Err("no [Desktop Entry] group".into());
        }
        Ok(Self { values })
    }

    /// A string value, unescaped.
    pub fn string(&self, key: &str) -> Option<String> {
        self.values.get(key).map(|v| unescape(v))
    }

    /// A localized string: the best key for `locales` (most specific
    /// first, as [`locale_keys`] gives), then the plain key.
    pub fn localized(&self, key: &str, locales: &[String]) -> Option<String> {
        locales
            .iter()
            .find_map(|l| self.string(&format!("{key}[{l}]")))
            .or_else(|| self.string(key))
    }

    /// A list of strings split at `;`, each unescaped.
    pub fn list(&self, key: &str) -> Option<Vec<String>> {
        self.values.get(key).map(|v| split_list(v))
    }

    pub fn localized_list(&self, key: &str, locales: &[String]) -> Option<Vec<String>> {
        locales
            .iter()
            .find_map(|l| self.list(&format!("{key}[{l}]")))
            .or_else(|| self.list(key))
    }

    /// A boolean: only `true` is true.
    pub fn bool(&self, key: &str) -> bool {
        self.values.get(key).is_some_and(|v| v == "true")
    }
}

/// `\s`, `\n`, `\t`, `\r` and `\\`; other backslashes stay as written.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Splits at `;` that is not escaped as `\;`; empty items are dropped.
fn split_list(value: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut item = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(';') => item.push(';'),
                Some(next) => {
                    item.push('\\');
                    item.push(next);
                }
                None => item.push('\\'),
            },
            ';' => items.push(std::mem::take(&mut item)),
            c => item.push(c),
        }
    }
    items.push(item);
    items
        .iter()
        .map(|i| unescape(i))
        .filter(|i| !i.is_empty())
        .collect()
}

/// The locale suffixes to try for `LC_ALL`, `LC_MESSAGES` or `LANG`
/// (the first that is set), most specific first: `ll_CC@m`, `ll_CC`,
/// `ll@m`, `ll`.
pub fn locale_keys(locale: &str) -> Vec<String> {
    // `ll_CC.UTF-8@m`: the encoding is not part of the key.
    let (rest, modifier) = match locale.split_once('@') {
        Some((r, m)) => (r, Some(m)),
        None => (locale, None),
    };
    let rest = rest.split('.').next().unwrap_or_default();
    let (lang, country) = match rest.split_once('_') {
        Some((l, c)) => (l, Some(c)),
        None => (rest, None),
    };
    if lang.is_empty() || lang == "C" || lang == "POSIX" {
        return Vec::new();
    }
    let mut keys = Vec::new();
    if let (Some(c), Some(m)) = (country, modifier) {
        keys.push(format!("{lang}_{c}@{m}"));
    }
    if let Some(c) = country {
        keys.push(format!("{lang}_{c}"));
    }
    if let Some(m) = modifier {
        keys.push(format!("{lang}@{m}"));
    }
    keys.push(lang.to_owned());
    keys
}

/// The messages locale of this process.
pub fn current_locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\
# A comment
[Desktop Entry]
Type=Application
Name=Files
Name[de]=Dateien
Name[de_AT]=Dateien AT
Name[sr@latin]=Datoteke
Comment = Browse\\sfiles\\\\here
Keywords=folder;manager\\;x;;explore;
Keywords[de]=Ordner;
NoDisplay=true
Hidden=1

[Desktop Action new]
Name=New Window
Type=Link
";

    #[test]
    fn only_the_desktop_entry_group_counts() {
        let e = Entry::parse(FILE).unwrap();
        assert_eq!(e.string("Name").as_deref(), Some("Files"));
        assert_eq!(e.string("Type").as_deref(), Some("Application"));
        assert!(Entry::parse("[Other]\nName=x\n").is_err());
        assert!(Entry::parse("Name=x\n[Desktop Entry]\n").is_err());
        assert!(Entry::parse("[Desktop Entry]\nnonsense\n").is_err());
    }

    #[test]
    fn escapes_and_lists() {
        let e = Entry::parse(FILE).unwrap();
        assert_eq!(e.string("Comment").as_deref(), Some("Browse files\\here"));
        assert_eq!(
            e.list("Keywords").unwrap(),
            ["folder", "manager;x", "explore"]
        );
        assert!(e.bool("NoDisplay"));
        assert!(!e.bool("Hidden"));
        assert!(!e.bool("Terminal"));
    }

    #[test]
    fn localized_keys() {
        let e = Entry::parse(FILE).unwrap();
        let name = |locale: &str| e.localized("Name", &locale_keys(locale)).unwrap();
        assert_eq!(name("de_AT.UTF-8"), "Dateien AT");
        assert_eq!(name("de_CH.UTF-8"), "Dateien");
        assert_eq!(name("sr_RS@latin"), "Datoteke");
        assert_eq!(name("fr_FR"), "Files");
        assert_eq!(name("C.UTF-8"), "Files");
        assert_eq!(name(""), "Files");
        assert_eq!(
            e.localized_list("Keywords", &locale_keys("de_DE")).unwrap(),
            ["Ordner"]
        );
        assert_eq!(
            locale_keys("sr_RS.UTF-8@latin"),
            ["sr_RS@latin", "sr_RS", "sr@latin", "sr"]
        );
    }
}
