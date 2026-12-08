//! i3 and sway entries to `ri3` config and host file entries. See
//! `spec/tool.md`, "import", the mapping table.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ri3_core::config::Config;
use ri3_core::keys::{KeyCombo, Modifiers};

use super::lexer::{Item, Loc, Source, split_word, words};
use crate::cli::Source as Wm;

/// What became of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fate {
    /// Copied as it is.
    Converted,
    /// Known spelling rewritten.
    Rewritten,
    /// Written commented out, with the reason.
    CommentedOut,
    /// Left out, with the reason.
    Dropped,
}

/// One entry not converted as it is, for the report.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Note {
    pub file: String,
    pub line: usize,
    pub what: String,
    pub why: String,
    pub fate: Fate,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Report {
    pub converted: usize,
    pub rewritten: usize,
    pub commented_out: usize,
    pub dropped: usize,
    pub notes: Vec<Note>,
}

/// A value with the source line it came from.
#[derive(Clone, Debug)]
struct Entry {
    key: String,
    /// TOML, ready to write; `None` writes the key commented out.
    value: Option<String>,
    comment: String,
    /// Why it is commented out.
    why: Option<String>,
}

/// A TOML table being built: its entries in order.
#[derive(Clone, Debug, Default)]
struct Table {
    entries: Vec<Entry>,
}

impl Table {
    fn set(&mut self, key: &str, value: String, comment: String) {
        self.entries.retain(|e| e.key != key || e.value.is_none());
        self.entries.push(Entry {
            key: key.to_owned(),
            value: Some(value),
            comment,
            why: None,
        });
    }

    fn comment_out(&mut self, key: &str, value: String, comment: String, why: String) {
        self.entries.push(Entry {
            key: key.to_owned(),
            value: Some(value),
            comment,
            why: Some(why),
        });
    }
}

/// The result: two files' tables, by header, and the report.
#[derive(Default)]
pub struct Out {
    config: BTreeMap<String, Table>,
    config_order: Vec<String>,
    host: BTreeMap<String, Table>,
    host_order: Vec<String>,
    startup: Vec<(String, String, bool)>,
    /// `[[window]]` rules: the comment and the keys with TOML values.
    rules: Vec<(String, Vec<(String, String)>)>,
    pub report: Report,
}

/// A TOML string.
pub fn q(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

/// A TOML key, quoted when needed.
pub fn key(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        s.to_owned()
    } else {
        q(s)
    }
}

impl Out {
    fn table(&mut self, host: bool, header: &str) -> &mut Table {
        let (map, order) = if host {
            (&mut self.host, &mut self.host_order)
        } else {
            (&mut self.config, &mut self.config_order)
        };
        if !map.contains_key(header) {
            order.push(header.to_owned());
        }
        map.entry(header.to_owned()).or_default()
    }

    fn note(&mut self, loc: &Loc, what: &str, why: &str, fate: Fate) {
        match fate {
            Fate::Converted => self.report.converted += 1,
            Fate::Rewritten => self.report.rewritten += 1,
            Fate::CommentedOut => self.report.commented_out += 1,
            Fate::Dropped => self.report.dropped += 1,
        }
        if matches!(fate, Fate::CommentedOut | Fate::Dropped) {
            self.report.notes.push(Note {
                file: loc.file.display().to_string(),
                line: loc.line,
                what: what.to_owned(),
                why: why.to_owned(),
                fate,
            });
        }
    }

    fn ok(&mut self, rewritten: bool) {
        if rewritten {
            self.report.rewritten += 1;
        } else {
            self.report.converted += 1;
        }
    }

    /// The text of one file.
    fn render(
        map: &BTreeMap<String, Table>,
        order: &[String],
        startup: &[(String, String, bool)],
        rules: &[(String, Vec<(String, String)>)],
    ) -> String {
        let mut o = String::new();
        for header in order {
            let Some(t) = map.get(header) else { continue };
            if t.entries.is_empty() {
                continue;
            }
            let _ = writeln!(o, "\n[{header}]");
            for e in &t.entries {
                if !e.comment.is_empty() {
                    let _ = writeln!(o, "# {}", e.comment);
                }
                match (&e.value, &e.why) {
                    (Some(v), None) => {
                        let _ = writeln!(o, "{} = {v}", key(&e.key));
                    }
                    (Some(v), Some(why)) => {
                        let _ = writeln!(o, "# not converted: {why}");
                        let _ = writeln!(o, "# {} = {v}", key(&e.key));
                    }
                    (None, _) => {}
                }
            }
        }
        for (comment, keys) in rules {
            let _ = writeln!(o, "\n# {comment}\n[[window]]");
            for (k, v) in keys {
                let _ = writeln!(o, "{} = {v}", key(k));
            }
        }
        for (comment, command, on_reload) in startup {
            let _ = writeln!(o, "\n# {comment}\n[[startup]]\ncommand = {}", q(command));
            if *on_reload {
                let _ = writeln!(o, "on-reload = true");
            }
        }
        o
    }
}

/// `i3:42 bindsym …`, the comment above an entry.
fn origin(wm: Wm, loc: &Loc, main: &std::path::Path) -> String {
    let file = if loc.file == main {
        wm.name().to_owned()
    } else {
        loc.file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| wm.name().to_owned())
    };
    format!("{file}:{} {}", loc.line, loc.raw)
}

/// The modifier `$mod` stands for, as `ri3` names it.
fn ri3_mod(raw: &str) -> Option<&'static str> {
    match raw {
        "Mod4" | "Super" => Some("Super"),
        "Mod1" | "Alt" => Some("Alt"),
        "Control" | "Ctrl" => Some("Ctrl"),
        "Shift" => Some("Shift"),
        _ => None,
    }
}

/// A key combination in `ri3`'s spelling: `$mod`'s modifier as `Mod`.
fn combo(text: &str, mod_raw: Option<&str>) -> Result<String, String> {
    let mut parts = Vec::new();
    for p in text.split('+') {
        let p = p.trim();
        let renamed = if Some(p) == mod_raw {
            "Mod".to_owned()
        } else {
            match p {
                "Mod4" => "Super".into(),
                "Mod1" => "Alt".into(),
                "Control" | "Ctrl" => "Ctrl".into(),
                "Mod2" | "Mod3" | "Mod5" | "Lock" => {
                    return Err(format!("the modifier `{p}` has no ri3 name"));
                }
                other => other.to_owned(),
            }
        };
        parts.push(renamed);
    }
    Ok(parts.join("+"))
}

/// Mode names: `ri3`'s `mode` takes one word.
pub fn mode_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_owned();
    if out.is_empty() { "mode".into() } else { out }
}

/// A command in `ri3`'s spelling: `Ok((text, rewritten))`, or why not.
pub fn command(text: &str) -> Result<(String, bool), String> {
    let text = text.trim();
    if text.starts_with('[') {
        return Err(
            "criteria such as [class=…] only convert in for_window and assign rules".into(),
        );
    }
    let parts = split_commands(text);
    let mut out = Vec::new();
    let mut rewritten = parts.len() > 1 && text.contains(',');
    for p in parts {
        let (c, r) = one_command(p.trim())?;
        rewritten |= r;
        out.push(c);
    }
    let joined = out.join("; ");
    ri3_core::command::parse(&joined).map_err(|e| format!("ri3 has no such command: {e}"))?;
    Ok((joined, rewritten))
}

/// Splits at `;` and `,` outside quotes.
fn split_commands(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut quote: Option<char> = None;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, ';' | ',') => {
                out.push(text.get(start..i).unwrap_or_default());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(text.get(start..).unwrap_or_default());
    out.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

fn one_command(text: &str) -> Result<(String, bool), String> {
    let w: Vec<String> = words(text);
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let s = |v: &[&str]| v.join(" ");
    let out = match w.as_slice() {
        ["exec", rest @ ..] => {
            let mut rest: Vec<&str> = rest.to_vec();
            let mut rewritten = false;
            if rest.first() == Some(&"--no-startup-id") {
                rest.remove(0);
                rewritten = true;
            }
            let prog = text
                .trim_start()
                .strip_prefix("exec")
                .unwrap_or_default()
                .trim()
                .trim_start_matches("--no-startup-id")
                .trim();
            let prog = prog
                .strip_prefix('"')
                .and_then(|p| p.strip_suffix('"'))
                .unwrap_or(prog);
            let plain: Vec<&str> = prog.split_whitespace().collect();
            if matches!(plain.as_slice(), ["i3-msg" | "swaymsg", "exit"]) {
                return Ok(("exit".into(), true));
            }
            let mut prog = prog.to_owned();
            for msg in ["i3-msg", "swaymsg"] {
                if prog.contains(msg) {
                    prog = prog.replace(msg, "ri3msg");
                    rewritten = true;
                }
            }
            if prog.is_empty() {
                return Err("exec needs a program".into());
            }
            (format!("exec {prog}"), rewritten)
        }
        ["workspace", "number", n, ..] => (format!("workspace {}", leading_number(n)?), true),
        ["workspace", rest @ ..] if named_workspace(rest).is_some() => {
            let (n, _) = named_workspace(rest).ok_or("not a named workspace")?;
            (format!("workspace {n}"), true)
        }
        ["move", "container" | "window", "to", "workspace", rest @ ..]
            if named_workspace(rest).is_some() =>
        {
            let (n, _) = named_workspace(rest).ok_or("not a named workspace")?;
            (format!("move container to workspace {n}"), true)
        }
        [
            "move",
            "container" | "window",
            "to",
            "workspace",
            "number",
            n,
            rest @ ..,
        ] => (
            format!(
                "move container to workspace {}{}",
                leading_number(n)?,
                tail(rest)
            ),
            true,
        ),
        ["move", "to", "workspace", "number", n, rest @ ..] => (
            format!(
                "move container to workspace {}{}",
                leading_number(n)?,
                tail(rest)
            ),
            true,
        ),
        ["move", "to", "workspace", rest @ ..] => match named_workspace(rest) {
            Some((n, _)) => (format!("move container to workspace {n}"), true),
            None => (format!("move container to workspace {}", s(rest)), true),
        },
        ["restart"] => ("reload".into(), true),
        ["focus", "mode_toggle"] => ("focus mode toggle".into(), true),
        ["layout", "toggle", "split"] => ("layout toggle split".into(), false),
        ["layout", "toggle", ..] => return Err("ri3 has only `layout toggle split`".into()),
        ["layout", "default"] => ("layout splith".into(), true),
        ["split", "toggle"] => return Err("ri3 has no `split toggle`".into()),
        ["mode", name] => (
            format!("mode {}", mode_name(name)),
            *name != mode_name(name),
        ),
        ["fullscreen"] => ("fullscreen toggle".into(), true),
        ["fullscreen", "enable" | "disable" | "toggle"] => {
            ("fullscreen toggle".into(), w.get(1) != Some(&"toggle"))
        }
        ["floating", "on"] => ("floating enable".into(), true),
        ["floating", "off"] => ("floating disable".into(), true),
        _ => (text.to_owned(), false),
    };
    Ok(out)
}

fn tail(rest: &[&str]) -> String {
    if rest.is_empty() {
        String::new()
    } else {
        format!(" {}", rest.join(" "))
    }
}

/// `3`, or the number in front of a named workspace such as `3: web`.
fn leading_number(n: &str) -> Result<String, String> {
    let digits: String = n.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        Err(format!(
            "workspace `{n}` has no number; ri3's workspaces are 1 to 10"
        ))
    } else {
        Ok(digits)
    }
}

/// A named workspace, `2: web` or `2 web`, as its number and name:
/// the number 1 to 10, then `:` or a space, then the name. A bare
/// number is not named.
pub fn named_workspace(words: &[&str]) -> Option<(u8, String)> {
    let text = words.join(" ");
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    let n = digits.parse::<u8>().ok().filter(|n| (1..=10).contains(n))?;
    let rest = text.get(digits.len()..)?;
    if !(rest.starts_with(':') || rest.starts_with(' ')) {
        return None;
    }
    let name = rest.trim_start_matches(':').trim();
    (!name.is_empty()).then(|| (n, name.to_owned()))
}

/// A workspace name split into an icon, a leading character that is no
/// letter, digit or ASCII sign (such as a Nerd Font glyph), and the rest.
pub fn icon_and_name(name: &str) -> (String, String) {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if !c.is_alphanumeric() && !c.is_ascii() => {
            (c.to_string(), chars.as_str().trim().to_owned())
        }
        _ => (String::new(), name.trim().to_owned()),
    }
}

/// Named workspaces in the commands of every line: `workspace 2: web`,
/// `move container to workspace number 2: web`, `workspace 2: web
/// output …`. The first name of a number wins.
fn workspace_names(items: &[Item], names: &mut BTreeMap<u8, (String, Loc)>) {
    for item in items {
        match item {
            Item::Block { items, .. } => workspace_names(items, names),
            Item::Line { loc, text } => {
                for cmd in split_commands(text) {
                    let w = words(cmd);
                    let Some(at) = w.iter().position(|x| x == "workspace") else {
                        continue;
                    };
                    let mut rest: Vec<&str> = w.iter().skip(at + 1).map(String::as_str).collect();
                    if rest.first() == Some(&"number") {
                        rest.remove(0);
                    }
                    if let Some(end) = rest.iter().position(|x| *x == "output") {
                        rest.truncate(end);
                    }
                    if let Some((n, name)) = named_workspace(&rest) {
                        names.entry(n).or_insert_with(|| (name, loc.clone()));
                    }
                }
            }
        }
    }
}

/// The import of one source.
pub fn map(src: &Source, wm: Wm, main: &std::path::Path) -> Out {
    let mut out = Out::default();
    let mod_raw = src.mod_var.as_deref();
    if let Some(m) = mod_raw {
        match ri3_mod(m) {
            Some(r) => {
                let loc_comment = format!("set $mod {m}");
                out.table(false, "keys").set("mod", q(r), loc_comment);
                out.ok(r != m);
            }
            None => {
                let loc = Loc {
                    file: main.to_owned(),
                    line: 0,
                    raw: format!("set $mod {m}"),
                };
                out.note(
                    &loc,
                    "set $mod",
                    &format!("`{m}` has no ri3 name; Mod stays Super"),
                    Fate::Dropped,
                );
            }
        }
    }
    let mut names = BTreeMap::new();
    workspace_names(&src.items, &mut names);
    for (n, (full, loc)) in names {
        let (icon, name) = icon_and_name(&full);
        let mut comment = Some(format!("{} (\"{n}: {full}\")", origin(wm, &loc, main)));
        let t = out.table(false, &format!("workspace.{n}"));
        if !name.is_empty() {
            t.set("name", q(&name), comment.take().unwrap_or_default());
        }
        if !icon.is_empty() {
            t.set("icon", q(&icon), comment.take().unwrap_or_default());
        }
        out.ok(true);
    }
    let mut seen: BTreeMap<KeyCombo, (String, Loc)> = BTreeMap::new();
    for item in &src.items {
        top(&mut out, item, wm, main, mod_raw, &mut seen);
    }
    out
}

fn top(
    out: &mut Out,
    item: &Item,
    wm: Wm,
    main: &std::path::Path,
    mod_raw: Option<&str>,
    seen: &mut BTreeMap<KeyCombo, (String, Loc)>,
) {
    let loc = item.loc().clone();
    let comment = origin(wm, &loc, main);
    match item {
        Item::Block { header, items, .. } => {
            let (first, rest) = split_word(header);
            match first.as_str() {
                "mode" => {
                    let w = words(rest);
                    let name = w
                        .iter()
                        .rfind(|x| !x.starts_with("--"))
                        .cloned()
                        .unwrap_or_default();
                    let table = format!("keys.modes.{}", key(&mode_name(&name)));
                    out.ok(name != mode_name(&name));
                    for i in items {
                        match i {
                            Item::Line { loc, text } => {
                                bind(out, &table, loc, text, wm, main, mod_raw, None);
                            }
                            Item::Block { loc, .. } => {
                                out.note(loc, "a block in a mode", "not supported", Fate::Dropped);
                            }
                        }
                    }
                }
                "bar" => {
                    let status = find_status(items);
                    let why = match status {
                        Some(s) => format!(
                            "ri3 has its own bar; the status_command `{s}` may go in a `command` block of [bar] later"
                        ),
                        None => "ri3 has its own bar".into(),
                    };
                    out.note(&loc, "bar { … }", &why, Fate::Dropped);
                }
                "input" => {
                    let (id, _) = split_word(rest);
                    for i in items {
                        if let Item::Line { loc, text } = i {
                            input(out, &id, loc, text, wm, main);
                        }
                    }
                }
                "output" => {
                    let (name, _) = split_word(rest);
                    for i in items {
                        if let Item::Line { loc, text } = i {
                            output(out, &name, loc, text, wm, main);
                        }
                    }
                }
                other => out.note(
                    &loc,
                    &format!("{other} {{ … }}"),
                    "ri3 has no such setting",
                    Fate::Dropped,
                ),
            }
        }
        Item::Line { text, .. } => {
            let (first, rest) = split_word(text);
            match first.as_str() {
                "bindsym" => {
                    bind(
                        out,
                        "keys.bindings",
                        &loc,
                        text,
                        wm,
                        main,
                        mod_raw,
                        Some(seen),
                    );
                }
                "bindcode" => out.note(
                    &loc,
                    "bindcode",
                    "key codes are not looked up; write it as bindsym with the key's name",
                    Fate::Dropped,
                ),
                "exec" | "exec_always" => {
                    let always = first == "exec_always";
                    let as_exec = format!("exec {rest}");
                    match command(&as_exec) {
                        Ok((cmd, rewritten)) => {
                            let prog = cmd.strip_prefix("exec ").unwrap_or(&cmd).to_owned();
                            out.startup.push((comment, prog, always));
                            out.ok(rewritten || always || rest.contains("--no-startup-id"));
                        }
                        Err(why) => out.note(&loc, &first, &why, Fate::Dropped),
                    }
                }
                "workspace" => workspace(out, &loc, rest, comment),
                "focus_wrapping" => {
                    let (v, _) = split_word(rest);
                    let wrap = !matches!(v.as_str(), "no" | "false" | "off" | "disable");
                    out.table(false, "focus")
                        .set("wrap", wrap.to_string(), comment);
                    out.ok(true);
                }
                "font" => {
                    let font = rest.trim();
                    match font.strip_prefix("pango:").map(pango_font) {
                        Some(Some(f)) => {
                            out.table(false, "theme").set("font", q(&f), comment);
                            out.ok(true);
                        }
                        _ => out.note(
                            &loc,
                            "font",
                            "only pango: fonts with a size convert",
                            Fate::Dropped,
                        ),
                    }
                }
                c if c.starts_with("client.") => client(out, &loc, c, rest, comment),
                "default_border" | "new_window" | "default_floating_border" | "new_float" => {
                    let floating =
                        matches!(first.as_str(), "default_floating_border" | "new_float");
                    let w = words(rest);
                    let width = w
                        .get(1)
                        .and_then(|n| n.trim_end_matches("px").parse::<u32>().ok());
                    match w.first().map(String::as_str) {
                        Some(style @ ("normal" | "pixel" | "none")) => {
                            let key = if floating {
                                "floating-border"
                            } else {
                                "border"
                            };
                            out.table(false, "windows")
                                .set(key, q(style), comment.clone());
                            // One width for all windows: the tiled one, or
                            // the floating one when no other is set.
                            let windows = out.table(false, "theme.windows");
                            let has_width = windows.entries.iter().any(|e| e.key == "border-width");
                            if let Some(n) = width
                                && (!floating || !has_width)
                            {
                                windows.set("border-width", n.to_string(), comment);
                            }
                            out.ok(true);
                        }
                        _ => out.note(
                            &loc,
                            &first,
                            "only normal, pixel or none converts",
                            Fate::Dropped,
                        ),
                    }
                }
                "hide_edge_borders" => {
                    let (v, _) = split_word(rest);
                    let converted = match v.as_str() {
                        "none" | "smart" | "both" => Some((v.clone(), false)),
                        "vertical" | "horizontal" | "smart_no_gaps" => {
                            Some(("smart".to_owned(), true))
                        }
                        _ => None,
                    };
                    match converted {
                        Some((value, rewritten)) => {
                            out.table(false, "windows").set(
                                "hide-edge-borders",
                                q(&value),
                                comment,
                            );
                            out.ok(rewritten);
                        }
                        None => out.note(&loc, &first, "the value does not convert", Fate::Dropped),
                    }
                }
                "input" if wm == Wm::Sway => {
                    let (id, setting) = split_word(rest);
                    input(out, &id, &loc, setting, wm, main);
                }
                "output" if wm == Wm::Sway => {
                    let (name, setting) = split_word(rest);
                    output(out, &name, &loc, setting, wm, main);
                }
                "for_window" | "assign" => match rule(&first, rest) {
                    Ok(keys) => {
                        out.rules.push((comment, keys));
                        out.ok(true);
                    }
                    Err(why) => out.note(&loc, &first, &why, Fate::Dropped),
                },
                "no_focus" => {
                    out.note(&loc, &first, "ri3 rules have no no_focus", Fate::Dropped);
                }
                other => {
                    let why = match other {
                        "gaps" | "smart_gaps" | "smart_borders" => {
                            "ri3 has no gaps or smart borders"
                        }
                        "floating_modifier" => "ri3 moves floating windows with the keyboard only",
                        "seat" => "ri3 has no seat settings",
                        "swaybg_command" | "swaynag_command" => "ri3 has no such program setting",
                        _ => "ri3 has no such setting",
                    };
                    out.note(&loc, other, why, Fate::Dropped);
                }
            }
        }
    }
}

/// A workspace number 1 to 10 from the words of a `move … to workspace`
/// or `assign … workspace`, the filler words left out.
fn workspace_of(words: &[String]) -> Option<String> {
    let n: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| {
            !matches!(
                *w,
                "move" | "container" | "window" | "to" | "workspace" | "number" | "→"
            )
        })
        .collect();
    match n.as_slice() {
        [n] if n.parse::<u8>().is_ok_and(|n| (1..=10).contains(&n)) => Some((*n).to_owned()),
        _ => None,
    }
}

/// A `for_window [criteria] commands` or `assign [criteria] workspace`
/// line as the keys of a `[[window]]` rule, with TOML values.
fn rule(directive: &str, rest: &str) -> Result<Vec<(String, String)>, String> {
    let (mut keys, after) = criteria(rest.trim())?;
    if directive == "assign" {
        let n = workspace_of(&words(after)).ok_or("only assign to workspaces 1 to 10 converts")?;
        keys.push(("workspace".into(), n));
        return Ok(keys);
    }
    for part in split_commands(after) {
        let w = words(part);
        match w.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["floating", "enable"] => keys.push(("floating".into(), "true".into())),
            ["floating", "disable"] => keys.push(("floating".into(), "false".into())),
            ["border", style @ ("normal" | "pixel" | "none"), ..] => {
                keys.push(("border".into(), q(style)));
            }
            ["move", ..] => {
                let n = workspace_of(&w)
                    .ok_or_else(|| format!("`{}` does not convert", part.trim()))?;
                keys.push(("workspace".into(), n));
            }
            [] => {}
            _ => {
                return Err(format!(
                    "`{}` does not convert; rules take floating, border and move to workspace",
                    part.trim()
                ));
            }
        }
    }
    Ok(keys)
}

/// The match keys of `[app_id="x" title="y"] rest`, and `rest`.
type Criteria<'a> = (Vec<(String, String)>, &'a str);

fn criteria(text: &str) -> Result<Criteria<'_>, String> {
    let needs = || "needs criteria such as [app_id=\"…\"]".to_owned();
    let inner = text.strip_prefix('[').ok_or_else(needs)?;
    let mut quote = false;
    let end = inner
        .char_indices()
        .find(|&(_, c)| {
            if c == '"' {
                quote = !quote;
            }
            c == ']' && !quote
        })
        .map(|(i, _)| i)
        .ok_or("criteria without a closing ]")?;
    let list = inner.get(..end).unwrap_or_default();
    let after = inner.get(end + 1..).unwrap_or_default();
    let mut keys = Vec::new();
    for item in words(list) {
        let (k, v) = item
            .split_once('=')
            .ok_or_else(|| format!("criterion `{item}` does not convert"))?;
        let v = v.trim_matches('"');
        let key = match k {
            "app_id" => "app-id",
            "title" | "class" | "instance" => k,
            _ => return Err(format!("criterion `{k}` does not convert")),
        };
        ri3_core::rules::Pattern::new(v)?;
        keys.push((key.to_owned(), q(v)));
    }
    if keys.is_empty() {
        return Err(needs());
    }
    Ok((keys, after))
}

/// `status_command` in a `bar { … }`.
fn find_status(items: &[Item]) -> Option<String> {
    items.iter().find_map(|i| match i {
        Item::Line { text, .. } => text
            .strip_prefix("status_command")
            .map(|s| s.trim().to_owned()),
        Item::Block { .. } => None,
    })
}

/// `pango:DejaVu Sans Mono 8` → `DejaVu Sans Mono 8`; the first family.
fn pango_font(spec: &str) -> Option<String> {
    let spec = spec.trim();
    let (families, size) = spec.rsplit_once(' ')?;
    let size: f32 = size.trim_end_matches("px").parse().ok()?;
    let family = families.split(',').next()?.trim();
    // Styles such as `Bold` stay out: ri3 takes a family and a size.
    let family = family
        .trim_end_matches(" Bold")
        .trim_end_matches(" Italic")
        .trim();
    (!family.is_empty()).then(|| format!("{family} {size}"))
}

#[allow(clippy::too_many_arguments)]
fn bind(
    out: &mut Out,
    table: &str,
    loc: &Loc,
    text: &str,
    wm: Wm,
    main: &std::path::Path,
    mod_raw: Option<&str>,
    seen: Option<&mut BTreeMap<KeyCombo, (String, Loc)>>,
) {
    let comment = origin(wm, loc, main);
    let (first, mut rest) = split_word(text);
    if first == "bindcode" {
        out.note(
            loc,
            "bindcode",
            "key codes are not looked up; write it as bindsym",
            Fate::Dropped,
        );
        return;
    }
    if first != "bindsym" {
        out.note(
            loc,
            &first,
            "only key bindings belong in a mode",
            Fate::Dropped,
        );
        return;
    }
    let mut flags = Vec::new();
    let keys = loop {
        let (w, r) = split_word(rest);
        rest = r;
        if w.starts_with("--") {
            flags.push(w);
        } else {
            break w;
        }
    };
    let cmd_text = rest.trim();
    let combo_text = match combo(&keys, mod_raw) {
        Ok(c) => c,
        Err(why) => {
            out.note(loc, &format!("bindsym {keys}"), &why, Fate::Dropped);
            return;
        }
    };
    // `Mod` stands for the config's `mod`.
    let modifier = mod_raw
        .and_then(ri3_mod)
        .and_then(Modifiers::parse_one)
        .unwrap_or(Modifiers::SUPER);
    let Ok(parsed) = KeyCombo::parse(&combo_text, modifier) else {
        out.note(
            loc,
            &format!("bindsym {keys}"),
            "ri3 cannot read these keys",
            Fate::Dropped,
        );
        return;
    };
    let mut flag_note = String::new();
    if !flags.is_empty() {
        flag_note = format!(" ({} dropped)", flags.join(" "));
    }
    let comment = format!("{comment}{flag_note}");
    if let Some(seen) = seen {
        if let Some((_, old)) = seen.get(&parsed) {
            let old = old.clone();
            out.note(
                &old,
                "bindsym",
                "the same keys are bound again later; the later one is kept",
                Fate::Dropped,
            );
            if let Some(t) = out.config.get_mut(table) {
                t.entries
                    .retain(|e| KeyCombo::parse(&e.key, modifier).ok().as_ref() != Some(&parsed));
            }
        }
        seen.insert(parsed, (combo_text.clone(), loc.clone()));
    }
    match command(cmd_text) {
        Ok((cmd, rewritten)) => {
            out.table(false, table).set(&combo_text, q(&cmd), comment);
            out.ok(rewritten || !flags.is_empty() || combo_text != keys);
        }
        Err(why) => {
            out.table(false, table)
                .comment_out(&combo_text, q(cmd_text), comment, why.clone());
            out.note(
                loc,
                &format!("bindsym {keys} {cmd_text}"),
                &why,
                Fate::CommentedOut,
            );
        }
    }
}

fn workspace(out: &mut Out, loc: &Loc, rest: &str, comment: String) {
    let w = words(rest);
    let Some(pos) = w.iter().position(|x| x == "output") else {
        out.note(
            loc,
            "workspace",
            "only `workspace <n> output <name>` converts",
            Fate::Dropped,
        );
        return;
    };
    let name = w.get(..pos).map(|n| n.join(" ")).unwrap_or_default();
    let name = name.strip_prefix("number ").unwrap_or(&name);
    let Ok(n) = leading_number(name) else {
        out.note(
            loc,
            "workspace",
            "the workspace has no number",
            Fate::Dropped,
        );
        return;
    };
    let Some(output) = w.get(pos + 1) else {
        out.note(loc, "workspace", "no output named", Fate::Dropped);
        return;
    };
    match n.parse::<u8>() {
        Ok(num) if (1..=10).contains(&num) => {
            let t = out.table(false, "workspace");
            let old = t
                .entries
                .iter()
                .find(|e| e.key == "output")
                .and_then(|e| e.value.clone())
                .unwrap_or_else(|| "{ }".into());
            let inner = old
                .trim_start_matches('{')
                .trim_end_matches('}')
                .trim()
                .to_owned();
            let mut items: Vec<String> = inner
                .split(", ")
                .filter(|s| !s.is_empty() && !s.starts_with(&format!("{num} =")))
                .map(str::to_owned)
                .collect();
            items.push(format!("{num} = {}", q(output)));
            t.set("output", format!("{{ {} }}", items.join(", ")), comment);
            out.ok(w.len() > pos + 2);
        }
        _ => out.note(
            loc,
            "workspace",
            "ri3's workspaces are 1 to 10",
            Fate::Dropped,
        ),
    }
}

fn client(out: &mut Out, loc: &Loc, class: &str, rest: &str, comment: String) {
    let colours: Vec<String> = words(rest).into_iter().map(|c| colour(&c)).collect();
    let get = |i: usize| colours.get(i).cloned();
    let sets: Vec<(&str, Option<String>)> = match class {
        "client.focused" => vec![
            ("focused-border", get(4).or_else(|| get(0))),
            ("focused-title", get(1)),
            ("focused-title-text", get(2)),
        ],
        "client.unfocused" => vec![
            ("unfocused-border", get(4).or_else(|| get(0))),
            ("title", get(1)),
            ("title-text", get(2)),
        ],
        "client.urgent" => vec![("urgent-border", get(4).or_else(|| get(0)))],
        _ => {
            out.note(
                loc,
                class,
                "ri3 has colours for focused, unfocused and urgent windows only",
                Fate::Dropped,
            );
            return;
        }
    };
    let t = out.table(false, "theme.windows");
    let mut first = true;
    for (k, v) in sets {
        if let Some(v) = v {
            t.set(
                k,
                q(&v),
                if first {
                    comment.clone()
                } else {
                    String::new()
                },
            );
            first = false;
        }
    }
    out.ok(true);
}

/// `#rrggbbaa` → `#rrggbb`.
fn colour(c: &str) -> String {
    if c.len() == 9 && c.starts_with('#') {
        c.get(..7).unwrap_or(c).to_owned()
    } else {
        c.to_owned()
    }
}

/// sway's `input <id> <setting> <value>`.
fn input(out: &mut Out, id: &str, loc: &Loc, setting: &str, wm: Wm, main: &std::path::Path) {
    let comment = origin(wm, loc, main);
    let w = words(setting);
    let (Some(name), Some(value)) = (w.first(), w.get(1)) else {
        out.note(loc, "input", "a setting needs a value", Fate::Dropped);
        return;
    };
    let on = |v: &str| matches!(v, "enabled" | "enable" | "yes" | "true" | "on");
    let keyboard_key = match name.as_str() {
        "xkb_layout" => Some(("layout", q(value))),
        "xkb_variant" => Some(("variant", q(value))),
        "xkb_options" => Some(("options", q(value))),
        "repeat_delay" => value
            .parse::<u32>()
            .ok()
            .map(|n| ("repeat-delay", n.to_string())),
        "repeat_rate" => value
            .parse::<u32>()
            .ok()
            .map(|n| ("repeat-rate", n.to_string())),
        "xkb_numlock" => Some(("numlock", on(value).to_string())),
        _ => None,
    };
    if let Some((k, v)) = keyboard_key {
        out.table(false, "keyboard").set(k, v, comment);
        out.ok(true);
        return;
    }
    let value_toml = match name.as_str() {
        "tap" | "natural_scroll" | "drag" | "drag_lock" | "left_handed" | "middle_emulation"
        | "dwt" => Some(on(value).to_string()),
        "events" => Some((value == "enabled").to_string()),
        "accel_profile" if matches!(value.as_str(), "flat" | "adaptive") => Some(q(value)),
        "pointer_accel" | "scroll_factor" => value.parse::<f64>().ok().map(|f| format!("{f:?}")),
        "click_method" => match value.as_str() {
            "button_areas" => Some(q("button-areas")),
            "clickfinger" => Some(q("clickfinger")),
            _ => None,
        },
        "scroll_method" => match value.as_str() {
            "two_finger" => Some(q("two-finger")),
            "edge" => Some(q("edge")),
            "on_button_down" => Some(q("on-button-down")),
            "none" => Some(q("none")),
            _ => None,
        },
        _ => None,
    };
    let ri3_key = match name.as_str() {
        "tap" => "tap",
        "natural_scroll" => "natural-scroll",
        "drag" => "tap-drag",
        "drag_lock" => "tap-drag-lock",
        "left_handed" => "left-handed",
        "middle_emulation" => "middle-emulation",
        "dwt" => "disable-while-typing",
        "events" => "enabled",
        "accel_profile" => "accel-profile",
        "pointer_accel" => "accel-speed",
        "scroll_factor" => "scroll-factor",
        "click_method" => "click-method",
        "scroll_method" => "scroll-method",
        _ => "",
    };
    let Some(v) = value_toml.filter(|_| !ri3_key.is_empty()) else {
        out.note(
            loc,
            &format!("input {name}"),
            "ri3 has no such input setting",
            Fate::Dropped,
        );
        return;
    };
    // `type:…` and `*` are shared; a device belongs to this machine.
    let (host, pattern) = if id == "*" || id.starts_with("type:") {
        (false, id.to_owned())
    } else {
        (true, device_name(id))
    };
    out.table(host, &format!("input.{}", q(&pattern)))
        .set(ri3_key, v, comment);
    out.ok(true);
}

/// sway's `vendor:product:Name_With_Underscores` → `Name With Underscores`.
pub fn device_name(id: &str) -> String {
    let mut parts = id.splitn(3, ':');
    let (a, b, c) = (parts.next(), parts.next(), parts.next());
    let is_num =
        |s: Option<&str>| s.is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()));
    let name = match c {
        Some(name) if is_num(a) && is_num(b) => name,
        _ => id,
    };
    name.replace('_', " ")
}

/// sway's `output <name> <setting> …`, possibly several settings.
fn output(out: &mut Out, name: &str, loc: &Loc, settings: &str, wm: Wm, main: &std::path::Path) {
    let comment = origin(wm, loc, main);
    let w = words(settings);
    let table = format!("output.{}", q(name));
    let mut i = 0;
    let mut any = false;
    while let Some(s) = w.get(i) {
        let arg = |n: usize| w.get(i + n).cloned();
        let (key, value, used): (&str, Option<String>, usize) = match s.as_str() {
            "mode" | "resolution" | "res" => {
                let mut m = arg(1).unwrap_or_default();
                let mut used = 2;
                if m == "--custom" {
                    m = arg(2).unwrap_or_default();
                    used = 3;
                }
                let m = m.trim_end_matches("Hz").to_owned();
                ("mode", Some(q(&m)), used)
            }
            "scale" => (
                "scale",
                arg(1)
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|f| format!("{f:?}")),
                2,
            ),
            "pos" | "position" => {
                let x = arg(1).and_then(|v| v.parse::<i64>().ok());
                let y = arg(2).and_then(|v| v.parse::<i64>().ok());
                ("position", x.zip(y).map(|(x, y)| format!("[{x}, {y}]")), 3)
            }
            "transform" => {
                let t = arg(1).unwrap_or_default();
                let mapped = match t.as_str() {
                    "normal" | "90" | "180" | "270" | "flipped" | "flipped-90" | "flipped-180"
                    | "flipped-270" => Some(q(&t)),
                    _ => None,
                };
                // `clockwise` and `anticlockwise` follow the angle.
                let used = if matches!(arg(2).as_deref(), Some("clockwise" | "anticlockwise")) {
                    3
                } else {
                    2
                };
                ("transform", mapped, used)
            }
            "disable" => ("enabled", Some("false".into()), 1),
            "enable" => ("enabled", Some("true".into()), 1),
            "adaptive_sync" => (
                "adaptive-sync",
                arg(1).map(|v| (v == "on" || v == "enable").to_string()),
                2,
            ),
            "bg" | "background" => {
                out.note(loc, "output bg", "ri3 has no background yet", Fate::Dropped);
                return;
            }
            other => {
                out.note(
                    loc,
                    &format!("output {other}"),
                    "ri3 has no such display setting",
                    Fate::Dropped,
                );
                return;
            }
        };
        match value {
            Some(v) if name != "*" => {
                out.table(true, &table).set(
                    key,
                    v,
                    if any { String::new() } else { comment.clone() },
                );
                any = true;
            }
            _ => {
                out.note(
                    loc,
                    &format!("output {name} {s}"),
                    "the value does not convert",
                    Fate::Dropped,
                );
            }
        }
        i += used;
    }
    if any {
        out.ok(true);
    }
}

/// The files' texts.
pub fn render(out: &Out, header: &str) -> (String, String) {
    let config = format!(
        "{header}{}",
        Out::render(&out.config, &out.config_order, &out.startup, &out.rules)
    );
    let host_body = Out::render(&out.host, &out.host_order, &[], &[]);
    let host = if host_body.trim().is_empty() {
        String::new()
    } else {
        format!("{header}{host_body}")
    };
    (config, host)
}

/// Checks the result like `reload`; the error names the entry.
pub fn check(config: &str, host: &str) -> Result<Config, String> {
    let host_path = std::path::Path::new("hosts/this-machine.toml");
    let parsed = if host.is_empty() {
        Config::parse(config)
    } else {
        Config::parse_with_host(config, Some((host_path, host)))
    };
    parsed.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_workspaces() {
        let c = |t: &str| command(t).map(|(c, _)| c);
        assert_eq!(named_workspace(&["2:", "web"]), Some((2, "web".into())));
        assert_eq!(named_workspace(&["2", "web"]), Some((2, "web".into())));
        assert_eq!(named_workspace(&["10:mail"]), Some((10, "mail".into())));
        assert_eq!(named_workspace(&["2"]), None);
        assert_eq!(named_workspace(&["11:", "x"]), None);
        assert_eq!(named_workspace(&["web"]), None);
        assert_eq!(named_workspace(&["2x"]), None);
        assert_eq!(
            icon_and_name("\u{f120} term"),
            ("\u{f120}".into(), "term".into())
        );
        assert_eq!(icon_and_name("web"), (String::new(), "web".into()));
        assert_eq!(
            icon_and_name("\u{e7c4}"),
            ("\u{e7c4}".into(), String::new())
        );
        assert_eq!(c("workspace 2: web"), Ok("workspace 2".into()));
        assert_eq!(
            c("move container to workspace 2: web"),
            Ok("move container to workspace 2".into())
        );
        assert_eq!(
            c("move to workspace 3 mail"),
            Ok("move container to workspace 3".into())
        );
    }

    #[test]
    fn commands_rewritten() {
        let c = |t: &str| command(t).map(|(c, _)| c);
        assert_eq!(c("workspace number 3"), Ok("workspace 3".into()));
        assert_eq!(
            c("move container to workspace number 3"),
            Ok("move container to workspace 3".into())
        );
        assert_eq!(
            c("exec --no-startup-id nm-applet"),
            Ok("exec nm-applet".into())
        );
        assert_eq!(c("restart"), Ok("reload".into()));
        assert_eq!(c("exec i3-msg exit"), Ok("exit".into()));
        assert_eq!(c("exec swaymsg exit"), Ok("exit".into()));
        assert_eq!(
            c("exec \"i3-nagbar -m 'x' -B 'Yes' 'i3-msg exit'\""),
            Ok("exec i3-nagbar -m 'x' -B 'Yes' 'ri3msg exit'".into())
        );
        assert_eq!(c("focus mode_toggle"), Ok("focus mode toggle".into()));
        assert_eq!(
            c("mode \"System (l) lock\""),
            Ok("mode system-l-lock".into())
        );
        assert_eq!(c("kill"), Ok("kill".into()));
        assert_eq!(c("layout stacking"), Ok("layout stacking".into()));
        assert!(c("[class=\"Firefox\"] focus").is_err());
        assert!(c("scratchpad show").is_err());
        assert!(c("resize shrink width 10 px or 10 ppt").is_err());
        assert_eq!(
            c("floating toggle; focus left"),
            Ok("floating toggle; focus left".into())
        );
    }

    #[test]
    fn rules_from_for_window_and_assign() {
        let r = |d: &str, t: &str| rule(d, t);
        assert_eq!(
            r(
                "for_window",
                "[app_id=\"pavucontrol\"] floating enable, border pixel 1"
            ),
            Ok(vec![
                ("app-id".into(), "\"pavucontrol\"".into()),
                ("floating".into(), "true".into()),
                ("border".into(), "\"pixel\"".into()),
            ])
        );
        assert_eq!(
            r(
                "for_window",
                "[class=\"^Steam$\" title=Friends] move container to workspace number 5"
            ),
            Ok(vec![
                ("class".into(), "\"^Steam$\"".into()),
                ("title".into(), "\"Friends\"".into()),
                ("workspace".into(), "5".into()),
            ])
        );
        assert_eq!(
            r("assign", "[app_id=\"firefox\"] → workspace 2"),
            Ok(vec![
                ("app-id".into(), "\"firefox\"".into()),
                ("workspace".into(), "2".into()),
            ])
        );
        assert!(r("for_window", "[window_role=\"pop-up\"] floating enable").is_err());
        assert!(r("for_window", "[app_id=x] sticky enable").is_err());
        assert!(r("assign", "[app_id=x] output DP-1").is_err());
        assert!(r("for_window", "floating enable").is_err());
    }

    #[test]
    fn combos_and_names() {
        assert_eq!(
            combo("Mod4+Shift+q", Some("Mod4")),
            Ok("Mod+Shift+q".into())
        );
        assert_eq!(
            combo("Mod1+Control+x", Some("Mod4")),
            Ok("Alt+Ctrl+x".into())
        );
        assert!(combo("Mod5+x", Some("Mod4")).is_err());
        assert_eq!(
            device_name("1267:12377:ELAN1300:00_04F3:3059_Touchpad"),
            "ELAN1300:00 04F3:3059 Touchpad"
        );
        assert_eq!(device_name("type:touchpad"), "type:touchpad");
        assert_eq!(
            pango_font("DejaVu Sans Mono 8"),
            Some("DejaVu Sans Mono 8".into())
        );
        assert_eq!(
            pango_font("monospace, Font Awesome 10"),
            Some("monospace 10".into())
        );
        assert_eq!(mode_name("resize"), "resize");
    }
}
