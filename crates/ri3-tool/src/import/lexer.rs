//! Reading an i3 or sway config: lines joined at a trailing `\`,
//! comments dropped, `include` followed, `set` variables replaced, and
//! `{ … }` blocks. See `spec/tool.md`, "import".

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::ctx::Env;
use crate::error::{Result, ToolError};

/// Where an entry is in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loc {
    pub file: PathBuf,
    pub line: usize,
    /// The line as written, for the comment in the result.
    pub raw: String,
}

/// A line or a block, variables replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Line {
        loc: Loc,
        text: String,
    },
    Block {
        loc: Loc,
        header: String,
        items: Vec<Item>,
    },
}

impl Item {
    pub fn loc(&self) -> &Loc {
        match self {
            Self::Line { loc, .. } | Self::Block { loc, .. } => loc,
        }
    }
}

/// What reading the source gives.
#[derive(Debug, Default)]
pub struct Source {
    pub items: Vec<Item>,
    /// `set $name value`, in the order they came.
    pub vars: BTreeMap<String, String>,
    /// The name of the variable holding the modifier, raw: `Mod4`.
    pub mod_var: Option<String>,
    /// Files read, the first the main one.
    pub files: Vec<PathBuf>,
}

/// The first word and the rest; quotes group a word and are removed.
pub fn split_word(text: &str) -> (String, &str) {
    let text = text.trim_start();
    let mut chars = text.char_indices();
    let Some((_, first)) = chars.next() else {
        return (String::new(), "");
    };
    if first == '"' || first == '\'' {
        let mut word = String::new();
        let mut escaped = false;
        for (i, c) in chars {
            if escaped {
                word.push(c);
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == first {
                return (word, text.get(i + c.len_utf8()..).unwrap_or_default());
            } else {
                word.push(c);
            }
        }
        return (word, "");
    }
    match text.find(char::is_whitespace) {
        Some(i) => (
            text.get(..i).unwrap_or_default().to_owned(),
            text.get(i..).unwrap_or_default(),
        ),
        None => (text.to_owned(), ""),
    }
}

/// All the words of `text`.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        let (w, r) = split_word(rest);
        if w.is_empty() && r.trim().is_empty() {
            break;
        }
        out.push(w);
        rest = r;
    }
    out
}

struct Reader<'a> {
    env: &'a Env,
    vars: BTreeMap<String, String>,
    /// Variable names, longest first, for replacing.
    order: Vec<String>,
    stack: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

/// Reads `path` and what it includes.
pub fn read(env: &Env, path: &Path) -> Result<Source> {
    let mut r = Reader {
        env,
        vars: BTreeMap::new(),
        order: Vec::new(),
        stack: Vec::new(),
        files: Vec::new(),
    };
    let mut flat = Vec::new();
    r.file(path, &mut flat)?;
    let items = nest(flat)?;
    let mod_var = r.vars.get("$mod").cloned();
    Ok(Source {
        items,
        vars: r.vars,
        mod_var,
        files: r.files,
    })
}

/// A logical line: text, or an opening or closing brace.
enum Flat {
    Text(Loc, String),
    Open(Loc, String),
    Close(Loc),
}

impl Reader<'_> {
    fn file(&mut self, path: &Path, out: &mut Vec<Flat>) -> Result<()> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        if self.stack.contains(&canonical) {
            return Err(ToolError::new(format!(
                "{} includes itself (through {})",
                path.display(),
                self.stack
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(" → ")
            )));
        }
        let text = std::fs::read_to_string(path).map_err(|e| ToolError::io("read", path, &e))?;
        self.stack.push(canonical.clone());
        if !self.files.contains(&canonical) {
            self.files.push(canonical);
        }
        let mut lines = text.lines().enumerate().peekable();
        while let Some((i, first)) = lines.next() {
            let mut raw = first.to_owned();
            // Joined at a trailing `\`.
            while raw.ends_with('\\') {
                raw.pop();
                match lines.next() {
                    Some((_, next)) => raw.push_str(next),
                    None => break,
                }
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let loc = Loc {
                file: path.to_owned(),
                line: i + 1,
                raw: trimmed.to_owned(),
            };
            let (first_word, rest) = split_word(trimmed);
            match first_word.as_str() {
                "set" => {
                    let (name, value) = split_word(rest);
                    let value = self.replace(value.trim());
                    self.set(name, unquote(&value));
                    continue;
                }
                "set_from_resource" => {
                    let (name, rest) = split_word(rest);
                    let (_key, fallback) = split_word(rest);
                    let value = self.replace(fallback.trim());
                    self.set(name, unquote(&value));
                    continue;
                }
                "include" => {
                    let pattern = self.replace(rest.trim());
                    let pattern = unquote(&pattern);
                    let base = path.parent().unwrap_or_else(|| Path::new("."));
                    for p in expand_include(self.env, base, &pattern) {
                        self.file(&p, out)?;
                    }
                    continue;
                }
                _ => {}
            }
            let text = self.replace(trimmed);
            if text == "}" {
                out.push(Flat::Close(loc));
            } else if let Some(header) = text.strip_suffix('{') {
                out.push(Flat::Open(loc, header.trim().to_owned()));
            } else {
                out.push(Flat::Text(loc, text));
            }
        }
        self.stack.pop();
        Ok(())
    }

    fn set(&mut self, name: String, value: String) {
        if !self.order.contains(&name) {
            self.order.push(name.clone());
            self.order.sort_by_key(|n| std::cmp::Reverse(n.len()));
        }
        self.vars.insert(name, value);
    }

    /// `$name` replaced everywhere, longest names first, as i3 does.
    fn replace(&self, text: &str) -> String {
        let mut out = text.to_owned();
        if !out.contains('$') {
            return out;
        }
        for name in &self.order {
            if let Some(v) = self.vars.get(name) {
                out = out.replace(name.as_str(), v);
            }
        }
        out
    }
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    for q in ['"', '\''] {
        if let Some(inner) = s.strip_prefix(q).and_then(|x| x.strip_suffix(q)) {
            return inner.to_owned();
        }
    }
    s.to_owned()
}

/// The files an `include` pattern names, sorted, relative to `base`.
fn expand_include(env: &Env, base: &Path, pattern: &str) -> Vec<PathBuf> {
    let p = if pattern.starts_with('~') {
        env.expand(pattern)
    } else if pattern.starts_with('/') {
        PathBuf::from(pattern)
    } else {
        base.join(pattern)
    };
    let mut found = vec![PathBuf::from("/")];
    for comp in p.components().skip(1) {
        let name = comp.as_os_str().to_string_lossy().into_owned();
        let mut next = Vec::new();
        for dir in &found {
            if name.contains('*') || name.contains('?') {
                let Ok(rd) = std::fs::read_dir(dir) else {
                    continue;
                };
                let mut matches: Vec<PathBuf> = rd
                    .flatten()
                    .filter(|e| {
                        let n = e.file_name().to_string_lossy().into_owned();
                        !n.starts_with('.') && crate::files::glob(&name.replace('?', "*"), &n)
                    })
                    .map(|e| e.path())
                    .collect();
                matches.sort();
                next.extend(matches);
            } else {
                next.push(dir.join(&name));
            }
        }
        found = next;
    }
    found.into_iter().filter(|p| p.is_file()).collect()
}

/// Braces to blocks.
fn nest(flat: Vec<Flat>) -> Result<Vec<Item>> {
    let mut stack: Vec<(Loc, String, Vec<Item>)> = Vec::new();
    let mut top = Vec::new();
    for f in flat {
        match f {
            Flat::Text(loc, text) => match stack.last_mut() {
                Some((_, _, items)) => items.push(Item::Line { loc, text }),
                None => top.push(Item::Line { loc, text }),
            },
            Flat::Open(loc, header) => stack.push((loc, header, Vec::new())),
            Flat::Close(loc) => {
                let Some((bloc, header, items)) = stack.pop() else {
                    return Err(ToolError::new(format!(
                        "{}:{}: a `}}` without its `{{`",
                        loc.file.display(),
                        loc.line
                    )));
                };
                let block = Item::Block {
                    loc: bloc,
                    header,
                    items,
                };
                match stack.last_mut() {
                    Some((_, _, items)) => items.push(block),
                    None => top.push(block),
                }
            }
        }
    }
    if let Some((loc, header, _)) = stack.pop() {
        return Err(ToolError::new(format!(
            "{}:{}: `{header} {{` has no closing `}}`",
            loc.file.display(),
            loc.line
        )));
    }
    Ok(top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_quotes() {
        assert_eq!(
            words("mode \"resize this\" {"),
            ["mode", "resize this", "{"]
        );
        assert_eq!(split_word("  exec foo bar").0, "exec");
        assert_eq!(words("a 'b c' \"d\\\"e\""), ["a", "b c", "d\"e"]);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ri3-tool-lexer-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn variables_includes_blocks_and_joined_lines() {
        let d = temp("read");
        std::fs::create_dir_all(d.join("config.d")).unwrap();
        std::fs::write(
            d.join("config"),
            "set $mod Mod4\nset $m $mod\n# comment\nbindsym $m+Return \\\n  exec foot\n\
             include config.d/*\nmode \"resize\" {\n  bindsym h resize shrink\n}\n",
        )
        .unwrap();
        std::fs::write(d.join("config.d/50-x"), "exec_always x\n").unwrap();
        let env = Env::for_test(&d, "h");
        let src = read(&env, &d.join("config")).unwrap();
        assert_eq!(src.mod_var.as_deref(), Some("Mod4"));
        assert_eq!(src.files.len(), 2);
        let Item::Line { text, loc } = &src.items[0] else {
            panic!()
        };
        assert_eq!(text, "bindsym Mod4+Return   exec foot");
        assert_eq!(loc.line, 4);
        let Item::Line { text, .. } = &src.items[1] else {
            panic!()
        };
        assert_eq!(text, "exec_always x");
        let Item::Block { header, items, .. } = &src.items[2] else {
            panic!()
        };
        assert_eq!(header, "mode \"resize\"");
        assert_eq!(items.len(), 1);
    }

    #[test]
    fn an_include_loop_is_an_error() {
        let d = temp("loop");
        std::fs::write(d.join("a"), "include b\n").unwrap();
        std::fs::write(d.join("b"), "include a\n").unwrap();
        let env = Env::for_test(&d, "h");
        let e = read(&env, &d.join("a")).unwrap_err();
        assert!(e.message.contains("includes itself"), "{e}");
    }

    #[test]
    fn unbalanced_braces_are_errors() {
        let d = temp("braces");
        std::fs::write(d.join("a"), "bar {\n").unwrap();
        let env = Env::for_test(&d, "h");
        assert!(read(&env, &d.join("a")).is_err());
        std::fs::write(d.join("a"), "}\n").unwrap();
        assert!(read(&env, &d.join("a")).is_err());
    }
}
