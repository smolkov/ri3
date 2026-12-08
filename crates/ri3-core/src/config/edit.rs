//! Writing the config file (RFC 0008; moved here by RFC 0010 so the
//! compositor's `theme <name> save` uses it too): only the keys of a
//! change are set or removed, so the user's comments, order and other
//! sections stay as they were.
//!
//! Each change reads the file fresh, checks the result with the same
//! parser `ri3` uses, writes it through a temporary file, and asks `ri3`
//! to `reload`. If `ri3` rejects it, the old file is put back.

use std::path::{Path, PathBuf};

use super::Config;
use toml_edit::{DocumentMut, Item, Table, Value};

/// One key to set, or to remove with `None`.
#[derive(Clone, Debug)]
pub struct Edit {
    /// Table names, then the key: `["idle", "lock"]`.
    pub path: Vec<String>,
    pub value: Option<Value>,
}

/// Values compare as they are written.
impl PartialEq for Edit {
    fn eq(&self, other: &Self) -> bool {
        let text = |v: &Option<Value>| v.as_ref().map(|v| v.to_string().trim().to_owned());
        self.path == other.path && text(&self.value) == text(&other.value)
    }
}

impl Edit {
    pub fn set(path: &[&str], value: impl Into<Value>) -> Self {
        Self {
            path: path.iter().map(|s| (*s).to_owned()).collect(),
            value: Some(value.into()),
        }
    }

    pub fn remove(path: &[&str]) -> Self {
        Self {
            path: path.iter().map(|s| (*s).to_owned()).collect(),
            value: None,
        }
    }

    /// Sets the key, or removes it when `value` is the default, so the
    /// file holds only what the user chose.
    pub fn set_or_default<T: PartialEq + Into<Value>>(path: &[&str], value: T, default: T) -> Self {
        if value == default {
            Self::remove(path)
        } else {
            Self::set(path, value)
        }
    }
}

/// `text` with `edits` made.
pub fn apply(text: &str, edits: &[Edit]) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| format!("the config is not valid TOML: {e}"))?;
    for edit in edits {
        let Some((key, tables)) = edit.path.split_last() else {
            continue;
        };
        match &edit.value {
            Some(v) => set(doc.as_table_mut(), tables, key, v.clone())?,
            None => {
                remove(doc.as_table_mut(), tables, key)?;
            }
        }
    }
    Ok(doc.to_string())
}

/// The string list at `path` in `text`, empty when it is not there.
pub fn list(text: &str, path: &[&str]) -> Result<Vec<String>, String> {
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| format!("the config is not valid TOML: {e}"))?;
    let Some(item) = lookup(doc.as_item(), path) else {
        return Ok(Vec::new());
    };
    let arr = item
        .as_array()
        .ok_or_else(|| format!("`{}` in the config is not a list", path.join(".")))?;
    Ok(arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect())
}

fn lookup<'a>(item: &'a Item, path: &[&str]) -> Option<&'a Item> {
    let Some((first, rest)) = path.split_first() else {
        return Some(item);
    };
    lookup(item.get(first)?, rest)
}

/// The edit that takes `remove` out of the string list at `path` in
/// `text` and appends `add`. The list keeps its layout and the comments
/// of the items that stay; a new item is laid out like the last one. A
/// list left empty is removed.
pub fn list_edit(
    text: &str,
    path: &[&str],
    add: &[String],
    remove: &[String],
) -> Result<Edit, String> {
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| format!("the config is not valid TOML: {e}"))?;
    let old = match lookup(doc.as_item(), path) {
        None => toml_edit::Array::new(),
        Some(item) => item
            .as_array()
            .cloned()
            .ok_or_else(|| format!("`{}` in the config is not a list", path.join(".")))?,
    };
    let raw = |r: Option<&toml_edit::RawString>| {
        r.and_then(toml_edit::RawString::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    // Each item with the text before it. A comment after an item, on its
    // line, is in the text before the next item, up to the line's end.
    let mut items: Vec<(Value, String)> = old
        .iter()
        .map(|v| (v.clone(), raw(v.decor().prefix())))
        .collect();
    let mut trailing = old.trailing().as_str().unwrap_or_default().to_owned();
    let mut i = 0;
    while let Some((v, _)) = items.get(i) {
        if !v.as_str().is_some_and(|s| remove.iter().any(|r| r == s)) {
            i += 1;
            continue;
        }
        let gone = items.remove(i).1;
        match items.get_mut(i) {
            Some((_, next)) => *next = join_prefix(&gone, next),
            // The end of the list, after its last item.
            None if gone.contains('\n') && trailing.contains('\n') => {
                trailing = join_prefix(&gone, &trailing);
            }
            None => {}
        }
    }
    for a in add {
        let prefix = match items.last() {
            None => String::new(),
            Some((_, last)) => match last.rfind('\n') {
                None => " ".to_owned(),
                Some(n) => {
                    let indent = last.get(n + 1..).unwrap_or_default();
                    // The last item's comment stays on its line.
                    let (comment, rest) = match trailing.find('\n') {
                        Some(t) => trailing.split_at(t),
                        None => ("", trailing.as_str()),
                    };
                    let prefix = format!("{comment}\n{indent}");
                    trailing = if rest.is_empty() {
                        "\n".into()
                    } else {
                        rest.to_owned()
                    };
                    prefix
                }
            },
        };
        items.push((Value::from(a.as_str()), prefix));
    }
    if items.is_empty() {
        return Ok(Edit::remove(path));
    }
    let mut arr = toml_edit::Array::new();
    for (mut v, prefix) in items {
        v.decor_mut().set_prefix(prefix);
        arr.push_formatted(v);
    }
    arr.set_trailing(trailing);
    arr.set_trailing_comma(old.trailing_comma());
    Ok(Edit::set(path, Value::Array(arr)))
}

/// The text before the item after a removed one: the removed item's
/// lead, then what follows the end of the removed item's line.
fn join_prefix(gone: &str, next: &str) -> String {
    match (gone.find('\n'), next.find('\n')) {
        (Some(g), Some(n)) => format!(
            "{}{}",
            gone.get(..g).unwrap_or_default(),
            next.get(n..).unwrap_or_default()
        ),
        (None, Some(_)) => next.to_owned(),
        (_, None) => gone.to_owned(),
    }
}

fn not_a_table(name: &str) -> String {
    format!("`{name}` in the config is not a table; change it by hand")
}

fn set(table: &mut Table, tables: &[String], key: &str, value: Value) -> Result<(), String> {
    let Some((first, rest)) = tables.split_first() else {
        match table.get_mut(key) {
            // Keep the comments around an existing value.
            Some(Item::Value(old)) => {
                let decor = old.decor().clone();
                *old = value;
                *old.decor_mut() = decor;
            }
            Some(_) => return Err(not_a_table(key)),
            None => {
                table.insert(key, Item::Value(value));
            }
        }
        return Ok(());
    };
    let item = table.entry(first).or_insert_with(|| {
        let mut t = Table::new();
        // No `[input]` header for a table that only holds tables.
        t.set_implicit(true);
        Item::Table(t)
    });
    match item {
        Item::Table(t) => set(t, rest, key, value),
        Item::Value(Value::InlineTable(t)) => set_inline(t, first, rest, key, value),
        _ => Err(not_a_table(first)),
    }
}

/// The same inside an inline table, such as `idle = { lock = 300 }`.
fn set_inline(
    table: &mut toml_edit::InlineTable,
    name: &str,
    tables: &[String],
    key: &str,
    value: Value,
) -> Result<(), String> {
    let Some((first, rest)) = tables.split_first() else {
        match table.get_mut(key) {
            Some(old) if !old.is_inline_table() => {
                let decor = old.decor().clone();
                *old = value;
                *old.decor_mut() = decor;
            }
            Some(_) => return Err(not_a_table(key)),
            None => {
                table.insert(key, value);
            }
        }
        return Ok(());
    };
    match table
        .entry(first)
        .or_insert_with(|| Value::InlineTable(toml_edit::InlineTable::new()))
    {
        Value::InlineTable(t) => set_inline(t, first, rest, key, value),
        _ => Err(not_a_table(&format!("{name}.{first}"))),
    }
}

/// Removes `key`; a table left empty, without comments, goes too.
/// Returns whether the table it was in is now empty.
fn remove(table: &mut Table, tables: &[String], key: &str) -> Result<bool, String> {
    let Some((first, rest)) = tables.split_first() else {
        table.remove(key);
        return Ok(table.is_empty());
    };
    let empty = match table.get_mut(first) {
        None => return Ok(false),
        Some(Item::Table(t)) => {
            let empty = remove(t, rest, key)?;
            empty && !has_comment(t.decor().prefix())
        }
        Some(Item::Value(Value::InlineTable(t))) => {
            if rest.is_empty() {
                t.remove(key);
                t.is_empty()
            } else {
                return Err(not_a_table(first));
            }
        }
        Some(_) => return Err(not_a_table(first)),
    };
    if empty {
        table.remove(first);
    }
    Ok(table.is_empty())
}

fn has_comment(prefix: Option<&toml_edit::RawString>) -> bool {
    prefix
        .and_then(toml_edit::RawString::as_str)
        .is_some_and(|s| s.contains('#'))
}

/// Which file a key belongs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Config,
    /// The [host file](super::host): settings of one part of this machine.
    Host,
}

impl Edit {
    /// Where this key is written. See `spec/configuration.md`, "Host
    /// file": `[output."…"]`, `[workspace] output`, `[workspace.<n>] output`,
    /// `[background."<match>"]` and `[input."<device name>"]` belong to
    /// the machine; the rest is shared.
    pub fn target(&self) -> Target {
        let p: Vec<&str> = self.path.iter().map(String::as_str).collect();
        match p.as_slice() {
            ["output" | "background", _, ..] => Target::Host,
            ["workspace", "output", ..] | ["workspace", _, "output", ..] => Target::Host,
            ["input", device, ..] if *device != "*" && !device.starts_with("type:") => Target::Host,
            _ => Target::Config,
        }
    }
}

/// The config file, this machine's host file, and the way to make `ri3`
/// read them.
pub struct ConfigFile {
    pub path: PathBuf,
    /// The host file; `None` when the host name is unknown, and then
    /// every key goes into the config.
    pub host: Option<PathBuf>,
}

fn read_or_empty(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

impl ConfigFile {
    /// The config at `path`, with this machine's host file next to it.
    pub fn new(path: PathBuf) -> Self {
        let host = super::host::host_name().map(|h| super::host::host_path(&path, &h));
        Self { path, host }
    }

    /// The config's text; a missing file is empty.
    pub fn read(&self) -> Result<String, String> {
        read_or_empty(&self.path)
    }

    /// The host file's text; missing or none is empty.
    pub fn read_host(&self) -> Result<String, String> {
        self.host
            .as_deref()
            .map_or(Ok(String::new()), read_or_empty)
    }

    /// Both files parsed as `ri3` parses them.
    pub fn load(&self) -> Result<Config, String> {
        self.parse(&self.read()?, &self.read_host()?)
            .map_err(|e| format!("the config has an error: {e}"))
    }

    fn parse(&self, config: &str, host: &str) -> Result<Config, String> {
        let host = self.host.as_deref().map(|p| (p, host));
        Config::parse_with_host(config, host).map_err(|e| e.to_string())
    }

    /// The texts parsed and the theme looked up, as `ri3` loads them.
    fn check(&self, config: &str, host: &str) -> Result<Config, String> {
        let parsed = self.parse(config, host)?;
        parsed
            .check_theme(crate::theme::dir(&self.path).as_deref())
            .map_err(|e| e.to_string())?;
        Ok(parsed)
    }

    /// Makes `edits`, each in the file of its [`Target`]; a key written
    /// to the host file is removed from the config. Then calls `reload`.
    /// Returns the new config. On any error the files are as they were.
    pub fn change(
        &self,
        edits: &[Edit],
        reload: impl FnOnce() -> Result<(), String>,
    ) -> Result<Config, String> {
        let old = self.read()?;
        let old_host = self.read_host()?;
        let mut config_edits = Vec::new();
        let mut host_edits = Vec::new();
        for e in edits {
            if self.host.is_some() && e.target() == Target::Host {
                host_edits.push(e.clone());
                config_edits.push(Edit {
                    path: e.path.clone(),
                    value: None,
                });
            } else {
                config_edits.push(e.clone());
            }
        }
        let new = apply(&old, &config_edits)?;
        let new_host = if host_edits.is_empty() {
            old_host.clone()
        } else {
            apply(&old_host, &host_edits).map_err(|e| e.replacen("config", "host file", 1))?
        };
        if new == old && new_host == old_host {
            return self.check(&new, &new_host);
        }
        let config = self.check(&new, &new_host)?;
        let host_path = self.host.as_deref().filter(|_| new_host != old_host);
        if new != old {
            write(&self.path, &new)?;
        }
        if let Some(h) = host_path
            && let Err(e) = write(h, &new_host)
        {
            write(&self.path, &old)
                .map_err(|w| format!("{e}; putting the old config back failed: {w}"))?;
            return Err(e);
        }
        if let Err(e) = reload() {
            write(&self.path, &old)
                .map_err(|w| format!("{e}; putting the old config back failed: {w}"))?;
            if let Some(h) = host_path {
                restore(h, &old_host)
                    .map_err(|w| format!("{e}; putting the old host file back failed: {w}"))?;
            }
            return Err(e);
        }
        Ok(config)
    }
}

/// Puts `text` back at `path`; an empty text that was a missing file
/// removes it.
fn restore(path: &Path, text: &str) -> Result<(), String> {
    if text.is_empty() {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("cannot remove {}: {e}", path.display())),
        }
    } else {
        write(path, text)
    }
}

/// Writes `text` to a temporary file beside `path`, then renames it over
/// `path`, so a crash never leaves half a file.
fn write(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().ok_or("the config path has no directory")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config");
    let tmp = dir.join(format!(".{name}.ri3.tmp"));
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot replace {}: {e}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\
# My ri3 config.

[keys]
mod = \"Super\"   # the logo key

[idle]
# Lock soon.
lock = 120
screens-off = 600
";

    #[test]
    fn only_the_changed_key_differs() {
        let out = apply(FILE, &[Edit::set(&["idle", "lock"], 300)]).unwrap();
        assert_eq!(out, FILE.replace("lock = 120", "lock = 300"));
    }

    #[test]
    fn a_new_key_goes_into_its_table_and_a_new_table_at_the_end() {
        let out = apply(
            FILE,
            &[
                Edit::set(&["lock", "before-sleep"], false),
                Edit::set(&["idle", "screens-off"], 900),
            ],
        )
        .unwrap();
        assert!(out.starts_with("# My ri3 config."), "{out}");
        assert!(out.contains("screens-off = 900\n"), "{out}");
        assert!(out.ends_with("\n[lock]\nbefore-sleep = false\n"), "{out}");
        Config::parse(&out).unwrap();
    }

    #[test]
    fn quoted_table_names_without_an_empty_parent_header() {
        let out = apply(
            "",
            &[Edit::set(
                &["input", "Logitech G502", "accel-profile"],
                "flat",
            )],
        )
        .unwrap();
        assert_eq!(out, "[input.\"Logitech G502\"]\naccel-profile = \"flat\"\n");
        Config::parse(&out).unwrap();
    }

    #[test]
    fn removing_the_last_key_removes_its_table() {
        let text = "[keys]\nmod = \"Alt\"\n\n[lock]\nbefore-sleep = false\n";
        let out = apply(text, &[Edit::remove(&["lock", "before-sleep"])]).unwrap();
        assert_eq!(out, "[keys]\nmod = \"Alt\"\n");
        // A table with a comment above its header stays.
        let text = "# Idle times.\n[idle]\nlock = 60\n";
        let out = apply(text, &[Edit::remove(&["idle", "lock"])]).unwrap();
        assert_eq!(out, "# Idle times.\n[idle]\n");
        // A key's own comment goes with it.
        let out = apply(
            FILE,
            &[
                Edit::remove(&["idle", "lock"]),
                Edit::remove(&["idle", "screens-off"]),
            ],
        )
        .unwrap();
        assert!(!out.contains("idle") && !out.contains("Lock soon"), "{out}");
        // Removing what is not there changes nothing.
        assert_eq!(
            apply(FILE, &[Edit::remove(&["power", "lid"])]).unwrap(),
            FILE
        );
    }

    #[test]
    fn lists_keep_their_layout() {
        let text =
            "[backup]\n# Mine.\npaths = [\n  \"~/a\",  # the first\n  \"~/b\",  # the second\n]\n";
        let e = list_edit(text, &["backup", "paths"], &["~/c".into()], &["~/a".into()]).unwrap();
        let out = apply(text, &[e]).unwrap();
        assert_eq!(
            out,
            "[backup]\n# Mine.\npaths = [\n  \"~/b\",  # the second\n  \"~/c\",\n]\n"
        );
        let e = list_edit(text, &["backup", "paths"], &[], &["~/b".into()]).unwrap();
        assert_eq!(
            apply(text, &[e]).unwrap(),
            "[backup]\n# Mine.\npaths = [\n  \"~/a\",  # the first\n]\n"
        );
        let text = "[backup]\npaths = [\"~/a\", \"~/b\", \"~/c\"]\n";
        let e = list_edit(
            text,
            &["backup", "paths"],
            &[],
            &["~/a".into(), "~/c".into()],
        )
        .unwrap();
        assert_eq!(apply(text, &[e]).unwrap(), "[backup]\npaths = [\"~/b\"]\n");
        let text = "[backup]\nexclude = [\"x\"]\n";
        let e = list_edit(text, &["backup", "exclude"], &["y".into()], &[]).unwrap();
        assert_eq!(
            apply(text, &[e]).unwrap(),
            "[backup]\nexclude = [\"x\", \"y\"]\n"
        );
        // An empty list goes, and its table with it.
        let e = list_edit(text, &["backup", "exclude"], &[], &["x".into()]).unwrap();
        assert_eq!(apply(text, &[e]).unwrap(), "");
        // A new list in a new table.
        let e = list_edit(
            text,
            &["backup", "packages", "debian"],
            &["fd-find".into()],
            &[],
        )
        .unwrap();
        assert_eq!(
            apply(text, &[e]).unwrap(),
            "[backup]\nexclude = [\"x\"]\n\n[backup.packages]\ndebian = [\"fd-find\"]\n"
        );
        assert_eq!(list(text, &["backup", "exclude"]).unwrap(), ["x"]);
        assert!(list(text, &["backup", "paths"]).unwrap().is_empty());
        assert!(list("[backup]\npaths = 1\n", &["backup", "paths"]).is_err());
    }

    #[test]
    fn inline_tables_are_edited_in_place() {
        let text = "idle = { lock = 120, screens-off = 600 }\n";
        let out = apply(text, &[Edit::set(&["idle", "lock"], 60)]).unwrap();
        assert_eq!(out, "idle = { lock = 60, screens-off = 600 }\n");
        let out = apply(text, &[Edit::remove(&["idle", "lock"])]).unwrap();
        assert_eq!(out, "idle = { screens-off = 600 }\n");
    }

    #[test]
    fn a_value_where_a_table_should_be_is_an_error() {
        let e = apply("idle = 5\n", &[Edit::set(&["idle", "lock"], 60)]).unwrap_err();
        assert!(e.contains("`idle`"), "{e}");
    }

    #[test]
    fn the_default_value_is_removed() {
        assert_eq!(
            Edit::set_or_default(&["idle", "lock"], 300, 300),
            Edit::remove(&["idle", "lock"])
        );
        assert_eq!(
            Edit::set_or_default(&["idle", "lock"], 60, 300),
            Edit::set(&["idle", "lock"], 60)
        );
    }

    fn temp_file(name: &str, text: &str) -> ConfigFile {
        let dir = std::env::temp_dir().join(format!("ri3-edit-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        if !text.is_empty() {
            std::fs::write(&path, text).unwrap();
        }
        ConfigFile { path, host: None }
    }

    #[test]
    fn a_change_is_written_and_reloaded() {
        let file = temp_file("ok", FILE);
        let mut reloaded = false;
        let config = file
            .change(&[Edit::set(&["idle", "lock"], 60)], || {
                reloaded = true;
                Ok(())
            })
            .unwrap();
        assert!(reloaded);
        assert_eq!(config.idle.lock, Some(std::time::Duration::from_secs(60)));
        assert!(file.read().unwrap().contains("lock = 60"));
    }

    #[test]
    fn a_rejected_reload_puts_the_old_file_back() {
        let file = temp_file("rejected", FILE);
        let e = file
            .change(&[Edit::set(&["idle", "lock"], 60)], || Err("no".into()))
            .unwrap_err();
        assert_eq!(e, "no");
        assert_eq!(file.read().unwrap(), FILE);
    }

    #[test]
    fn an_invalid_result_is_never_written() {
        let file = temp_file("invalid", FILE);
        let e = file
            .change(&[Edit::set(&["idle", "lock"], -5)], || panic!("no reload"))
            .unwrap_err();
        assert!(e.contains("line"), "{e}");
        assert_eq!(file.read().unwrap(), FILE);
    }

    #[test]
    fn a_theme_that_does_not_load_is_never_written() {
        let file = temp_file("theme", FILE);
        let e = file
            .change(&[Edit::set(&["theme", "name"], "missing")], || {
                panic!("no reload")
            })
            .unwrap_err();
        assert!(e.contains("no theme `missing`"), "{e}");
        std::fs::create_dir_all(file.path.parent().unwrap().join("themes")).unwrap();
        std::fs::write(
            file.path.parent().unwrap().join("themes/mine.toml"),
            "[theme.palette]\naccent = \"#ff0000\"\n",
        )
        .unwrap();
        file.change(&[Edit::set(&["theme", "name"], "mine")], || Ok(()))
            .unwrap();
    }

    #[test]
    fn a_missing_file_and_directory_are_created() {
        let file = temp_file("missing", "");
        let file = ConfigFile {
            path: file.path.parent().unwrap().join("sub").join("config"),
            host: None,
        };
        file.change(&[Edit::set(&["lock", "before-sleep"], false)], || Ok(()))
            .unwrap();
        assert_eq!(file.read().unwrap(), "[lock]\nbefore-sleep = false\n");
    }

    fn with_host(name: &str, config: &str, host: &str) -> ConfigFile {
        let mut file = temp_file(name, config);
        let h = super::super::host::host_path(&file.path, "laptop");
        if !host.is_empty() {
            std::fs::create_dir_all(h.parent().unwrap()).unwrap();
            std::fs::write(&h, host).unwrap();
        }
        file.host = Some(h);
        file
    }

    #[test]
    fn machine_keys_go_to_the_host_file() {
        let t = |p: &[&str]| Edit::remove(p).target();
        assert_eq!(t(&["output", "DP-1", "scale"]), Target::Host);
        assert_eq!(t(&["workspace", "output", "9"]), Target::Host);
        assert_eq!(t(&["workspace", "9", "output"]), Target::Host);
        assert_eq!(t(&["workspace", "9", "name"]), Target::Config);
        assert_eq!(
            t(&["input", "Logitech G502", "accel-profile"]),
            Target::Host
        );
        assert_eq!(t(&["input", "Logitech G502"]), Target::Host);
        assert_eq!(t(&["background", "DP-1", "image"]), Target::Host);
        assert_eq!(t(&["input", "type:touchpad", "tap"]), Target::Config);
        assert_eq!(t(&["input", "*", "tap"]), Target::Config);
        assert_eq!(t(&["keyboard", "layout"]), Target::Config);
        assert_eq!(t(&["workspace", "auto-back-and-forth"]), Target::Config);
        assert_eq!(t(&["theme", "name"]), Target::Config);
    }

    #[test]
    fn a_moved_key_leaves_the_config() {
        let file = with_host(
            "moved",
            "[output.\"DP-1\"]\nscale = 1.5\nmode = \"1920x1080\"\n\n[keyboard]\nlayout = \"de\"\n",
            "",
        );
        let config = file
            .change(
                &[
                    Edit::set(&["output", "DP-1", "scale"], 2.0),
                    Edit::set(&["keyboard", "layout"], "us"),
                    Edit::set(&["input", "Logitech G502", "natural-scroll"], true),
                    Edit::set(&["input", "type:touchpad", "tap"], true),
                ],
                || Ok(()),
            )
            .unwrap();
        assert_eq!(
            file.read().unwrap(),
            "[output.\"DP-1\"]\nmode = \"1920x1080\"\n\n[keyboard]\nlayout = \"us\"\n\n\
             [input.\"type:touchpad\"]\ntap = true\n"
        );
        assert_eq!(
            file.read_host().unwrap(),
            "[output.DP-1]\nscale = 2.0\n\n\
             [input.\"Logitech G502\"]\nnatural-scroll = true\n"
        );
        let dp = config.outputs.iter().find(|o| o.pattern == "DP-1").unwrap();
        assert_eq!(dp.settings.scale, Some(2.0));
        assert!(dp.settings.mode.is_some());
        assert_eq!(file.load().unwrap(), config);
    }

    #[test]
    fn a_removed_machine_key_goes_from_both_files() {
        let file = with_host(
            "removed",
            "[output.\"DP-1\"]\nscale = 1.5\n",
            "[output.\"DP-1\"]\nscale = 2.0\n",
        );
        file.change(&[Edit::remove(&["output", "DP-1", "scale"])], || Ok(()))
            .unwrap();
        assert_eq!(file.read().unwrap(), "");
        assert_eq!(file.read_host().unwrap(), "");
    }

    #[test]
    fn a_rejected_reload_puts_both_files_back() {
        let file = with_host("rejected-host", "[output.\"DP-1\"]\nscale = 1.5\n", "");
        let e = file
            .change(&[Edit::set(&["output", "DP-1", "scale"], 2.0)], || {
                Err("no".into())
            })
            .unwrap_err();
        assert_eq!(e, "no");
        assert_eq!(file.read().unwrap(), "[output.\"DP-1\"]\nscale = 1.5\n");
        assert!(!file.host.as_ref().unwrap().exists());
    }

    #[test]
    fn without_a_host_name_machine_keys_stay_in_the_config() {
        let file = temp_file("no-host", "");
        file.change(&[Edit::set(&["output", "DP-1", "scale"], 2.0)], || Ok(()))
            .unwrap();
        assert_eq!(file.read().unwrap(), "[output.DP-1]\nscale = 2.0\n");
    }
}
