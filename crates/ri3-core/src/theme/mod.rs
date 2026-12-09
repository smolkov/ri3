//! Themes (`spec/theme.md`, RFC 0010): the palette, the overrides of
//! each part, the built-in themes and theme files, and resolving them
//! into the colours everything draws with.
//!
//! A theme is read as a [`Layer`]: the `[theme.*]` tables, each key
//! optional. The resolved theme is the built-in `ri3-dark` palette, then
//! the theme's layer, then the config's layer, then the overrides filled
//! in from the palette.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use toml::Spanned;

use crate::config::{ConfigError, Font};

#[cfg(test)]
mod tests;

/// A colour as red, green, blue and alpha, each 0–255.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    /// From `0xRRGGBB`, fully opaque.
    pub const fn hex(rgb: u32) -> Self {
        Self((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
    }

    /// Each channel as 0.0–1.0, for renderers.
    pub fn to_f32(self) -> [f32; 4] {
        [self.0, self.1, self.2, self.3].map(|c| f32::from(c) / 255.0)
    }

    /// `#rrggbb` or `#rrggbbaa`, either case.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let channel = |i: usize| {
            digits
                .get(i..i + 2)
                .and_then(|d| u8::from_str_radix(d, 16).ok())
        };
        Some(Self(
            channel(0)?,
            channel(2)?,
            channel(4)?,
            if digits.len() == 8 { channel(6)? } else { 255 },
        ))
    }

    /// `#rrggbb` when opaque, else `#rrggbbaa`.
    pub fn to_hex(self) -> String {
        if self.3 == 255 {
            format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.0, self.1, self.2, self.3)
        }
    }

    /// `percent` of `self` and the rest of `other`, per channel and
    /// rounded; alpha mixes the same way. `percent` over 100 counts as 100.
    pub fn mix(self, other: Self, percent: u8) -> Self {
        let p = u32::from(percent.min(100));
        let ch = |a: u8, b: u8| {
            let v = (u32::from(a) * p + u32::from(b) * (100 - p) + 50) / 100;
            u8::try_from(v).unwrap_or(u8::MAX)
        };
        Self(
            ch(self.0, other.0),
            ch(self.1, other.1),
            ch(self.2, other.2),
            ch(self.3, other.3),
        )
    }

    /// The WCAG relative luminance, 0 (black) to 1 (white); alpha is
    /// ignored.
    pub fn luminance(self) -> f64 {
        let lin = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.0) + 0.7152 * lin(self.1) + 0.0722 * lin(self.2)
    }

    /// The WCAG contrast ratio of two colours, 1 to 21.
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

impl fmt::Display for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for Rgba {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("bad colour `{text}`")))
    }
}

/// The eight palette roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Background,
    Surface,
    Text,
    TextMuted,
    Accent,
    Urgent,
    Warning,
    Success,
}

impl Role {
    pub const ALL: [Self; 8] = [
        Self::Background,
        Self::Surface,
        Self::Text,
        Self::TextMuted,
        Self::Accent,
        Self::Urgent,
        Self::Warning,
        Self::Success,
    ];

    /// The name in the config: `text-muted`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Surface => "surface",
            Self::Text => "text",
            Self::TextMuted => "text-muted",
            Self::Accent => "accent",
            Self::Urgent => "urgent",
            Self::Warning => "warning",
            Self::Success => "success",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A palette: one colour per [`Role`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Theme {
    pub background: Rgba,
    pub surface: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub urgent: Rgba,
    pub warning: Rgba,
    pub success: Rgba,
}

impl Theme {
    /// The default theme's palette.
    pub const RI3_DARK: Self = Self {
        background: Rgba::hex(0x1c1f24),
        surface: Rgba::hex(0x2a2e35),
        text: Rgba::hex(0xd8dee9),
        text_muted: Rgba::hex(0x8a919c),
        accent: Rgba::hex(0x5e9ee6),
        urgent: Rgba::hex(0xe06c75),
        warning: Rgba::hex(0xe5c07b),
        success: Rgba::hex(0x98c379),
    };

    pub const fn get(&self, role: Role) -> Rgba {
        match role {
            Role::Background => self.background,
            Role::Surface => self.surface,
            Role::Text => self.text,
            Role::TextMuted => self.text_muted,
            Role::Accent => self.accent,
            Role::Urgent => self.urgent,
            Role::Warning => self.warning,
            Role::Success => self.success,
        }
    }

    pub const fn set(&mut self, role: Role, c: Rgba) {
        match role {
            Role::Background => self.background = c,
            Role::Surface => self.surface = c,
            Role::Text => self.text = c,
            Role::TextMuted => self.text_muted = c,
            Role::Accent => self.accent = c,
            Role::Urgent => self.urgent = c,
            Role::Warning => self.warning = c,
            Role::Success => self.success = c,
        }
    }

    /// Light or dark, by the background's luminance.
    pub fn variant(&self) -> Variant {
        if self.background.luminance() > 0.5 {
            Variant::Light
        } else {
            Variant::Dark
        }
    }

    /// The palette with a layer's colours on top.
    fn with(mut self, colours: &BTreeMap<Role, Rgba>) -> Self {
        for (role, c) in colours {
            self.set(*role, *c);
        }
        self
    }

    /// The palette of a part: this palette with the part's overrides,
    /// whose role names mean this palette's colours.
    fn part(&self, overrides: &BTreeMap<Role, Value>) -> Self {
        let mut out = *self;
        for (role, v) in overrides {
            out.set(*role, v.colour(self));
        }
        out
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::RI3_DARK
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Light,
    #[default]
    Dark,
}

impl fmt::Display for Variant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Light => "light",
            Self::Dark => "dark",
        })
    }
}

/// An override's value: a colour, a role of the palette, or a role
/// mixed with the palette's `background` (`"accent 60%"`, RFC 0017).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Colour(Rgba),
    Role(Role),
    /// That percent of the role, the rest `background`; 0 to 100.
    Mix(Role, u8),
}

impl Value {
    pub fn parse(text: &str) -> Option<Self> {
        Rgba::parse(text)
            .map(Self::Colour)
            .or_else(|| Role::from_name(text).map(Self::Role))
            .or_else(|| Self::parse_mix(text))
    }

    /// `<role> <n>%`, `n` 0 to 100, any role but `background`.
    fn parse_mix(text: &str) -> Option<Self> {
        let (role, percent) = text.split_once(' ')?;
        let role = Role::from_name(role).filter(|r| *r != Role::Background)?;
        let digits = percent.trim_start().strip_suffix('%')?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u8 = digits.parse().ok().filter(|n| *n <= 100)?;
        Some(Self::Mix(role, n))
    }

    pub fn colour(self, palette: &Theme) -> Rgba {
        match self {
            Self::Colour(c) => c,
            Self::Role(r) => palette.get(r),
            Self::Mix(r, n) => palette.get(r).mix(palette.background, n),
        }
    }

    /// The role it names, alone or mixed.
    pub const fn role(self) -> Option<Role> {
        match self {
            Self::Colour(_) => None,
            Self::Role(r) | Self::Mix(r, _) => Some(r),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Colour(c) => c.fmt(f),
            Self::Role(r) => r.fmt(f),
            Self::Mix(r, n) => write!(f, "{r} {n}%"),
        }
    }
}

/// The colours of `[theme.windows]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WindowColour {
    FocusedBorder,
    UnfocusedBorder,
    UrgentBorder,
    FocusedTitle,
    FocusedTitleText,
    Title,
    TitleText,
}

impl WindowColour {
    pub const ALL: [Self; 7] = [
        Self::FocusedBorder,
        Self::UnfocusedBorder,
        Self::UrgentBorder,
        Self::FocusedTitle,
        Self::FocusedTitleText,
        Self::Title,
        Self::TitleText,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::FocusedBorder => "focused-border",
            Self::UnfocusedBorder => "unfocused-border",
            Self::UrgentBorder => "urgent-border",
            Self::FocusedTitle => "focused-title",
            Self::FocusedTitleText => "focused-title-text",
            Self::Title => "title",
            Self::TitleText => "title-text",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == name)
    }

    /// The value it takes when not set (`spec/theme.md`).
    pub const fn default_value(self) -> Value {
        match self {
            Self::FocusedBorder => Value::Mix(Role::Accent, FOCUSED_BORDER_PERCENT),
            _ => Value::Role(self.default_role()),
        }
    }

    /// The role its default is made of (`spec/theme.md`).
    pub const fn default_role(self) -> Role {
        match self {
            Self::FocusedBorder | Self::FocusedTitle => Role::Accent,
            Self::UnfocusedBorder | Self::Title => Role::Surface,
            Self::UrgentBorder => Role::Urgent,
            Self::FocusedTitleText => Role::Background,
            Self::TitleText => Role::TextMuted,
        }
    }
}

/// How much of `accent` the focused border has by default, the rest
/// `background` (RFC 0017).
pub const FOCUSED_BORDER_PERCENT: u8 = 60;

/// The border width when not set, in logical pixels.
pub const BORDER_WIDTH: u32 = 2;
pub const BORDER_WIDTH_MAX: u32 = 20;

/// Window borders and title bars, resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Windows {
    pub border_width: u32,
    pub focused_border: Rgba,
    pub unfocused_border: Rgba,
    pub urgent_border: Rgba,
    pub focused_title: Rgba,
    pub focused_title_text: Rgba,
    pub title: Rgba,
    pub title_text: Rgba,
}

impl Windows {
    fn resolve(palette: &Theme, layer: &Layer) -> Self {
        let get = |w: WindowColour| {
            layer
                .windows
                .get(&w)
                .copied()
                .unwrap_or(w.default_value())
                .colour(palette)
        };
        Self {
            border_width: layer.border_width.unwrap_or(BORDER_WIDTH),
            focused_border: get(WindowColour::FocusedBorder),
            unfocused_border: get(WindowColour::UnfocusedBorder),
            urgent_border: get(WindowColour::UrgentBorder),
            focused_title: get(WindowColour::FocusedTitle),
            focused_title_text: get(WindowColour::FocusedTitleText),
            title: get(WindowColour::Title),
            title_text: get(WindowColour::TitleText),
        }
    }
}

impl Default for Windows {
    fn default() -> Self {
        Self::resolve(&Theme::default(), &Layer::default())
    }
}

/// A part of `ri3` with a palette of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Bar,
    Panels,
    Lock,
}

impl Part {
    pub const ALL: [Self; 3] = [Self::Bar, Self::Panels, Self::Lock];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Panels => "panels",
            Self::Lock => "lock",
        }
    }
}

/// The `[theme.*]` tables of a theme file or the config, each key
/// optional. Later layers win key by key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layer {
    pub palette: BTreeMap<Role, Rgba>,
    pub border_width: Option<u32>,
    pub windows: BTreeMap<WindowColour, Value>,
    pub bar: BTreeMap<Role, Value>,
    pub panels: BTreeMap<Role, Value>,
    pub lock: BTreeMap<Role, Value>,
}

impl Layer {
    /// `self` with `top`'s keys on top.
    pub fn over(&self, top: &Self) -> Self {
        let mut out = self.clone();
        out.palette.extend(&top.palette);
        out.border_width = top.border_width.or(self.border_width);
        out.windows.extend(&top.windows);
        out.bar.extend(&top.bar);
        out.panels.extend(&top.panels);
        out.lock.extend(&top.lock);
        out
    }

    pub const fn part(&self, part: Part) -> &BTreeMap<Role, Value> {
        match part {
            Part::Bar => &self.bar,
            Part::Panels => &self.panels,
            Part::Lock => &self.lock,
        }
    }

    pub const fn part_mut(&mut self, part: Part) -> &mut BTreeMap<Role, Value> {
        match part {
            Part::Bar => &mut self.bar,
            Part::Panels => &mut self.panels,
            Part::Lock => &mut self.lock,
        }
    }

    /// The palette of a theme that is only this layer.
    pub fn palette(&self) -> Theme {
        Theme::default().with(&self.palette)
    }
}

/// A theme ready to draw with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resolved {
    pub name: String,
    pub variant: Variant,
    pub palette: Theme,
    pub windows: Windows,
    pub bar: Theme,
    pub panels: Theme,
    pub lock: Theme,
    pub font: Font,
}

impl Resolved {
    pub fn new(name: &str, layer: &Layer, font: Font) -> Self {
        let palette = layer.palette();
        Self {
            name: name.to_owned(),
            variant: palette.variant(),
            windows: Windows::resolve(&palette, layer),
            bar: palette.part(&layer.bar),
            panels: palette.part(&layer.panels),
            lock: palette.part(&layer.lock),
            palette,
            font,
        }
    }

    pub const fn part(&self, part: Part) -> &Theme {
        match part {
            Part::Bar => &self.bar,
            Part::Panels => &self.panels,
            Part::Lock => &self.lock,
        }
    }
}

impl Default for Resolved {
    fn default() -> Self {
        Self::new(DEFAULT, &Layer::default(), Font::default())
    }
}

// ---- built-in themes and theme files ---------------------------------------

/// The default theme.
pub const DEFAULT: &str = "ri3-dark";
pub const DEFAULT_LIGHT: &str = "ri3-light";
pub const DEFAULT_DARK: &str = "ri3-dark";

/// The built-in themes, in the order they are listed.
pub const BUILTIN: &[(&str, &str)] = &[
    ("ri3-dark", include_str!("themes/ri3-dark.toml")),
    ("ri3-light", include_str!("themes/ri3-light.toml")),
    ("atom-one-dark", include_str!("themes/atom-one-dark.toml")),
    ("flexoki-dark", include_str!("themes/flexoki-dark.toml")),
    ("flexoki-light", include_str!("themes/flexoki-light.toml")),
    (
        "material-oceanic",
        include_str!("themes/material-oceanic.toml"),
    ),
    ("monokai", include_str!("themes/monokai.toml")),
    ("nightfox", include_str!("themes/nightfox.toml")),
    ("nord", include_str!("themes/nord.toml")),
    ("one-light", include_str!("themes/one-light.toml")),
    ("solarized-dark", include_str!("themes/solarized-dark.toml")),
    ("tokyo-night", include_str!("themes/tokyo-night.toml")),
];

pub fn is_builtin(name: &str) -> bool {
    BUILTIN.iter().any(|(n, _)| *n == name)
}

/// Whether `name` can be a theme file's name: letters, digits, `-`, `_`.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The theme files' directory, next to the config file.
pub fn dir(config: &Path) -> Option<PathBuf> {
    config.parent().map(|d| d.join("themes"))
}

/// A theme file's path.
pub fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.toml"))
}

/// Reads a theme file's text. `warnings` gets the keys a theme file
/// cannot set.
pub fn parse_file(text: &str, warnings: &mut Vec<String>) -> Result<Layer, ConfigError> {
    #[derive(Deserialize, Default)]
    #[serde(default, deny_unknown_fields)]
    struct File {
        theme: RawTheme,
    }
    let raw: File = toml::from_str(text).map_err(|e| ConfigError {
        line: e.span().map(|s| crate::config::line_of(text, &s)),
        message: e.message().trim().to_owned(),
        ..Default::default()
    })?;
    for (key, set) in [
        ("name", raw.theme.name.is_some()),
        ("light", raw.theme.light.is_some()),
        ("dark", raw.theme.dark.is_some()),
        ("font", raw.theme.font.is_some()),
    ] {
        if set {
            warnings.push(format!(
                "`{key}` in a theme file is ignored; it belongs in the config"
            ));
        }
    }
    raw.theme.layer(text, warnings)
}

/// The layer of the theme `name`: built in, or the file in `dir`.
pub fn load(name: &str, dir: Option<&Path>) -> Result<Layer, String> {
    if let Some((_, text)) = BUILTIN.iter().find(|(n, _)| *n == name) {
        return parse_file(text, &mut Vec::new()).map_err(|e| e.to_string());
    }
    if !valid_name(name) {
        return Err(format!("`{name}` is not a theme name"));
    }
    let Some(dir) = dir else {
        return Err(format!("no theme `{name}`"));
    };
    let path = file(dir, name);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("no theme `{name}` (built in or {})", path.display())
        } else {
            format!("cannot read {}: {e}", path.display())
        }
    })?;
    parse_file(&text, &mut Vec::new()).map_err(|e| format!("{}: {e}", path.display()))
}

/// A theme file's text holding `palette`, as *Duplicate* writes it.
pub fn file_text(comment: &str, palette: &Theme) -> String {
    let mut out = format!("# {comment}\n\n[theme.palette]\n");
    for r in Role::ALL {
        out.push_str(&format!("{:<10} = \"{}\"\n", r.name(), palette.get(r)));
    }
    out
}

/// One theme of the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub builtin: bool,
    /// `None` for a theme that fails to load.
    pub variant: Option<Variant>,
    pub palette: Option<Theme>,
    /// Why it cannot be applied.
    pub error: Option<String>,
    /// The theme being shown.
    #[serde(default)]
    pub current: bool,
}

impl Entry {
    pub const fn usable(&self) -> bool {
        self.error.is_none()
    }
}

/// Every theme: the built-in ones in their order, then the files in
/// `dir` sorted by name. `dir` is read fresh each time.
pub fn list(dir: Option<&Path>) -> Vec<Entry> {
    let mut out: Vec<Entry> = BUILTIN
        .iter()
        .map(|(name, text)| entry(name, true, parse_file(text, &mut Vec::new())))
        .collect();
    let mut files: Vec<(String, PathBuf)> = dir
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension()? != "toml" {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_owned();
            valid_name(&name).then_some((name, path))
        })
        .collect();
    files.sort();
    for (name, path) in files {
        if is_builtin(&name) {
            out.push(Entry {
                name,
                builtin: false,
                variant: None,
                palette: None,
                error: Some(format!(
                    "{} has the name of a built-in theme",
                    path.display()
                )),
                current: false,
            });
            continue;
        }
        let layer = std::fs::read_to_string(&path)
            .map_err(|e| ConfigError {
                line: None,
                message: e.to_string(),
                ..Default::default()
            })
            .and_then(|t| parse_file(&t, &mut Vec::new()));
        out.push(entry(&name, false, layer));
    }
    out
}

fn entry(name: &str, builtin: bool, layer: Result<Layer, ConfigError>) -> Entry {
    match layer {
        Ok(l) => {
            let palette = l.palette();
            Entry {
                name: name.to_owned(),
                builtin,
                variant: Some(palette.variant()),
                palette: Some(palette),
                error: None,
                current: false,
            }
        }
        Err(e) => Entry {
            name: name.to_owned(),
            builtin,
            variant: None,
            palette: None,
            error: Some(e.to_string()),
            current: false,
        },
    }
}

/// The theme `step` places after `current` among those that load, around
/// the end.
pub fn step(list: &[Entry], current: &str, forward: bool) -> Option<String> {
    let usable: Vec<&Entry> = list.iter().filter(|e| e.usable()).collect();
    let n = usable.len();
    if n == 0 {
        return None;
    }
    let at = usable.iter().position(|e| e.name == current);
    let next = match (at, forward) {
        (Some(i), true) => (i + 1) % n,
        (Some(i), false) => (i + n - 1) % n,
        (None, true) => 0,
        (None, false) => n - 1,
    };
    usable.get(next).map(|e| e.name.clone())
}

// ---- `[theme]` in the config -------------------------------------------------

/// `[theme]` of the config.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeConfig {
    pub name: String,
    /// Where `name` is in the config, for errors.
    pub name_line: Option<usize>,
    /// What `theme toggle` switches between.
    pub light: String,
    pub dark: String,
    pub font: Font,
    /// The config's own tables, on top of the theme's.
    pub layer: Layer,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            name: DEFAULT.into(),
            name_line: None,
            light: DEFAULT_LIGHT.into(),
            dark: DEFAULT_DARK.into(),
            font: Font::default(),
            layer: Layer::default(),
        }
    }
}

impl ThemeConfig {
    /// The theme `name` (the config's when `None`) with the config's
    /// tables on top.
    pub fn resolve(&self, name: Option<&str>, dir: Option<&Path>) -> Result<Resolved, String> {
        let name = name.unwrap_or(&self.name);
        let base = load(name, dir)?;
        Ok(Resolved::new(
            name,
            &base.over(&self.layer),
            self.font.clone(),
        ))
    }

    /// The theme `theme toggle` goes to from a theme of `variant`.
    pub fn toggled(&self, variant: Variant) -> &str {
        match variant {
            Variant::Light => &self.dark,
            Variant::Dark => &self.light,
        }
    }
}

/// `[theme]` as written, in the config or a theme file.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct RawTheme {
    name: Option<Spanned<String>>,
    light: Option<Spanned<String>>,
    dark: Option<Spanned<String>>,
    font: Option<Spanned<String>>,
    palette: BTreeMap<String, Spanned<String>>,
    windows: BTreeMap<String, Spanned<toml::Value>>,
    bar: BTreeMap<String, Spanned<String>>,
    panels: BTreeMap<String, Spanned<String>>,
    lock: BTreeMap<String, Spanned<String>>,
}

impl RawTheme {
    pub(crate) fn build(
        self,
        text: &str,
        warnings: &mut Vec<String>,
    ) -> Result<ThemeConfig, ConfigError> {
        let at = |span: Range<usize>, message: String| ConfigError {
            line: Some(crate::config::line_of(text, &span)),
            message,
            ..Default::default()
        };
        let d = ThemeConfig::default();
        let name_of = |v: &Option<Spanned<String>>, key: &str, default: &str| match v {
            None => Ok(default.to_owned()),
            Some(n) if valid_name(n.get_ref().trim()) => Ok(n.get_ref().trim().to_owned()),
            Some(n) => Err(at(
                n.span(),
                format!(
                    "theme {key} `{}` is not a theme name (letters, digits, `-` and `_`)",
                    n.get_ref()
                ),
            )),
        };
        let name = name_of(&self.name, "name", &d.name)?;
        let light = name_of(&self.light, "light", &d.light)?;
        let dark = name_of(&self.dark, "dark", &d.dark)?;
        let name_line = self
            .name
            .as_ref()
            .map(|n| crate::config::line_of(text, &n.span()));
        let font = match &self.font {
            None => d.font,
            Some(f) => Font::parse(f.get_ref()).map_err(|m| at(f.span(), m))?,
        };
        Ok(ThemeConfig {
            name,
            name_line,
            light,
            dark,
            font,
            layer: self.layer(text, warnings)?,
        })
    }

    fn layer(self, text: &str, warnings: &mut Vec<String>) -> Result<Layer, ConfigError> {
        let at = |span: Range<usize>, message: String| ConfigError {
            line: Some(crate::config::line_of(text, &span)),
            message,
            ..Default::default()
        };
        let role = |key: &str, span: Range<usize>, table: &str| {
            Role::from_name(key).ok_or_else(|| {
                at(
                    span,
                    format!(
                        "`{key}` in `[theme.{table}]` is not a palette role; use one of {}",
                        role_names()
                    ),
                )
            })
        };
        let mut layer = Layer::default();
        for (key, v) in self.palette {
            let r = role(&key, v.span(), "palette")?;
            let c = Rgba::parse(v.get_ref().trim()).ok_or_else(|| {
                at(
                    v.span(),
                    format!(
                        "`{}` for `{key}` is not a colour; palette colours are `#rrggbb` or `#rrggbbaa`",
                        v.get_ref()
                    ),
                )
            })?;
            layer.palette.insert(r, c);
        }
        let value = |key: &str, v: &Spanned<String>| {
            Value::parse(v.get_ref().trim()).ok_or_else(|| {
                at(
                    v.span(),
                    format!(
                        "`{}` for `{key}` is not a colour (`#rrggbb`, `#rrggbbaa`), a palette role, or a role and a percent of it (`accent 60%`)",
                        v.get_ref()
                    ),
                )
            })
        };
        for (key, v) in self.windows {
            let span = v.span();
            match key.as_str() {
                "border-width" => {
                    let w = v
                        .get_ref()
                        .as_integer()
                        .and_then(|w| u32::try_from(w).ok())
                        .filter(|w| *w <= BORDER_WIDTH_MAX)
                        .ok_or_else(|| {
                            at(
                                span,
                                format!(
                                    "border-width must be a number from 0 to {BORDER_WIDTH_MAX} pixels"
                                ),
                            )
                        })?;
                    layer.border_width = Some(w);
                }
                "title-bar" => warnings.push(format!(
                    "line {}: `title-bar` in `[theme.windows]` is not supported yet and is ignored",
                    crate::config::line_of(text, &span)
                )),
                _ => {
                    let w = WindowColour::from_name(&key).ok_or_else(|| {
                        at(
                            span.clone(),
                            format!(
                                "`{key}` is not a key of `[theme.windows]`; use border-width or one of {}",
                                WindowColour::ALL.map(WindowColour::name).join(", ")
                            ),
                        )
                    })?;
                    let s = v.get_ref().as_str().ok_or_else(|| {
                        at(
                            span.clone(),
                            format!("`{key}` must be a colour or a role, in quotes"),
                        )
                    })?;
                    layer
                        .windows
                        .insert(w, value(&key, &Spanned::new(span.clone(), s.to_owned()))?);
                }
            }
        }
        for (part, table) in [
            (Part::Bar, self.bar),
            (Part::Panels, self.panels),
            (Part::Lock, self.lock),
        ] {
            for (key, v) in table {
                let r = role(&key, v.span(), part.name())?;
                let val = value(&key, &v)?;
                layer.part_mut(part).insert(r, val);
            }
        }
        Ok(layer)
    }
}

fn role_names() -> String {
    Role::ALL.map(Role::name).join(", ")
}
