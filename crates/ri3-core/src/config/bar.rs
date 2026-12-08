//! `[bar]`: the built-in status bar (RFC 0002), with the `network` and
//! `volume` blocks of RFC 0003.
//!
//! The same types are sent to the bar as JSON by `get_bar_config`, so the
//! bar reads exactly what `ri3` checked.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use toml::Spanned;

use super::workspaces::{DEFAULT_LABEL, WorkspaceLabel, check_label};
use super::{ConfigError, line_of};

pub const DEFAULT_HEIGHT: u32 = 26;
pub const HEIGHT_RANGE: std::ops::RangeInclusive<u32> = 16..=64;
pub const FONT_SIZE_RANGE: std::ops::RangeInclusive<f32> = 6.0..=32.0;
pub const DEFAULT_CLOCK_FORMAT: &str = "%a %d %b %H:%M";
pub const DEFAULT_INTERVAL: u64 = 5;
/// `[bar.workspaces] min-width`, in pixels.
pub const MIN_WIDTH_RANGE: std::ops::RangeInclusive<u32> = 0..=200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    #[default]
    Top,
    Bottom,
}

/// A font family and a size in points, written `"sans 10"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Font {
    pub family: String,
    pub size: f32,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: "sans".into(),
            size: 10.0,
        }
    }
}

impl Font {
    /// Parses `"<family> <size>"`; the size is after the last space.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (family, size) = text
            .rsplit_once(' ')
            .ok_or_else(|| format!("font `{text}` needs a family and a size, as in `sans 10`"))?;
        let family = family.trim();
        if family.is_empty() {
            return Err(format!("font `{text}` has no family"));
        }
        let size: f32 = size
            .parse()
            .map_err(|_| format!("font `{text}`: `{size}` is not a size in points"))?;
        if !FONT_SIZE_RANGE.contains(&size) {
            return Err(format!(
                "font `{text}`: the size must be from {} to {} points",
                FONT_SIZE_RANGE.start(),
                FONT_SIZE_RANGE.end()
            ));
        }
        Ok(Self {
            family: family.to_owned(),
            size,
        })
    }

    /// The size in pixels at scale 1 (96 dpi).
    pub fn pixels(&self) -> f32 {
        self.size * 96.0 / 72.0
    }

    /// About how tall a line of text is, in pixels.
    pub fn line_height(&self) -> f32 {
        self.pixels() * 1.2
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Block {
    Clock {
        format: String,
    },
    Battery,
    /// Wi-Fi state from NetworkManager; a click opens the Wi-Fi panel.
    Network,
    /// The default output's volume; a click opens the sound panel.
    Volume,
    Command {
        command: String,
        /// Seconds between runs.
        interval: u64,
        #[serde(rename = "on-click", default, skip_serializing_if = "Option::is_none")]
        on_click: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    pub enabled: bool,
    pub position: Position,
    pub height: u32,
    pub font: Font,
    /// The bar program.
    pub command: String,
    pub blocks: Vec<Block>,
    /// `[bar.workspaces]` and what the bar needs of `[workspace.<n>]`.
    #[serde(default)]
    pub workspaces: Workspaces,
}

/// How the bar labels workspaces (RFC 0016).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Workspaces {
    /// The label format of every workspace without its own.
    pub label: String,
    /// Pixels a workspace's button is at least wide.
    pub min_width: u32,
    /// `[workspace.<n>]` by number; JSON keys are the numbers as text.
    pub each: std::collections::BTreeMap<u8, WorkspaceLabel>,
}

impl Default for Workspaces {
    fn default() -> Self {
        Self {
            label: DEFAULT_LABEL.into(),
            min_width: 0,
            each: std::collections::BTreeMap::new(),
        }
    }
}

impl Workspaces {
    /// The label of workspace `num` by its own format or the shared one.
    pub fn label_of(&self, num: u8) -> String {
        let one = self.each.get(&num);
        let format = one.and_then(|w| w.label.as_deref()).unwrap_or(&self.label);
        let (name, icon) = one.map_or(("", ""), |w| (w.name.as_str(), w.icon.as_str()));
        super::workspaces::format_label(format, num, name, icon)
    }
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            enabled: true,
            position: Position::Top,
            height: DEFAULT_HEIGHT,
            font: Font::default(),
            command: "ri3-status".into(),
            blocks: vec![
                Block::Network,
                Block::Volume,
                Block::Battery,
                Block::Clock {
                    format: DEFAULT_CLOCK_FORMAT.into(),
                },
            ],
            workspaces: Workspaces::default(),
        }
    }
}

// ---- the section as written -----------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct RawBar {
    enabled: Option<bool>,
    position: Option<Position>,
    height: Option<Spanned<i64>>,
    font: Option<Spanned<String>>,
    command: Option<Spanned<String>>,
    blocks: Option<Vec<Spanned<RawBlock>>>,
    workspaces: RawWorkspaces,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RawWorkspaces {
    label: Option<Spanned<String>>,
    min_width: Option<Spanned<i64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawBlock {
    #[serde(rename = "type")]
    kind: String,
    format: Option<String>,
    command: Option<String>,
    interval: Option<i64>,
    on_click: Option<String>,
}

impl RawBar {
    /// Checks the section; `warnings` gets problems that still load.
    /// `font` is the theme's, which the bar takes when `font` is unset.
    pub(super) fn build(
        self,
        text: &str,
        font: &Font,
        warnings: &mut Vec<String>,
    ) -> Result<Bar, ConfigError> {
        let at = |span: Range<usize>, message: String| ConfigError {
            line: Some(line_of(text, &span)),
            message,
            ..Default::default()
        };
        let d = Bar::default();
        let height = match self.height {
            None => d.height,
            Some(h) => match u32::try_from(*h.get_ref()) {
                Ok(v) if HEIGHT_RANGE.contains(&v) => v,
                _ => {
                    return Err(at(
                        h.span(),
                        format!(
                            "bar height must be from {} to {} pixels, got {}",
                            HEIGHT_RANGE.start(),
                            HEIGHT_RANGE.end(),
                            h.get_ref()
                        ),
                    ));
                }
            },
        };
        let font = match self.font {
            None => font.clone(),
            Some(f) => Font::parse(f.get_ref()).map_err(|m| at(f.span(), m))?,
        };
        if font.line_height() > height as f32 {
            warnings.push(format!(
                "the bar font `{} {}` is taller than the bar ({height} pixels); text will be cut",
                font.family, font.size
            ));
        }
        let command = match self.command {
            None => d.command,
            Some(c) if c.get_ref().trim().is_empty() => {
                return Err(at(c.span(), "the bar `command` is empty".into()));
            }
            Some(c) => c.into_inner(),
        };
        let blocks = match self.blocks {
            None => d.blocks,
            Some(list) => list
                .into_iter()
                .map(|b| {
                    let span = b.span();
                    b.into_inner().build().map_err(|m| at(span, m))
                })
                .collect::<Result<_, _>>()?,
        };
        let label = match self.workspaces.label {
            None => d.workspaces.label,
            Some(l) => {
                check_label(l.get_ref()).map_err(|m| at(l.span(), m))?;
                l.into_inner()
            }
        };
        let min_width = match self.workspaces.min_width {
            None => d.workspaces.min_width,
            Some(w) => match u32::try_from(*w.get_ref()) {
                Ok(v) if MIN_WIDTH_RANGE.contains(&v) => v,
                _ => {
                    return Err(at(
                        w.span(),
                        format!(
                            "bar workspaces min-width must be from {} to {} pixels, got {}",
                            MIN_WIDTH_RANGE.start(),
                            MIN_WIDTH_RANGE.end(),
                            w.get_ref()
                        ),
                    ));
                }
            },
        };
        Ok(Bar {
            enabled: self.enabled.unwrap_or(d.enabled),
            position: self.position.unwrap_or(d.position),
            height,
            font,
            command,
            blocks,
            workspaces: Workspaces {
                label,
                min_width,
                each: std::collections::BTreeMap::new(),
            },
        })
    }
}

impl RawBlock {
    fn build(self) -> Result<Block, String> {
        let kind = self.kind.as_str();
        let extra = |key: &str, set: bool| {
            if set {
                Err(format!("a `{kind}` block has no `{key}`"))
            } else {
                Ok(())
            }
        };
        match kind {
            "clock" => {
                extra("command", self.command.is_some())?;
                extra("interval", self.interval.is_some())?;
                extra("on-click", self.on_click.is_some())?;
                let format = self.format.unwrap_or_else(|| DEFAULT_CLOCK_FORMAT.into());
                if format.trim().is_empty() {
                    return Err("the clock `format` is empty".into());
                }
                Ok(Block::Clock { format })
            }
            "battery" | "network" | "volume" => {
                extra("format", self.format.is_some())?;
                extra("command", self.command.is_some())?;
                extra("interval", self.interval.is_some())?;
                extra("on-click", self.on_click.is_some())?;
                Ok(match kind {
                    "battery" => Block::Battery,
                    "network" => Block::Network,
                    _ => Block::Volume,
                })
            }
            "command" => {
                extra("format", self.format.is_some())?;
                let command = self
                    .command
                    .filter(|c| !c.trim().is_empty())
                    .ok_or("a `command` block needs a `command`")?;
                let interval = match self.interval {
                    None => DEFAULT_INTERVAL,
                    Some(i) => u64::try_from(i)
                        .ok()
                        .filter(|&i| i >= 1)
                        .ok_or_else(|| format!("`interval` must be at least 1 second, got {i}"))?,
                };
                Ok(Block::Command {
                    command,
                    interval,
                    on_click: self.on_click.filter(|c| !c.trim().is_empty()),
                })
            }
            other => Err(format!(
                "unknown block type `{other}`; use clock, battery, network, volume or command"
            )),
        }
    }
}
