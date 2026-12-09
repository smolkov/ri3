//! The Appearance page (`spec/settings.md`, RFC 0010): the theme grid,
//! the light and dark themes `theme toggle` switches between, managing
//! theme files, and the colour editor with the overrides.
//!
//! Picking a theme runs `theme <name> save`. Colours and overrides are
//! written to the config's `[theme.*]` tables, which win over the theme.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use iced::widget::{
    Column, Row, button, column, container, pick_list, row, slider, text, text_input,
};
use iced::{Alignment, Background, Border, Element, Length};
use ri3_core::config::Config;
use ri3_core::theme::{
    self, Entry, Part, Resolved, Rgba, Role, Theme, Value, Variant, WindowColour,
};

use super::{Change, LABEL, NOTE, heading, setting, warning};
use crate::config_file::Edit;
use crate::preview::{Look, preview};

/// The width of a preview in the grid.
const CELL: f32 = 150.0;
/// Previews per row.
const COLUMNS: usize = 4;
/// The contrast text needs on its background (WCAG AA).
const CONTRAST: f64 = 4.5;

// ---- colours as hue, saturation and lightness -------------------------------

/// A colour as hue (0–360), saturation and lightness (0–1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsl {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

impl Hsl {
    pub fn of(c: Rgba) -> Self {
        let [r, g, b, _] = c.to_f32();
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        let d = max - min;
        if d <= f32::EPSILON {
            return Self { h: 0.0, s: 0.0, l };
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if (max - r).abs() <= f32::EPSILON {
            60.0 * ((g - b) / d).rem_euclid(6.0)
        } else if (max - g).abs() <= f32::EPSILON {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        Self { h, s, l }
    }

    /// The colour, fully opaque unless `alpha` says otherwise.
    pub fn rgba(self, alpha: u8) -> Rgba {
        let c = (1.0 - (2.0 * self.l - 1.0).abs()) * self.s;
        let h = self.h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
        let (r, g, b) = match h as u8 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = self.l - c / 2.0;
        let byte = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgba(byte(r), byte(g), byte(b), alpha)
    }
}

// ---- the page --------------------------------------------------------------

/// Which slider of the colour editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Hue,
    Saturation,
    Lightness,
}

/// A key of the overrides section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Window(WindowColour),
    Part(Part, Role),
}

impl Key {
    fn path(self) -> [&'static str; 3] {
        match self {
            Self::Window(w) => ["theme", "windows", w.name()],
            Self::Part(p, r) => ["theme", p.name(), r.name()],
        }
    }

    fn get(self, layer: &theme::Layer) -> Option<Value> {
        match self {
            Self::Window(w) => layer.windows.get(&w).copied(),
            Self::Part(p, r) => layer.part(p).get(&r).copied(),
        }
    }
}

/// An override's choice in its drop-down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Not set: the default role.
    Default,
    Role(Role),
    /// A colour of its own, typed in.
    Own,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Default => f.write_str("Default"),
            Self::Role(r) => r.fmt(f),
            Self::Own => f.write_str("Own colour…"),
        }
    }
}

const CHOICES: [Choice; 10] = [
    Choice::Default,
    Choice::Role(Role::Background),
    Choice::Role(Role::Surface),
    Choice::Role(Role::Text),
    Choice::Role(Role::TextMuted),
    Choice::Role(Role::Accent),
    Choice::Role(Role::Urgent),
    Choice::Role(Role::Warning),
    Choice::Role(Role::Success),
    Choice::Own,
];

#[derive(Clone, Debug)]
pub enum Message {
    Pick(String),
    Light(String),
    Dark(String),
    ToggleNow,
    OpenPanel,
    Duplicate,
    Rename,
    RenameTo(String),
    RenameDone,
    Delete,
    DeleteSure,
    Cancel,
    OpenFolder,
    /// Opens the editor of one colour; again closes it.
    EditRole(Role),
    Hex(String),
    HexDone,
    Slide(Channel, f32),
    Apply,
    Revert,
    Reset(Role),
    Overrides(bool),
    Override(Key, Choice),
    OwnColour(Key, String),
    OwnDone(Key),
    BorderWidth(u32),
    /// Percent of its role in the focused border (RFC 0017).
    BorderStrength(u8),
    /// A `[windows]` key and its new value.
    Windows(WindowsKey, &'static str),
    /// The *Workspaces* part.
    Workspaces(super::workspaces::Message),
}

/// The keys of `[windows]` the page sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsKey {
    Border,
    FloatingBorder,
    HideEdgeBorders,
    MouseWarping,
}

impl WindowsKey {
    const fn name(self) -> &'static str {
        match self {
            Self::Border => "border",
            Self::FloatingBorder => "floating-border",
            Self::HideEdgeBorders => "hide-edge-borders",
            Self::MouseWarping => "mouse-warping",
        }
    }

    /// Its value when the config does not set it.
    fn default_value(self) -> &'static str {
        let d = ri3_core::tree::TreeOptions::default();
        match self {
            Self::Border => d.border.name(),
            Self::FloatingBorder => d.floating_border.name(),
            Self::HideEdgeBorders => d.hide_edge_borders.name(),
            Self::MouseWarping => d.mouse_warping.name(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Appearance {
    themes: Vec<Entry>,
    /// The palette being edited, before *Apply*.
    draft: Option<Theme>,
    /// The role whose editor is open, and its hex field.
    editing: Option<(Role, String)>,
    renaming: Option<String>,
    deleting: bool,
    overrides: bool,
    /// Own colours being typed in the overrides.
    own: BTreeMap<String, String>,
    workspaces: super::workspaces::Workspaces,
    error: Option<String>,
}

/// Border styles of `[windows]`: for tiled and floating windows, and
/// which edges lose their border.
fn windows_view(config: &Config) -> Element<'_, Message> {
    const STYLES: [&str; 3] = ["normal", "pixel", "none"];
    const EDGES: [&str; 3] = ["none", "smart", "both"];
    const WARPING: [&str; 2] = ["output", "none"];
    let t = &config.tree;
    let pick = |key: WindowsKey, options: &'static [&'static str], current: &'static str| {
        pick_list(options, Some(current), move |v: &'static str| {
            Message::Windows(key, v)
        })
        .width(200)
    };
    column![
        text("Windows").size(LABEL).style(text::secondary),
        setting(
            "Tiled windows",
            Some("normal: a title bar and a border; pixel: a border only.".into()),
            pick(WindowsKey::Border, &STYLES, t.border.name()),
        ),
        setting(
            "Floating windows",
            None,
            pick(
                WindowsKey::FloatingBorder,
                &STYLES,
                t.floating_border.name()
            ),
        ),
        setting(
            "Hide edge borders",
            Some(
                "smart: none on the only window of a workspace; both: none at the screen edges."
                    .into()
            ),
            pick(
                WindowsKey::HideEdgeBorders,
                &EDGES,
                t.hide_edge_borders.name()
            ),
        ),
        setting(
            "Pointer follows the focus",
            Some(
                "output: when a key moves the focus to another display, the pointer goes along."
                    .into()
            ),
            pick(WindowsKey::MouseWarping, &WARPING, t.mouse_warping.name()),
        ),
    ]
    .spacing(10)
    .into()
}

/// A name for a copy of `name` that no theme has yet.
pub fn copy_name(name: &str, taken: &[Entry]) -> String {
    let free = |n: &str| !taken.iter().any(|e| e.name == n);
    let base = format!("{name}-copy");
    if free(&base) {
        return base;
    }
    (2..)
        .map(|i| format!("{base}-{i}"))
        .find(|n| free(n))
        .unwrap_or(base)
}

/// The roles whose contrast is too low, with their ratio.
pub fn low_contrast(p: &Theme) -> Vec<String> {
    let mut out = Vec::new();
    for fg in [Role::Text, Role::TextMuted] {
        for bg in [Role::Background, Role::Surface] {
            // Muted text is only for the background (`spec/theme.md`).
            if fg == Role::TextMuted && bg == Role::Surface {
                continue;
            }
            let c = p.get(fg).contrast(p.get(bg));
            if c < CONTRAST {
                out.push(format!(
                    "{fg} on {bg} has a contrast of {c:.1}:1; text needs {CONTRAST}:1 to be easy to read"
                ));
            }
        }
    }
    out
}

impl Appearance {
    /// The list of themes, as `ri3` gives it.
    pub fn set_themes(&mut self, themes: Vec<Entry>) {
        self.themes = themes;
    }

    pub fn update(
        &mut self,
        message: Message,
        config: &Config,
        resolved: &Resolved,
        dir: Option<&Path>,
    ) -> Change {
        self.error = None;
        match message {
            Message::Pick(name) => {
                self.draft = None;
                self.editing = None;
                Change::Command(format!("theme {name} save"))
            }
            Message::Light(name) => Change::Edits(vec![Edit::set_or_default(
                &["theme", "light"],
                name,
                theme::DEFAULT_LIGHT.to_owned(),
            )]),
            Message::Dark(name) => Change::Edits(vec![Edit::set_or_default(
                &["theme", "dark"],
                name,
                theme::DEFAULT_DARK.to_owned(),
            )]),
            Message::ToggleNow => Change::Command("theme toggle".into()),
            Message::OpenPanel => Change::Command("theme-panel".into()),
            Message::Duplicate => {
                let name = copy_name(&resolved.name, &self.themes);
                let text =
                    theme::file_text(&format!("A copy of {}.", resolved.name), &resolved.palette);
                match write_theme(dir, &name, &text) {
                    Ok(()) => Change::Command(format!("theme {name} save")),
                    Err(e) => self.fail(e),
                }
            }
            Message::Rename => {
                self.renaming = Some(resolved.name.clone());
                Change::None
            }
            Message::RenameTo(s) => {
                self.renaming = Some(s);
                Change::None
            }
            Message::RenameDone => {
                let Some(new) = self.renaming.take() else {
                    return Change::None;
                };
                let new = new.trim().to_owned();
                if new == resolved.name {
                    return Change::None;
                }
                match rename_theme(dir, &resolved.name, &new, &self.themes) {
                    Ok(()) => Change::Command(format!("theme {new} save")),
                    Err(e) => {
                        self.renaming = Some(new);
                        self.fail(e)
                    }
                }
            }
            Message::Delete => {
                self.deleting = true;
                Change::None
            }
            Message::DeleteSure => {
                self.deleting = false;
                let name = resolved.name.clone();
                if theme::is_builtin(&name) {
                    return Change::None;
                }
                if let Err(e) = delete_theme(dir, &name) {
                    return self.fail(e);
                }
                // The default takes its place; saving it reloads, and
                // the new config no longer names the file.
                Change::Command(format!("theme {} save", theme::DEFAULT))
            }
            Message::Cancel => {
                self.deleting = false;
                self.renaming = None;
                Change::None
            }
            Message::OpenFolder => match dir {
                Some(d) => {
                    if let Err(e) = std::fs::create_dir_all(d) {
                        return self.fail(format!("cannot create {}: {e}", d.display()));
                    }
                    match std::process::Command::new("xdg-open").arg(d).spawn() {
                        Ok(mut child) => {
                            std::thread::spawn(move || child.wait());
                            Change::None
                        }
                        Err(e) => self.fail(format!("xdg-open: {e}")),
                    }
                }
                None => self.fail("there is no config directory".into()),
            },
            Message::EditRole(role) => {
                if self.editing.as_ref().is_some_and(|(r, _)| *r == role) {
                    self.editing = None;
                } else {
                    let palette = self.draft.unwrap_or(resolved.palette);
                    self.editing = Some((role, palette.get(role).to_hex()));
                }
                Change::None
            }
            Message::Hex(s) => {
                if let Some((role, field)) = &mut self.editing {
                    field.clone_from(&s);
                    if let Some(c) = Rgba::parse(s.trim()) {
                        let role = *role;
                        self.draft.get_or_insert(resolved.palette).set(role, c);
                    }
                }
                Change::None
            }
            Message::HexDone => {
                if let Some((role, field)) = &mut self.editing {
                    let palette = self.draft.unwrap_or(resolved.palette);
                    if Rgba::parse(field.trim()).is_none() {
                        *field = palette.get(*role).to_hex();
                        self.error = Some("A colour is written #rrggbb.".into());
                    }
                }
                Change::None
            }
            Message::Slide(channel, v) => {
                let Some((role, field)) = &mut self.editing else {
                    return Change::None;
                };
                let draft = self.draft.get_or_insert(resolved.palette);
                let old = draft.get(*role);
                let mut hsl = Hsl::of(old);
                match channel {
                    Channel::Hue => hsl.h = v,
                    Channel::Saturation => hsl.s = v,
                    Channel::Lightness => hsl.l = v,
                }
                let c = hsl.rgba(old.3);
                draft.set(*role, c);
                *field = c.to_hex();
                Change::None
            }
            Message::Apply => {
                let Some(draft) = self.draft.take() else {
                    return Change::None;
                };
                self.editing = None;
                let edits: Vec<Edit> = Role::ALL
                    .into_iter()
                    .filter(|r| draft.get(*r) != resolved.palette.get(*r))
                    .map(|r| Edit::set(&["theme", "palette", r.name()], draft.get(r).to_hex()))
                    .collect();
                if edits.is_empty() {
                    Change::None
                } else {
                    Change::Edits(edits)
                }
            }
            Message::Revert => {
                self.draft = None;
                self.editing = None;
                Change::None
            }
            Message::Reset(role) => {
                if let Some(d) = &mut self.draft {
                    // The edit goes; the theme's colour shows after reload.
                    d.set(role, resolved.palette.get(role));
                }
                self.editing = None;
                Change::Edits(vec![Edit::remove(&["theme", "palette", role.name()])])
            }
            Message::Overrides(open) => {
                self.overrides = open;
                Change::None
            }
            Message::Override(key, choice) => match choice {
                Choice::Default => Change::Edits(vec![Edit::remove(&key.path())]),
                Choice::Role(r) => Change::Edits(vec![Edit::set(&key.path(), r.name())]),
                Choice::Own => {
                    let current = key
                        .get(&config.theme.layer)
                        .map_or_else(|| resolved.palette.accent, |v| v.colour(&resolved.palette));
                    self.own.insert(key.path().join("."), current.to_hex());
                    Change::None
                }
            },
            Message::OwnColour(key, s) => {
                self.own.insert(key.path().join("."), s);
                Change::None
            }
            Message::OwnDone(key) => {
                let Some(typed) = self.own.get(&key.path().join(".")).cloned() else {
                    return Change::None;
                };
                match Rgba::parse(typed.trim()) {
                    Some(c) => {
                        self.own.remove(&key.path().join("."));
                        Change::Edits(vec![Edit::set(&key.path(), c.to_hex())])
                    }
                    None => self.fail("A colour is written #rrggbb.".into()),
                }
            }
            Message::BorderWidth(w) => Change::Edits(vec![Edit::set_or_default(
                &["theme", "windows", "border-width"],
                i64::from(w),
                i64::from(theme::BORDER_WIDTH),
            )]),
            Message::BorderStrength(n) => {
                let key = ["theme", "windows", WindowColour::FocusedBorder.name()];
                let role = config
                    .theme
                    .layer
                    .windows
                    .get(&WindowColour::FocusedBorder)
                    .and_then(|v| v.role())
                    .unwrap_or(Role::Accent);
                let n = n.min(100);
                let edit = if Value::Mix(role, n) == WindowColour::FocusedBorder.default_value() {
                    Edit::remove(&key)
                } else if n == 100 {
                    Edit::set(&key, role.name())
                } else {
                    Edit::set(&key, Value::Mix(role, n).to_string())
                };
                Change::Edits(vec![edit])
            }
            Message::Windows(key, value) => Change::Edits(vec![Edit::set_or_default(
                &["windows", key.name()],
                value,
                key.default_value(),
            )]),
            Message::Workspaces(m) => match self.workspaces.update(m) {
                Ok(edits) if edits.is_empty() => Change::None,
                Ok(edits) => {
                    self.error = None;
                    Change::Edits(edits)
                }
                Err(e) => self.fail(e),
            },
        }
    }

    fn fail(&mut self, e: String) -> Change {
        self.error = Some(e);
        Change::None
    }

    pub fn view<'a>(&'a self, config: &'a Config, resolved: &'a Resolved) -> Element<'a, Message> {
        let mut col = column![heading("Appearance")].spacing(16);
        if let Some(e) = &self.error {
            col = col.push(text(e.clone()).size(NOTE).style(text::danger));
        }
        col = col
            .push(self.grid())
            .push(self.light_dark(config))
            .push(self.manage(resolved))
            .push(self.colours(config, resolved))
            .push(windows_view(config))
            .push(self.workspaces.view(config).map(Message::Workspaces))
            .push(self.overrides_view(config, resolved));
        col.into()
    }

    fn grid(&self) -> Element<'_, Message> {
        let mut rows = Column::new().spacing(12);
        for chunk in self.themes.chunks(COLUMNS) {
            let mut r = Row::new().spacing(12);
            for e in chunk {
                r = r.push(cell(e));
            }
            rows = rows.push(r);
        }
        column![text("Theme").size(LABEL).style(text::secondary), rows]
            .spacing(8)
            .into()
    }

    fn light_dark<'a>(&'a self, config: &'a Config) -> Element<'a, Message> {
        let names = |v: Variant| -> Vec<String> {
            self.themes
                .iter()
                .filter(|e| e.usable() && e.variant == Some(v))
                .map(|e| e.name.clone())
                .collect()
        };
        column![
            setting(
                "Light theme",
                Some("What `theme toggle` switches to from a dark theme.".into()),
                pick_list(
                    names(Variant::Light),
                    Some(config.theme.light.clone()),
                    Message::Light
                )
                .width(200),
            ),
            setting(
                "Dark theme",
                None,
                pick_list(
                    names(Variant::Dark),
                    Some(config.theme.dark.clone()),
                    Message::Dark
                )
                .width(200),
            ),
            row![
                button(text("Switch light and dark").size(NOTE)).on_press(Message::ToggleNow),
                button(text("Theme panel").size(NOTE))
                    .style(button::secondary)
                    .on_press(Message::OpenPanel),
            ]
            .spacing(8),
        ]
        .spacing(10)
        .into()
    }

    fn manage<'a>(&'a self, resolved: &'a Resolved) -> Element<'a, Message> {
        let builtin = theme::is_builtin(&resolved.name);
        let mut r = row![
            button(text("Duplicate").size(NOTE))
                .style(button::secondary)
                .on_press(Message::Duplicate)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let Some(name) = &self.renaming {
            r = r
                .push(
                    text_input("new name", name)
                        .on_input(Message::RenameTo)
                        .on_submit(Message::RenameDone)
                        .size(NOTE)
                        .width(180),
                )
                .push(button(text("Rename").size(NOTE)).on_press(Message::RenameDone))
                .push(
                    button(text("Cancel").size(NOTE))
                        .style(button::text)
                        .on_press(Message::Cancel),
                );
        } else if self.deleting {
            r = r
                .push(
                    text(format!(
                        "Delete {}? ri3-dark takes its place.",
                        resolved.name
                    ))
                    .size(NOTE),
                )
                .push(
                    button(text("Delete").size(NOTE))
                        .style(button::danger)
                        .on_press(Message::DeleteSure),
                )
                .push(
                    button(text("Cancel").size(NOTE))
                        .style(button::text)
                        .on_press(Message::Cancel),
                );
        } else {
            r = r
                .push(
                    button(text("Rename").size(NOTE))
                        .style(button::secondary)
                        .on_press_maybe((!builtin).then_some(Message::Rename)),
                )
                .push(
                    button(text("Delete").size(NOTE))
                        .style(button::secondary)
                        .on_press_maybe((!builtin).then_some(Message::Delete)),
                );
        }
        r = r.push(
            button(text("Open folder").size(NOTE))
                .style(button::text)
                .on_press(Message::OpenFolder),
        );
        let note = if builtin {
            format!("{} is built in: duplicate it to change it.", resolved.name)
        } else {
            format!("{} is a file in themes/.", resolved.name)
        };
        column![r, text(note).size(NOTE).style(text::secondary)]
            .spacing(4)
            .into()
    }

    fn colours<'a>(&'a self, config: &'a Config, resolved: &'a Resolved) -> Element<'a, Message> {
        let palette = self.draft.unwrap_or(resolved.palette);
        let mut col = column![
            text("Colours").size(LABEL).style(text::secondary),
            text("Changed colours are kept in the config and win over the theme.")
                .size(NOTE)
                .style(text::secondary),
        ]
        .spacing(8);
        let mut grid = Column::new().spacing(6);
        for role in Role::ALL {
            let c = palette.get(role);
            let set = config.theme.layer.palette.contains_key(&role);
            let changed = c != resolved.palette.get(role);
            let mut line = row![
                swatch(c, 22.0),
                button(text(role.name()).size(NOTE))
                    .style(button::text)
                    .on_press(Message::EditRole(role))
                    .width(110),
                text(c.to_hex()).size(NOTE).width(90),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if changed {
                line = line.push(text("changed").size(NOTE).style(text::warning));
            } else if set {
                line = line.push(
                    button(text("Reset").size(NOTE))
                        .style(button::text)
                        .on_press(Message::Reset(role)),
                );
            }
            grid = grid.push(line);
            if let Some((r, field)) = &self.editing
                && *r == role
            {
                grid = grid.push(editor(c, field));
            }
        }
        let look = Look::of(&Resolved::new(
            &resolved.name,
            &theme::Layer {
                palette: Role::ALL.into_iter().map(|r| (r, palette.get(r))).collect(),
                ..config.theme.layer.clone()
            },
            resolved.font.clone(),
        ));
        col = col.push(
            row![grid.width(Length::Fill), preview(look, 260.0)]
                .spacing(16)
                .align_y(Alignment::Start),
        );
        for w in low_contrast(&palette) {
            col = col.push(warning(w));
        }
        if self.draft.is_some_and(|d| d != resolved.palette) {
            col = col.push(
                row![
                    button(text("Apply").size(NOTE)).on_press(Message::Apply),
                    button(text("Revert").size(NOTE))
                        .style(button::secondary)
                        .on_press(Message::Revert),
                ]
                .spacing(8),
            );
        }
        col.into()
    }

    fn overrides_view<'a>(
        &'a self,
        config: &'a Config,
        resolved: &'a Resolved,
    ) -> Element<'a, Message> {
        let toggle = button(
            text(if self.overrides {
                "▾ Overrides"
            } else {
                "▸ Overrides"
            })
            .size(LABEL),
        )
        .style(button::text)
        .on_press(Message::Overrides(!self.overrides));
        if !self.overrides {
            return toggle.into();
        }
        let layer = &config.theme.layer;
        let mut col = column![
            toggle,
            text("Each colour of a part: a palette colour, or one of its own.")
                .size(NOTE)
                .style(text::secondary),
            setting(
                "Border width",
                None,
                row![
                    slider(
                        0..=theme::BORDER_WIDTH_MAX,
                        resolved.windows.border_width,
                        Message::BorderWidth
                    )
                    .width(160),
                    text(format!("{} px", resolved.windows.border_width)).size(NOTE),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ),
        ]
        .spacing(8);
        if let Some(n) = focused_border_percent(layer) {
            col = col.push(setting(
                "Focused border",
                Some("How much of its colour; the rest is the background.".into()),
                row![
                    slider(0..=100u8, n, Message::BorderStrength).width(160),
                    text(format!("{n} %")).size(NOTE),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ));
        }
        col = col.push(text("Windows").size(LABEL));
        for w in WindowColour::ALL {
            col = col.push(self.override_row(Key::Window(w), w.name(), layer, resolved));
        }
        for part in Part::ALL {
            col = col.push(text(part_title(part)).size(LABEL));
            for r in Role::ALL {
                col = col.push(self.override_row(Key::Part(part, r), r.name(), layer, resolved));
            }
        }
        col.into()
    }

    fn override_row<'a>(
        &'a self,
        key: Key,
        label: &'a str,
        layer: &theme::Layer,
        resolved: &Resolved,
    ) -> Element<'a, Message> {
        let set = key.get(layer);
        let typing = self.own.get(&key.path().join("."));
        let choice = match (typing, set) {
            (Some(_), _) | (None, Some(Value::Colour(_))) => Choice::Own,
            (None, Some(Value::Role(r) | Value::Mix(r, _))) => Choice::Role(r),
            (None, None) => Choice::Default,
        };
        let shown = match key {
            Key::Window(w) => window_colour(&resolved.windows, w),
            Key::Part(p, r) => resolved.part(p).get(r),
        };
        let mut line = row![
            text(label).size(NOTE).width(150),
            swatch(shown, 16.0),
            pick_list(CHOICES, Some(choice), move |c| Message::Override(key, c))
                .text_size(NOTE)
                .width(140),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let (None, Some(Value::Mix(_, n))) = (typing, set) {
            line = line.push(text(format!("{n} %")).size(NOTE));
        }
        if choice == Choice::Own {
            let value = typing.cloned().unwrap_or_else(|| shown.to_hex());
            line = line.push(
                text_input("#rrggbb", &value)
                    .on_input(move |s| Message::OwnColour(key, s))
                    .on_submit(Message::OwnDone(key))
                    .size(NOTE)
                    .width(100),
            );
        }
        line.into()
    }
}

/// The percent of its role the focused border has; `None` for a colour
/// of its own.
fn focused_border_percent(layer: &theme::Layer) -> Option<u8> {
    let value = layer
        .windows
        .get(&WindowColour::FocusedBorder)
        .copied()
        .unwrap_or(WindowColour::FocusedBorder.default_value());
    match value {
        Value::Colour(_) => None,
        Value::Role(_) => Some(100),
        Value::Mix(_, n) => Some(n),
    }
}

fn part_title(part: Part) -> &'static str {
    match part {
        Part::Bar => "Status bar",
        Part::Panels => "Panels and windows of ri3",
        Part::Lock => "Lock screen",
    }
}

fn window_colour(w: &theme::Windows, c: WindowColour) -> Rgba {
    match c {
        WindowColour::FocusedBorder => w.focused_border,
        WindowColour::UnfocusedBorder => w.unfocused_border,
        WindowColour::UrgentBorder => w.urgent_border,
        WindowColour::FocusedTitle => w.focused_title,
        WindowColour::FocusedTitleText => w.focused_title_text,
        WindowColour::Title => w.title,
        WindowColour::TitleText => w.title_text,
    }
}

fn swatch<'a, M: 'a>(c: Rgba, side: f32) -> Element<'a, M> {
    container(iced::widget::Space::new())
        .width(Length::Fixed(side))
        .height(Length::Fixed(side))
        .style(move |t: &iced::Theme| container::Style {
            background: Some(Background::Color(ri3_ui::color(c))),
            border: Border {
                color: t.palette().text,
                width: 0.5,
                radius: 3.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// The editor of one colour: its hex field and sliders.
fn editor<'a>(c: Rgba, field: &'a str) -> Element<'a, Message> {
    let hsl = Hsl::of(c);
    let slide = |label: &'a str, channel: Channel, range: std::ops::RangeInclusive<f32>, v: f32| {
        row![
            text(label).size(NOTE).width(80),
            slider(range, v, move |v| Message::Slide(channel, v))
                .step(if channel == Channel::Hue {
                    1.0_f32
                } else {
                    0.01_f32
                })
                .width(220),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    };
    container(
        column![
            row![
                text("Hex").size(NOTE).width(80),
                text_input("#rrggbb", field)
                    .on_input(Message::Hex)
                    .on_submit(Message::HexDone)
                    .size(NOTE)
                    .width(120),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            slide("Hue", Channel::Hue, 0.0..=360.0, hsl.h),
            slide("Saturation", Channel::Saturation, 0.0..=1.0, hsl.s),
            slide("Lightness", Channel::Lightness, 0.0..=1.0, hsl.l),
        ]
        .spacing(6),
    )
    .padding(10)
    .style(container::rounded_box)
    .into()
}

/// One theme in the grid: its preview, name, and light or dark.
fn cell(e: &Entry) -> Element<'_, Message> {
    let picture: Element<'_, Message> = match &e.palette {
        Some(p) => preview(Look::of_palette(p), CELL),
        None => container(
            text(e.error.clone().unwrap_or_default())
                .size(NOTE)
                .style(text::danger),
        )
        .width(Length::Fixed(CELL))
        .height(Length::Fixed(CELL * 0.6))
        .into(),
    };
    let label = match e.variant {
        Some(v) => format!("{} · {v}", e.name),
        None => e.name.clone(),
    };
    let current = e.current;
    let body = column![picture, text(label).size(NOTE)].spacing(4);
    button(body)
        .padding(4)
        .style(move |t: &iced::Theme, status| {
            let p = t.extended_palette();
            let mut s = button::text(t, status);
            s.border = Border {
                color: if current {
                    p.primary.base.color
                } else {
                    iced::Color::TRANSPARENT
                },
                width: 2.0,
                radius: 6.0.into(),
            };
            s
        })
        .on_press_maybe(e.usable().then(|| Message::Pick(e.name.clone())))
        .into()
}

// ---- theme files -------------------------------------------------------------

fn need_dir(dir: Option<&Path>) -> Result<&Path, String> {
    dir.ok_or_else(|| "there is no config directory for themes".to_owned())
}

fn write_theme(dir: Option<&Path>, name: &str, text: &str) -> Result<(), String> {
    let dir = need_dir(dir)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = theme::file(dir, name);
    // Never over another theme.
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn rename_theme(dir: Option<&Path>, old: &str, new: &str, themes: &[Entry]) -> Result<(), String> {
    if !theme::valid_name(new) {
        return Err(format!(
            "`{new}` cannot be a theme name: use letters, digits, `-` and `_`"
        ));
    }
    if theme::is_builtin(old) {
        return Err(format!("{old} is built in and cannot be renamed"));
    }
    if themes.iter().any(|e| e.name == new) {
        return Err(format!("there is a theme named {new} already"));
    }
    let dir = need_dir(dir)?;
    let (from, to): (PathBuf, PathBuf) = (theme::file(dir, old), theme::file(dir, new));
    std::fs::rename(&from, &to).map_err(|e| format!("cannot rename {}: {e}", from.display()))
}

fn delete_theme(dir: Option<&Path>, name: &str) -> Result<(), String> {
    let path = theme::file(need_dir(dir)?, name);
    std::fs::remove_file(&path).map_err(|e| format!("cannot delete {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_round_trips() {
        for c in [
            Rgba::hex(0x5e9ee6),
            Rgba::hex(0x1c1f24),
            Rgba::hex(0xffffff),
            Rgba::hex(0),
            Rgba::hex(0xe5c07b),
        ] {
            assert_eq!(Hsl::of(c).rgba(255), c, "{c}");
        }
        let red = Hsl::of(Rgba::hex(0xff0000));
        assert!((red.h - 0.0).abs() < 0.01 && (red.s - 1.0).abs() < 0.01);
    }

    #[test]
    fn copies_get_a_free_name() {
        let mut list = theme::list(None);
        assert_eq!(copy_name("nord", &list), "nord-copy");
        list.push(Entry {
            name: "nord-copy".into(),
            ..list[0].clone()
        });
        assert_eq!(copy_name("nord", &list), "nord-copy-2");
    }

    #[test]
    fn contrast_warnings() {
        assert!(low_contrast(&Theme::RI3_DARK).is_empty());
        let mut p = Theme::RI3_DARK;
        p.text = Rgba::hex(0x30333a);
        let w = low_contrast(&p);
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].starts_with("text on background"));
    }

    #[test]
    fn editing_applies_only_changed_roles_and_reset_removes() {
        let config = Config::default();
        let resolved = Resolved::default();
        let mut a = Appearance::default();
        a.update(Message::EditRole(Role::Accent), &config, &resolved, None);
        a.update(Message::Hex("#ff0000".into()), &config, &resolved, None);
        a.update(
            Message::Slide(Channel::Lightness, 0.5),
            &config,
            &resolved,
            None,
        );
        let Change::Edits(e) = a.update(Message::Apply, &config, &resolved, None) else {
            panic!("no edits");
        };
        assert_eq!(
            e,
            vec![Edit::set(&["theme", "palette", "accent"], "#ff0000")]
        );
        assert!(a.draft.is_none());
        let Change::Edits(e) = a.update(Message::Reset(Role::Accent), &config, &resolved, None)
        else {
            panic!("no edits");
        };
        assert_eq!(e, vec![Edit::remove(&["theme", "palette", "accent"])]);
        // Revert drops the draft.
        a.update(Message::EditRole(Role::Text), &config, &resolved, None);
        a.update(Message::Hex("#000000".into()), &config, &resolved, None);
        a.update(Message::Revert, &config, &resolved, None);
        assert!(matches!(
            a.update(Message::Apply, &config, &resolved, None),
            Change::None
        ));
    }

    #[test]
    fn window_borders_write_windows_keys() {
        let config = Config::default();
        let resolved = Resolved::default();
        let mut a = Appearance::default();
        let mut set = |key, v| match a.update(Message::Windows(key, v), &config, &resolved, None) {
            Change::Edits(e) => e,
            _ => Vec::new(),
        };
        assert_eq!(
            set(WindowsKey::Border, "normal"),
            vec![Edit::set(&["windows", "border"], "normal")]
        );
        assert_eq!(
            set(WindowsKey::FloatingBorder, "normal"),
            vec![Edit::remove(&["windows", "floating-border"])],
            "the default is not written"
        );
        assert_eq!(
            set(WindowsKey::HideEdgeBorders, "smart"),
            vec![Edit::set(&["windows", "hide-edge-borders"], "smart")]
        );
        assert_eq!(
            set(WindowsKey::MouseWarping, "none"),
            vec![Edit::set(&["windows", "mouse-warping"], "none")]
        );
        assert_eq!(
            set(WindowsKey::MouseWarping, "output"),
            vec![Edit::remove(&["windows", "mouse-warping"])]
        );
    }

    #[test]
    fn the_focused_border_strength_keeps_its_role() {
        let resolved = Resolved::default();
        let mut a = Appearance::default();
        let mut strength = |config: &Config, n| match a.update(
            Message::BorderStrength(n),
            config,
            &resolved,
            None,
        ) {
            Change::Edits(e) => e,
            _ => Vec::new(),
        };
        let key = ["theme", "windows", "focused-border"];
        let config = Config::default();
        assert_eq!(focused_border_percent(&config.theme.layer), Some(60));
        assert_eq!(strength(&config, 40), vec![Edit::set(&key, "accent 40%")]);
        assert_eq!(
            strength(&config, 60),
            vec![Edit::remove(&key)],
            "the default"
        );
        assert_eq!(strength(&config, 100), vec![Edit::set(&key, "accent")]);
        let config = Config::parse("[theme.windows]\nfocused-border = \"text\"\n").unwrap();
        assert_eq!(focused_border_percent(&config.theme.layer), Some(100));
        assert_eq!(strength(&config, 60), vec![Edit::set(&key, "text 60%")]);
        let config = Config::parse("[theme.windows]\nfocused-border = \"#ff0000\"\n").unwrap();
        assert_eq!(focused_border_percent(&config.theme.layer), None);
    }

    #[test]
    fn overrides_write_roles_and_colours() {
        let config = Config::default();
        let resolved = Resolved::default();
        let mut a = Appearance::default();
        let key = Key::Part(Part::Bar, Role::Background);
        let Change::Edits(e) = a.update(
            Message::Override(key, Choice::Role(Role::Surface)),
            &config,
            &resolved,
            None,
        ) else {
            panic!()
        };
        assert_eq!(
            e,
            vec![Edit::set(&["theme", "bar", "background"], "surface")]
        );
        a.update(
            Message::Override(key, Choice::Own),
            &config,
            &resolved,
            None,
        );
        a.update(
            Message::OwnColour(key, "#000000".into()),
            &config,
            &resolved,
            None,
        );
        let Change::Edits(e) = a.update(Message::OwnDone(key), &config, &resolved, None) else {
            panic!()
        };
        assert_eq!(
            e,
            vec![Edit::set(&["theme", "bar", "background"], "#000000")]
        );
        let Change::Edits(e) = a.update(
            Message::Override(key, Choice::Default),
            &config,
            &resolved,
            None,
        ) else {
            panic!()
        };
        assert_eq!(e, vec![Edit::remove(&["theme", "bar", "background"])]);
    }

    #[test]
    fn theme_files_are_duplicated_renamed_and_deleted() {
        let dir = std::env::temp_dir().join(format!("ri3-appearance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let themes = dir.join("themes");
        let config = Config::default();
        let resolved = Resolved::default();
        let mut a = Appearance::default();
        a.set_themes(theme::list(Some(&themes)));
        let c = a.update(Message::Duplicate, &config, &resolved, Some(&themes));
        assert!(
            matches!(c, Change::Command(ref s) if s == "theme ri3-dark-copy save"),
            "{c:?}"
        );
        assert!(themes.join("ri3-dark-copy.toml").exists());
        assert!(theme::load("ri3-dark-copy", Some(&themes)).is_ok());

        let copy = Resolved {
            name: "ri3-dark-copy".into(),
            ..Resolved::default()
        };
        a.set_themes(theme::list(Some(&themes)));
        a.update(Message::Rename, &config, &copy, Some(&themes));
        a.update(
            Message::RenameTo("bad name".into()),
            &config,
            &copy,
            Some(&themes),
        );
        a.update(Message::RenameDone, &config, &copy, Some(&themes));
        assert!(
            a.error
                .as_deref()
                .unwrap()
                .contains("cannot be a theme name")
        );
        a.update(
            Message::RenameTo("mine".into()),
            &config,
            &copy,
            Some(&themes),
        );
        let c = a.update(Message::RenameDone, &config, &copy, Some(&themes));
        assert!(matches!(c, Change::Command(ref s) if s == "theme mine save"));
        assert!(themes.join("mine.toml").exists());

        let mine = Resolved {
            name: "mine".into(),
            ..Resolved::default()
        };
        a.update(Message::Delete, &config, &mine, Some(&themes));
        let c = a.update(Message::DeleteSure, &config, &mine, Some(&themes));
        assert!(matches!(c, Change::Command(ref s) if s == "theme ri3-dark save"));
        assert!(!themes.join("mine.toml").exists());
        // Built-in themes are never renamed or deleted.
        a.update(Message::Delete, &config, &resolved, Some(&themes));
        assert!(matches!(
            a.update(Message::DeleteSure, &config, &resolved, Some(&themes)),
            Change::None
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
