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

/// The config file and the way to make `ri3` read it.
pub struct ConfigFile {
    pub path: PathBuf,
}

impl ConfigFile {
    /// The file's text; a missing file is empty.
    pub fn read(&self) -> Result<String, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(t) => Ok(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(format!("cannot read {}: {e}", self.path.display())),
        }
    }

    /// The file parsed as `ri3` parses it.
    pub fn load(&self) -> Result<Config, String> {
        Config::parse(&self.read()?).map_err(|e| format!("the config has an error: {e}"))
    }

    /// `text` parsed and its theme looked up, as `ri3` loads it.
    fn check(&self, text: &str) -> Result<Config, String> {
        let config = Config::parse(text).map_err(|e| e.to_string())?;
        config
            .check_theme(crate::theme::dir(&self.path).as_deref())
            .map_err(|e| e.to_string())?;
        Ok(config)
    }

    /// Makes `edits`, then calls `reload`. Returns the new config. On any
    /// error the file is as it was.
    pub fn change(
        &self,
        edits: &[Edit],
        reload: impl FnOnce() -> Result<(), String>,
    ) -> Result<Config, String> {
        let old = self.read()?;
        let new = apply(&old, edits)?;
        if new == old {
            return self.check(&new);
        }
        let config = self.check(&new)?;
        write(&self.path, &new)?;
        if let Err(e) = reload() {
            write(&self.path, &old)
                .map_err(|w| format!("{e}; putting the old config back failed: {w}"))?;
            return Err(e);
        }
        Ok(config)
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
        ConfigFile { path }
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
        };
        file.change(&[Edit::set(&["lock", "before-sleep"], false)], || Ok(()))
            .unwrap();
        assert_eq!(file.read().unwrap(), "[lock]\nbefore-sleep = false\n");
    }
}
