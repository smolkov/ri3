//! The Keys page (RFC 0008, `spec/settings.md`): what `Mod` means, and
//! every binding of a mode, to search, change, add, remove and reset.
//!
//! Keys are recorded by `ri3` (`record_keys`): the next combination comes
//! back as a `keys` event instead of running its binding.

use iced::widget::{
    Column, button, checkbox, column, container, pick_list, row, text, text_input, toggler,
};
use iced::{Alignment, Element, Length};
use ri3_core::command::{COMMANDS, CommandInfo};
use ri3_core::config::{Binding, Config, DEFAULT_MODE};
use ri3_core::keys::{KeyCombo, Modifiers};
use toml_edit::DocumentMut;

use super::{Change, LABEL, NOTE, heading, setting, warning};
use crate::config_file::Edit;

/// What a binding is next to the defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Default,
    Changed,
    Custom,
}

/// The groups of the list, in order.
const GROUPS: [&str; 6] = [
    "Windows",
    "Workspaces",
    "Panels",
    "Sound",
    "Programs",
    "Other",
];

fn group_of(command: &str) -> &'static str {
    let c = command.trim();
    let starts = |p: &str| c == p || c.starts_with(&format!("{p} "));
    if starts("workspace")
        || starts("move container to workspace")
        || starts("move window to workspace")
        || starts("move workspace to output")
    {
        "Workspaces"
    } else if [
        "focus",
        "move",
        "layout",
        "split",
        "floating",
        "border",
        "fullscreen",
        "kill",
    ]
    .iter()
    .any(|p| starts(p))
    {
        "Windows"
    } else if [
        "runner",
        "command-panel",
        "wifi-panel",
        "sound-panel",
        "settings",
        "lock",
    ]
    .iter()
    .any(|p| starts(p))
    {
        "Panels"
    } else if starts("volume") || starts("mic") {
        "Sound"
    } else if starts("exec") {
        "Programs"
    } else {
        "Other"
    }
}

/// The registry entry of a command line's first command.
fn info_of(line: &str) -> Option<&'static CommandInfo> {
    let first = line.split(';').next().unwrap_or("").trim();
    COMMANDS
        .iter()
        .filter(|c| first == c.name || first.starts_with(&format!("{} ", c.name)))
        .max_by_key(|c| c.name.len())
}

/// Commands from the registry whose name starts with what is typed.
fn completions(typed: &str) -> Vec<&'static str> {
    let t = typed.trim_start();
    if t.is_empty() || t.contains(' ') {
        return Vec::new();
    }
    COMMANDS
        .iter()
        .map(|c| c.name)
        .filter(|n| n.starts_with(t) && *n != t)
        .take(6)
        .collect()
}

/// A modifier `Mod` can stand for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModChoice(&'static str);

impl std::fmt::Display for ModChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

const MOD_CHOICES: [ModChoice; 3] = [ModChoice("Super"), ModChoice("Alt"), ModChoice("Ctrl")];

/// What a recording is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// New keys for the binding on these keys.
    Existing(KeyCombo),
    /// The keys of the new binding.
    New,
}

/// New keys that another binding of the mode already has.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Conflict {
    target: Target,
    keys: KeyCombo,
    other: String,
}

/// A question before a change that is hard to undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirm {
    ResetAll,
    DefaultsOff,
}

#[derive(Clone, Debug)]
pub enum Message {
    Modifier(ModChoice),
    DefaultBindings(bool),
    Mode(String),
    NewModeName(String),
    AddMode,
    RenameModeName(String),
    RenameMode,
    RemoveMode,
    Search(String),
    Record(Target),
    StopRecording,
    /// The `keys` event: the combination, or `None` for `Escape`.
    Recorded(Option<String>),
    Replace,
    Cancel,
    Edit(KeyCombo),
    CommandInput(String),
    CommandDone,
    Complete(&'static str),
    Release(KeyCombo, bool),
    Remove(KeyCombo),
    Reset(KeyCombo),
    ResetAll,
    Confirmed,
    NewCommand(String),
    AddBinding,
}

#[derive(Debug, Default)]
pub struct Keys {
    mode: String,
    search: String,
    recording: Option<Target>,
    conflict: Option<Conflict>,
    confirm: Option<Confirm>,
    /// The binding whose command is being edited, and the text.
    editing: Option<(KeyCombo, String)>,
    new_keys: Option<KeyCombo>,
    new_command: String,
    new_mode: String,
    rename: Option<String>,
    error: Option<String>,
}

/// What the page knows about the file for writing.
struct Ctx<'a> {
    config: &'a Config,
    mode: &'a str,
    /// The binding keys of the mode as written in the file.
    raw: Vec<String>,
    defaults: Vec<Binding>,
}

impl Ctx<'_> {
    fn path(&self, key: &str) -> Vec<String> {
        if self.mode == DEFAULT_MODE {
            vec!["keys".into(), "bindings".into(), key.into()]
        } else {
            vec!["keys".into(), "modes".into(), self.mode.into(), key.into()]
        }
    }

    fn edit(&self, key: &str, value: Option<&str>) -> Edit {
        let p = self.path(key);
        let p: Vec<&str> = p.iter().map(String::as_str).collect();
        match value {
            Some(v) => Edit::set(&p, v),
            None => Edit::remove(&p),
        }
    }

    /// The file's spellings of `combo`.
    fn raw_of(&self, combo: &KeyCombo) -> Vec<&str> {
        self.raw
            .iter()
            .filter(|r| KeyCombo::parse(r, self.config.modifier).is_ok_and(|c| c == *combo))
            .map(String::as_str)
            .collect()
    }

    fn default_of(&self, combo: &KeyCombo) -> Option<&Binding> {
        if self.mode != DEFAULT_MODE {
            return None;
        }
        self.defaults.iter().find(|b| b.combo == *combo)
    }

    /// Binds `combo` to `command`, written once.
    fn set(&self, combo: &KeyCombo, command: &str) -> Vec<Edit> {
        let raw = self.raw_of(combo);
        let key = raw.first().map_or_else(
            || write_combo(combo, self.config.modifier),
            |r| (*r).to_owned(),
        );
        let mut out: Vec<Edit> = raw.iter().skip(1).map(|r| self.edit(r, None)).collect();
        // The default command again: the key is not needed.
        if self.default_of(combo).is_some_and(|d| d.text == command) {
            out.push(self.edit(&key, None));
        } else {
            out.push(self.edit(&key, Some(command)));
        }
        out
    }

    /// Unbinds `combo`: a default is written empty, so it stays removed.
    fn unbind(&self, combo: &KeyCombo) -> Vec<Edit> {
        if self.default_of(combo).is_some() {
            let raw = self.raw_of(combo);
            let key = raw.first().map_or_else(
                || write_combo(combo, self.config.modifier),
                |r| (*r).to_owned(),
            );
            let mut out: Vec<Edit> = raw.iter().skip(1).map(|r| self.edit(r, None)).collect();
            out.push(self.edit(&key, Some("")));
            out
        } else {
            self.raw_of(combo)
                .iter()
                .map(|r| self.edit(r, None))
                .collect()
        }
    }
}

/// A combination as the page writes it: `Mod` for the configured
/// modifier, then `Ctrl`, `Alt`, `Shift`.
pub fn write_combo(c: &KeyCombo, modifier: Modifiers) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = c.mods;
    if !modifier.is_empty() && c.mods.contains(modifier) {
        parts.push("Mod");
        rest = Modifiers::NONE;
        for m in [
            Modifiers::SUPER,
            Modifiers::CTRL,
            Modifiers::ALT,
            Modifiers::SHIFT,
        ] {
            if c.mods.contains(m) && m != modifier {
                rest = rest.with(m);
            }
        }
    }
    for (m, name) in [
        (Modifiers::SUPER, "Super"),
        (Modifiers::CTRL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SHIFT, "Shift"),
    ] {
        if rest.contains(m) {
            parts.push(name);
        }
    }
    let key = c.key.to_string();
    parts.push(&key);
    let combo = parts.join("+");
    if c.release {
        format!("--release {combo}")
    } else {
        combo
    }
}

/// The binding keys of `mode` as written in `text`.
fn raw_keys(text: &str, mode: &str) -> Vec<String> {
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return Vec::new();
    };
    let table = if mode == DEFAULT_MODE {
        doc.get("keys").and_then(|k| k.get("bindings"))
    } else {
        doc.get("keys")
            .and_then(|k| k.get("modes"))
            .and_then(|m| m.get(mode))
    };
    table
        .and_then(|t| t.as_table_like())
        .map(|t| t.iter().map(|(k, _)| k.to_owned()).collect())
        .unwrap_or_default()
}

/// `[keys] default-bindings` as written; true when unset.
fn default_bindings(text: &str) -> bool {
    text.parse::<DocumentMut>()
        .ok()
        .and_then(|d| {
            d.get("keys")
                .and_then(|k| k.get("default-bindings"))
                .and_then(toml_edit::Item::as_bool)
        })
        .unwrap_or(true)
}

/// The default bindings with `Mod` as `config` has it.
fn defaults_for(config: &Config) -> Vec<Binding> {
    Config::parse(&format!("[keys]\nmod = \"{}\"\n", config.modifier))
        .map(|c| c.bindings(DEFAULT_MODE).to_vec())
        .unwrap_or_default()
}

impl Keys {
    fn mode<'a>(&'a self, config: &'a Config) -> &'a str {
        if config.modes.contains_key(&self.mode) {
            &self.mode
        } else {
            DEFAULT_MODE
        }
    }

    pub const fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// The rows of the mode: each binding and what it is.
    fn rows(config: &Config, mode: &str, defaults: &[Binding]) -> Vec<(Binding, Status)> {
        config
            .bindings(mode)
            .iter()
            .map(|b| {
                let status = if mode != DEFAULT_MODE {
                    Status::Custom
                } else {
                    match defaults.iter().find(|d| d.combo == b.combo) {
                        Some(d) if d.text == b.text => Status::Default,
                        Some(_) => Status::Changed,
                        None => Status::Custom,
                    }
                };
                (b.clone(), status)
            })
            .collect()
    }

    pub fn update(&mut self, message: Message, config: &Config, text: &str) -> Change {
        if !matches!(
            message,
            Message::Search(_)
                | Message::CommandInput(_)
                | Message::NewCommand(_)
                | Message::NewModeName(_)
                | Message::RenameModeName(_)
        ) {
            self.error = None;
        }
        let mode = self.mode(config).to_owned();
        let ctx = Ctx {
            config,
            mode: &mode,
            raw: raw_keys(text, &mode),
            defaults: defaults_for(config),
        };
        match message {
            Message::Modifier(ModChoice(m)) => {
                Change::Edits(vec![Edit::set_or_default(&["keys", "mod"], m, "Super")])
            }
            Message::DefaultBindings(true) => {
                Change::Edits(vec![Edit::remove(&["keys", "default-bindings"])])
            }
            Message::DefaultBindings(false) => {
                self.confirm = Some(Confirm::DefaultsOff);
                Change::None
            }
            Message::ResetAll => {
                self.confirm = Some(Confirm::ResetAll);
                Change::None
            }
            Message::Confirmed => match self.confirm.take() {
                Some(Confirm::ResetAll) => Change::Edits(vec![Edit::remove(&["keys", "bindings"])]),
                Some(Confirm::DefaultsOff) => {
                    Change::Edits(vec![Edit::set(&["keys", "default-bindings"], false)])
                }
                None => Change::None,
            },
            Message::Cancel => {
                self.confirm = None;
                self.conflict = None;
                Change::None
            }
            Message::Mode(m) => {
                self.mode = m;
                self.editing = None;
                self.rename = None;
                Change::None
            }
            Message::NewModeName(s) => {
                self.new_mode = s;
                Change::None
            }
            Message::AddMode => {
                let name = self.new_mode.trim().to_owned();
                if name.is_empty() || name.contains(char::is_whitespace) {
                    self.error = Some("A mode name is one word.".into());
                    return Change::None;
                }
                if config.modes.contains_key(&name) {
                    self.error = Some(format!("There is a mode `{name}` already."));
                    return Change::None;
                }
                self.new_mode.clear();
                self.mode = name.clone();
                // `Escape` leaves it, so the mode is never a trap.
                Change::Edits(vec![Edit::set(
                    &["keys", "modes", &name, "Escape"],
                    "mode default",
                )])
            }
            Message::RenameModeName(s) => {
                self.rename = Some(s);
                Change::None
            }
            Message::RenameMode => {
                let Some(new) = self.rename.take().map(|s| s.trim().to_owned()) else {
                    return Change::None;
                };
                if mode == DEFAULT_MODE || new.is_empty() || new.contains(char::is_whitespace) {
                    self.error = Some("A mode name is one word.".into());
                    return Change::None;
                }
                if config.modes.contains_key(&new) {
                    self.error = Some(format!("There is a mode `{new}` already."));
                    return Change::None;
                }
                let mut edits = Vec::new();
                let doc = text.parse::<DocumentMut>().ok();
                let entries: Vec<(String, String)> = doc
                    .as_ref()
                    .and_then(|d| {
                        d.get("keys")?
                            .get("modes")?
                            .get(&mode)?
                            .as_table_like()
                            .map(|t| {
                                t.iter()
                                    .filter_map(|(k, v)| {
                                        Some((k.to_owned(), v.as_str()?.to_owned()))
                                    })
                                    .collect()
                            })
                    })
                    .unwrap_or_default();
                for (k, v) in &entries {
                    edits.push(Edit::set(&["keys", "modes", &new, k], v.as_str()));
                }
                edits.push(Edit::remove(&["keys", "modes", &mode]));
                // Bindings that switch to the old name switch to the new.
                for (m, bindings) in &config.modes {
                    let mctx = Ctx {
                        config,
                        mode: if m == &mode { &new } else { m },
                        raw: raw_keys(text, m),
                        defaults: Vec::new(),
                    };
                    for b in bindings {
                        if b.text.trim() == format!("mode {mode}") {
                            for r in mctx.raw_of(&b.combo) {
                                edits.push(mctx.edit(r, Some(&format!("mode {new}"))));
                            }
                        }
                    }
                }
                self.mode = new;
                Change::Edits(edits)
            }
            Message::RemoveMode => {
                if mode == DEFAULT_MODE {
                    return Change::None;
                }
                let used: Vec<String> = config
                    .modes
                    .iter()
                    .filter(|(m, _)| **m != mode)
                    .flat_map(|(_, bs)| bs.iter())
                    .filter(|b| b.text.trim() == format!("mode {mode}"))
                    .map(|b| b.combo.to_string())
                    .collect();
                if !used.is_empty() {
                    self.error = Some(format!(
                        "`{}` switches to this mode; change that binding first.",
                        used.join("`, `")
                    ));
                    return Change::None;
                }
                self.mode = DEFAULT_MODE.into();
                Change::Edits(vec![Edit::remove(&["keys", "modes", &mode])])
            }
            Message::Search(s) => {
                self.search = s;
                Change::None
            }
            Message::Record(t) => {
                self.recording = Some(t);
                self.conflict = None;
                Change::RecordKeys(true)
            }
            Message::StopRecording => {
                self.recording = None;
                Change::RecordKeys(false)
            }
            Message::Recorded(None) => {
                self.recording = None;
                Change::None
            }
            Message::Recorded(Some(keys)) => {
                let Some(target) = self.recording.take() else {
                    return Change::None;
                };
                let Ok(mut combo) = KeyCombo::parse(&keys, config.modifier) else {
                    self.error = Some(format!("`{keys}` cannot be bound."));
                    return Change::None;
                };
                if let Target::Existing(old) = &target {
                    combo.release = old.release;
                    if *old == combo {
                        return Change::None;
                    }
                }
                let other = config
                    .bindings(&mode)
                    .iter()
                    .find(|b| b.combo == combo)
                    .map(|b| b.text.clone());
                match other {
                    Some(other) => {
                        self.conflict = Some(Conflict {
                            target,
                            keys: combo,
                            other,
                        });
                        Change::None
                    }
                    None => self.rebind(&ctx, &target, combo),
                }
            }
            Message::Replace => match self.conflict.take() {
                Some(c) => self.rebind(&ctx, &c.target, c.keys),
                None => Change::None,
            },
            Message::Edit(combo) => {
                let current = config
                    .bindings(&mode)
                    .iter()
                    .find(|b| b.combo == combo)
                    .map(|b| b.text.clone())
                    .unwrap_or_default();
                self.editing = Some((combo, current));
                Change::None
            }
            Message::CommandInput(s) => {
                if let Some((_, t)) = &mut self.editing {
                    *t = s;
                }
                Change::None
            }
            Message::Complete(name) => {
                if let Some((_, t)) = &mut self.editing {
                    *t = format!("{name} ");
                } else {
                    self.new_command = format!("{name} ");
                }
                Change::None
            }
            Message::CommandDone => {
                let Some((combo, command)) = self.editing.take() else {
                    return Change::None;
                };
                let command = command.trim().to_owned();
                if let Err(e) = ri3_core::command::parse(&command) {
                    self.error = Some(e.to_string());
                    self.editing = Some((combo, command));
                    return Change::None;
                }
                Change::Edits(ctx.set(&combo, &command))
            }
            Message::Release(combo, on) => {
                let Some(b) = config.bindings(&mode).iter().find(|b| b.combo == combo) else {
                    return Change::None;
                };
                let mut new = combo.clone();
                new.release = on;
                let mut edits = ctx.unbind(&combo);
                edits.extend(ctx.set(&new, &b.text));
                Change::Edits(edits)
            }
            Message::Remove(combo) => Change::Edits(ctx.unbind(&combo)),
            Message::Reset(combo) => Change::Edits(
                ctx.raw_of(&combo)
                    .iter()
                    .map(|r| ctx.edit(r, None))
                    .collect(),
            ),
            Message::NewCommand(s) => {
                self.new_command = s;
                Change::None
            }
            Message::AddBinding => {
                let Some(keys) = self.new_keys.clone() else {
                    self.error = Some("Record the keys first.".into());
                    return Change::None;
                };
                let command = self.new_command.trim().to_owned();
                if let Err(e) = ri3_core::command::parse(&command) {
                    self.error = Some(e.to_string());
                    return Change::None;
                }
                self.new_keys = None;
                self.new_command.clear();
                Change::Edits(ctx.set(&keys, &command))
            }
        }
    }

    /// Moves the binding of `target` to `keys`, or keeps them for the new
    /// binding.
    fn rebind(&mut self, ctx: &Ctx<'_>, target: &Target, keys: KeyCombo) -> Change {
        match target {
            Target::New => {
                self.new_keys = Some(keys);
                Change::None
            }
            Target::Existing(old) => {
                let Some(b) = ctx
                    .config
                    .bindings(ctx.mode)
                    .iter()
                    .find(|b| b.combo == *old)
                else {
                    return Change::None;
                };
                let mut edits = ctx.unbind(old);
                edits.extend(ctx.set(&keys, &b.text));
                Change::Edits(edits)
            }
        }
    }

    pub fn view<'a>(&'a self, config: &'a Config, text_now: &str) -> Element<'a, Message> {
        let mode = self.mode(config).to_owned();
        let defaults = defaults_for(config);
        let rows = Self::rows(config, &mode, &defaults);
        let mut col = column![heading("Keys")].spacing(12);

        let current_mod = MOD_CHOICES
            .iter()
            .copied()
            .find(|c| Modifiers::parse_one(c.0) == Some(config.modifier));
        col = col.push(setting(
            "Mod is",
            Some("Every binding with `Mod` follows.".into()),
            pick_list(MOD_CHOICES, current_mod, Message::Modifier).width(120),
        ));
        let defaults_on = default_bindings(text_now);
        col = col.push(setting(
            "Default bindings",
            Some("Off starts from no bindings at all.".into()),
            toggler(defaults_on).on_toggle(Message::DefaultBindings),
        ));

        if let Some(c) = self.confirm {
            let question = match c {
                Confirm::ResetAll => "Bring back every default binding of the default mode? Your changes there are removed.".to_owned(),
                Confirm::DefaultsOff => {
                    let custom: Vec<&str> = rows
                        .iter()
                        .filter(|(_, s)| *s == Status::Custom)
                        .map(|(b, _)| b.text.as_str())
                        .collect();
                    let missing: Vec<&str> = [
                        (&["exec"][..], "open a terminal"),
                        (&["command-panel"][..], "open the command panel"),
                        (&["exit", "session-dialog"][..], "exit"),
                    ]
                    .iter()
                    .filter(|(cmds, _)| {
                        !custom
                            .iter()
                            .any(|t| cmds.iter().any(|cmd| t.starts_with(cmd)))
                    })
                    .map(|(_, what)| *what)
                    .collect();
                    if missing.is_empty() {
                        "Turn the default bindings off?".to_owned()
                    } else {
                        format!(
                            "Turn the default bindings off? No binding would be left to {}.",
                            missing.join(", ")
                        )
                    }
                }
            };
            col = col.push(
                container(
                    row![
                        text(question).size(LABEL).width(Length::Fill),
                        button("Yes").on_press(Message::Confirmed),
                        button("Cancel")
                            .style(button::secondary)
                            .on_press(Message::Cancel),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(10)
                .style(container::rounded_box),
            );
        }

        // Modes.
        let mut modes: Vec<String> = config.modes.keys().cloned().collect();
        if let Some(i) = modes.iter().position(|m| m == DEFAULT_MODE) {
            let d = modes.remove(i);
            modes.insert(0, d);
        }
        let mut mode_row = row![
            text("Mode").size(LABEL),
            pick_list(modes, Some(mode.clone()), Message::Mode).width(160),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if mode != DEFAULT_MODE {
            mode_row = mode_row
                .push(
                    text_input("new name", self.rename.as_deref().unwrap_or(""))
                        .on_input(Message::RenameModeName)
                        .on_submit(Message::RenameMode)
                        .width(120),
                )
                .push(
                    button(text("Remove mode").size(NOTE))
                        .style(button::text)
                        .on_press(Message::RemoveMode),
                );
        }
        mode_row = mode_row.push(
            text_input("add a mode", &self.new_mode)
                .on_input(Message::NewModeName)
                .on_submit(Message::AddMode)
                .width(120),
        );
        col = col.push(mode_row);

        if let Some(e) = &self.error {
            col = col.push(warning(e.clone()));
        }
        if let Some(c) = &self.conflict {
            col = col.push(
                container(
                    row![
                        text(format!("{} already runs `{}`.", c.keys, c.other))
                            .size(LABEL)
                            .width(Length::Fill),
                        button("Replace").on_press(Message::Replace),
                        button("Cancel")
                            .style(button::secondary)
                            .on_press(Message::Cancel),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(10)
                .style(container::rounded_box),
            );
        }

        // The new binding.
        let new_keys_label = match (&self.recording, &self.new_keys) {
            (Some(Target::New), _) => "Press keys… (Escape cancels)".to_owned(),
            (_, Some(k)) => k.to_string(),
            _ => "Record keys".to_owned(),
        };
        let mut new_row = row![
            button(text(new_keys_label).size(NOTE)).on_press(Message::Record(Target::New)),
            text_input("command, such as exec firefox", &self.new_command)
                .on_input(Message::NewCommand)
                .on_submit(Message::AddBinding)
                .width(260),
            button(text("Add binding").size(NOTE)).on_press(Message::AddBinding),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if self.editing.is_none() {
            for c in completions(&self.new_command) {
                new_row = new_row.push(
                    button(text(c).size(NOTE))
                        .style(button::text)
                        .on_press(Message::Complete(c)),
                );
            }
        }
        col = col.push(new_row);

        col = col.push(
            row![
                text_input(
                    "Search keys, commands or descriptions; Super+Shift+p finds those keys",
                    &self.search
                )
                .on_input(Message::Search)
                .width(Length::Fill),
                if mode == DEFAULT_MODE {
                    Element::from(
                        button(text("Reset all").size(NOTE))
                            .style(button::secondary)
                            .on_press(Message::ResetAll),
                    )
                } else {
                    Element::from(text(""))
                },
            ]
            .spacing(8),
        );

        let query = self.search.trim().to_lowercase();
        let query_combo = KeyCombo::parse(&self.search, config.modifier)
            .ok()
            .filter(|_| self.search.contains('+'));
        for group in GROUPS {
            let in_group: Vec<&(Binding, Status)> = rows
                .iter()
                .filter(|(b, _)| group_of(&b.text) == group)
                .filter(|(b, _)| {
                    if query.is_empty() {
                        return true;
                    }
                    if let Some(c) = &query_combo {
                        return b.combo == *c;
                    }
                    let desc = info_of(&b.text).map_or("", |i| i.description);
                    b.text.to_lowercase().contains(&query)
                        || b.combo.to_string().to_lowercase().contains(&query)
                        || desc.to_lowercase().contains(&query)
                })
                .collect();
            if in_group.is_empty() {
                continue;
            }
            col = col.push(text(group).size(LABEL).style(text::secondary));
            let mut list = Column::new().spacing(4);
            for (b, status) in in_group {
                list = list.push(self.binding_row(b, *status));
            }
            col = col.push(list);
        }
        if mode == DEFAULT_MODE {
            let removed: Vec<&Binding> = defaults
                .iter()
                .filter(|d| !config.bindings(&mode).iter().any(|b| b.combo == d.combo))
                .collect();
            if !removed.is_empty() && defaults_on {
                col = col.push(text("Removed defaults").size(LABEL).style(text::secondary));
                for d in removed {
                    col = col.push(
                        row![
                            text(d.combo.to_string()).size(NOTE).width(170),
                            text(d.text.clone())
                                .size(NOTE)
                                .style(text::secondary)
                                .width(Length::Fill),
                            button(text("Reset").size(NOTE))
                                .style(button::text)
                                .on_press(Message::Reset(d.combo.clone())),
                        ]
                        .align_y(Alignment::Center),
                    );
                }
            }
        }
        col.into()
    }

    fn binding_row<'a>(&'a self, b: &Binding, status: Status) -> Element<'a, Message> {
        let recording = self.recording == Some(Target::Existing(b.combo.clone()));
        let keys = button(
            text(if recording {
                "Press keys…".to_owned()
            } else {
                b.combo.to_string()
            })
            .size(NOTE),
        )
        .style(button::secondary)
        .width(170)
        .on_press(if recording {
            Message::StopRecording
        } else {
            Message::Record(Target::Existing(b.combo.clone()))
        });
        let command: Element<'a, Message> = match &self.editing {
            Some((c, t)) if *c == b.combo => {
                let mut r = row![
                    text_input("command", t)
                        .on_input(Message::CommandInput)
                        .on_submit(Message::CommandDone)
                        .width(Length::Fill)
                ]
                .spacing(4);
                for c in completions(t) {
                    r = r.push(
                        button(text(c).size(NOTE))
                            .style(button::text)
                            .on_press(Message::Complete(c)),
                    );
                }
                r.into()
            }
            _ => {
                let desc = info_of(&b.text).map_or(String::new(), |i| i.description.to_owned());
                button(column![
                    text(b.text.clone()).size(NOTE),
                    text(desc).size(NOTE).style(text::secondary)
                ])
                .style(button::text)
                .width(Length::Fill)
                .on_press(Message::Edit(b.combo.clone()))
                .into()
            }
        };
        let tag = match status {
            Status::Default => "",
            Status::Changed => "changed",
            Status::Custom => "custom",
        };
        let mut r = row![
            keys,
            command,
            text(tag).size(NOTE).style(text::secondary).width(54),
            checkbox(b.combo.release)
                .label("on release")
                .text_size(NOTE)
                .on_toggle({
                    let c = b.combo.clone();
                    move |on| Message::Release(c.clone(), on)
                }),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if status == Status::Changed {
            r = r.push(
                button(text("Reset").size(NOTE))
                    .style(button::text)
                    .on_press(Message::Reset(b.combo.clone())),
            );
        }
        r = r.push(
            button(text("Remove").size(NOTE))
                .style(button::text)
                .on_press(Message::Remove(b.combo.clone())),
        );
        r.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edits(c: Change) -> Vec<Edit> {
        match c {
            Change::Edits(e) => e,
            other => panic!("{other:?}"),
        }
    }

    fn combo(s: &str) -> KeyCombo {
        KeyCombo::parse(s, Modifiers::SUPER).unwrap()
    }

    #[test]
    fn groups_and_descriptions() {
        assert_eq!(group_of("focus left"), "Windows");
        assert_eq!(group_of("move container to workspace 3"), "Workspaces");
        assert_eq!(group_of("move left"), "Windows");
        assert_eq!(group_of("exec foot"), "Programs");
        assert_eq!(group_of("volume up"), "Sound");
        assert_eq!(group_of("runner"), "Panels");
        assert_eq!(group_of("reload"), "Other");
        assert_eq!(
            info_of("move container to workspace 3").map(|i| i.name),
            Some("move container to workspace")
        );
        assert_eq!(completions("ru"), vec!["runner"]);
        assert!(completions("exec foot").is_empty());
    }

    #[test]
    fn combos_are_written_with_mod() {
        assert_eq!(
            write_combo(&combo("Super+Shift+p"), Modifiers::SUPER),
            "Mod+Shift+p"
        );
        assert_eq!(
            write_combo(&combo("Ctrl+Alt+t"), Modifiers::SUPER),
            "Ctrl+Alt+t"
        );
        assert_eq!(
            write_combo(&combo("--release Super+x"), Modifiers::SUPER),
            "--release Mod+x"
        );
    }

    #[test]
    fn changed_custom_and_default_rows() {
        let c = Config::parse(
            "[keys.bindings]\n\"Mod+Return\" = \"exec alacritty\"\n\"Mod+n\" = \"exec nautilus\"\n",
        )
        .unwrap();
        let rows = Keys::rows(&c, DEFAULT_MODE, &defaults_for(&c));
        let status = |k: &str| {
            rows.iter()
                .find(|(b, _)| b.combo == combo(k))
                .map(|(_, s)| *s)
        };
        assert_eq!(status("Super+Return"), Some(Status::Changed));
        assert_eq!(status("Super+n"), Some(Status::Custom));
        assert_eq!(status("Super+f"), Some(Status::Default));
    }

    #[test]
    fn editing_a_command_writes_the_files_spelling() {
        let text = "[keys.bindings]\n\"Mod+Return\" = \"exec alacritty\"\n";
        let c = Config::parse(text).unwrap();
        let mut k = Keys::default();
        k.update(Message::Edit(combo("Super+Return")), &c, text);
        k.update(Message::CommandInput("exec kitty".into()), &c, text);
        assert_eq!(
            edits(k.update(Message::CommandDone, &c, text)),
            vec![Edit::set(&["keys", "bindings", "Mod+Return"], "exec kitty")]
        );
        // Back to the default command: the key goes.
        k.update(Message::Edit(combo("Super+Return")), &c, text);
        k.update(Message::CommandInput("exec foot".into()), &c, text);
        assert_eq!(
            edits(k.update(Message::CommandDone, &c, text)),
            vec![Edit::remove(&["keys", "bindings", "Mod+Return"])]
        );
        // An unknown command is not written.
        k.update(Message::Edit(combo("Super+Return")), &c, text);
        k.update(Message::CommandInput("fly away".into()), &c, text);
        assert!(matches!(
            k.update(Message::CommandDone, &c, text),
            Change::None
        ));
        assert!(k.error.is_some());
    }

    #[test]
    fn recording_new_keys_moves_a_default_and_keeps_it_removed() {
        let c = Config::default();
        let mut k = Keys::default();
        assert!(matches!(
            k.update(Message::Record(Target::Existing(combo("Super+d"))), &c, ""),
            Change::RecordKeys(true)
        ));
        assert_eq!(
            edits(k.update(Message::Recorded(Some("Super+r".into())), &c, "")),
            vec![
                Edit::set(&["keys", "bindings", "Mod+d"], ""),
                Edit::set(&["keys", "bindings", "Mod+r"], "runner"),
            ]
        );
    }

    #[test]
    fn keys_in_use_ask_before_replacing() {
        let c = Config::default();
        let mut k = Keys::default();
        k.update(Message::Record(Target::Existing(combo("Super+d"))), &c, "");
        assert!(matches!(
            k.update(Message::Recorded(Some("Super+f".into())), &c, ""),
            Change::None
        ));
        assert_eq!(
            k.conflict.as_ref().map(|c| c.other.as_str()),
            Some("fullscreen toggle")
        );
        let e = edits(k.update(Message::Replace, &c, ""));
        assert_eq!(
            e.last(),
            Some(&Edit::set(&["keys", "bindings", "Mod+f"], "runner"))
        );
        // Escape cancels a recording.
        k.update(Message::Record(Target::New), &c, "");
        assert!(matches!(
            k.update(Message::Recorded(None), &c, ""),
            Change::None
        ));
        assert!(!k.is_recording());
    }

    #[test]
    fn adding_removing_and_resetting() {
        let c = Config::default();
        let mut k = Keys::default();
        k.update(Message::Record(Target::New), &c, "");
        k.update(Message::Recorded(Some("Super+Shift+Return".into())), &c, "");
        k.update(Message::NewCommand("exec foot -e htop".into()), &c, "");
        assert_eq!(
            edits(k.update(Message::AddBinding, &c, "")),
            vec![Edit::set(
                &["keys", "bindings", "Mod+Shift+return"],
                "exec foot -e htop"
            )]
        );
        // Removing a default writes it empty; a custom one goes.
        assert_eq!(
            edits(k.update(Message::Remove(combo("Super+d")), &c, "")),
            vec![Edit::set(&["keys", "bindings", "Mod+d"], "")]
        );
        let text = "[keys.bindings]\n\"Mod+n\" = \"exec nautilus\"\n\"Mod+d\" = \"\"\n";
        let c = Config::parse(text).unwrap();
        assert_eq!(
            edits(k.update(Message::Remove(combo("Super+n")), &c, text)),
            vec![Edit::remove(&["keys", "bindings", "Mod+n"])]
        );
        assert_eq!(
            edits(k.update(Message::Reset(combo("Super+d")), &c, text)),
            vec![Edit::remove(&["keys", "bindings", "Mod+d"])]
        );
        k.update(Message::ResetAll, &c, text);
        assert_eq!(
            edits(k.update(Message::Confirmed, &c, text)),
            vec![Edit::remove(&["keys", "bindings"])]
        );
    }

    #[test]
    fn modes_are_added_renamed_and_removed() {
        let text = "[keys.bindings]\n\"Mod+r\" = \"mode resize\"\n\n[keys.modes.resize]\nEscape = \"mode default\"\nh = \"focus left\"\n";
        let c = Config::parse(text).unwrap();
        let mut k = Keys::default();
        k.update(Message::NewModeName("move".into()), &c, text);
        assert_eq!(
            edits(k.update(Message::AddMode, &c, text)),
            vec![Edit::set(
                &["keys", "modes", "move", "Escape"],
                "mode default"
            )]
        );
        k.update(Message::Mode("resize".into()), &c, text);
        assert!(matches!(
            k.update(Message::RemoveMode, &c, text),
            Change::None
        ));
        assert!(
            k.error.as_deref().unwrap_or("").contains("Super+r"),
            "{:?}",
            k.error
        );
        k.update(Message::RenameModeName("size".into()), &c, text);
        let e = edits(k.update(Message::RenameMode, &c, text));
        assert!(
            e.contains(&Edit::set(&["keys", "modes", "size", "h"], "focus left")),
            "{e:?}"
        );
        assert!(e.contains(&Edit::remove(&["keys", "modes", "resize"])));
        assert!(e.contains(&Edit::set(&["keys", "bindings", "Mod+r"], "mode size")));
        // The edits make a valid file.
        let out = ri3_core::config::edit::apply(text, &e).unwrap();
        Config::parse(&out).unwrap();
    }

    #[test]
    fn mod_and_default_bindings() {
        let c = Config::default();
        let mut k = Keys::default();
        assert_eq!(
            edits(k.update(Message::Modifier(ModChoice("Alt")), &c, "")),
            vec![Edit::set(&["keys", "mod"], "Alt")]
        );
        assert!(matches!(
            k.update(Message::DefaultBindings(false), &c, ""),
            Change::None
        ));
        assert_eq!(
            edits(k.update(Message::Confirmed, &c, "")),
            vec![Edit::set(&["keys", "default-bindings"], false)]
        );
        assert!(!default_bindings("[keys]\ndefault-bindings = false\n"));
        assert!(default_bindings(""));
    }

    #[test]
    fn release_flips_the_written_keys() {
        let c = Config::default();
        let mut k = Keys::default();
        let e = edits(k.update(Message::Release(combo("Super+d"), true), &c, ""));
        assert_eq!(
            e,
            vec![
                Edit::set(&["keys", "bindings", "Mod+d"], ""),
                Edit::set(&["keys", "bindings", "--release Mod+d"], "runner"),
            ]
        );
    }
}
