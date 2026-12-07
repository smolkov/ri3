//! `[output."<match>"]` and `[workspace] output` (RFC 0007,
//! `spec/configuration.md#displays`).

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use toml::Spanned;

use super::ConfigError;
use crate::tree::WORKSPACES;

/// `mode`: which of the modes an output offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeSpec {
    /// The mode the output reports as best.
    Preferred,
    /// This size at its highest refresh rate.
    Size { width: u32, height: u32 },
    /// This size at the closest refresh rate, in mHz.
    Exact {
        width: u32,
        height: u32,
        refresh: u32,
    },
}

impl ModeSpec {
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        if s == "preferred" {
            return Ok(Self::Preferred);
        }
        let bad = || {
            format!(
                "bad mode `{s}`; use \"preferred\", \"<width>x<height>\" or \"<width>x<height>@<hz>\""
            )
        };
        let (size, hz) = match s.split_once('@') {
            Some((size, hz)) => (size, Some(hz)),
            None => (s, None),
        };
        let (w, h) = size.split_once('x').ok_or_else(bad)?;
        let width: u32 = w.trim().parse().map_err(|_| bad())?;
        let height: u32 = h.trim().parse().map_err(|_| bad())?;
        if width == 0 || height == 0 {
            return Err(bad());
        }
        match hz {
            None => Ok(Self::Size { width, height }),
            Some(hz) => {
                let hz: f64 = hz.trim().parse().map_err(|_| bad())?;
                if !(1.0..=1000.0).contains(&hz) {
                    return Err(bad());
                }
                Ok(Self::Exact {
                    width,
                    height,
                    refresh: (hz * 1000.0).round() as u32,
                })
            }
        }
    }
}

impl fmt::Display for ModeSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preferred => f.write_str("preferred"),
            Self::Size { width, height } => write!(f, "{width}x{height}"),
            Self::Exact {
                width,
                height,
                refresh,
            } => write!(f, "{width}x{height}@{}", Hz(*refresh)),
        }
    }
}

/// A refresh rate in mHz, written in Hz without needless decimals.
pub struct Hz(pub u32);

impl fmt::Display for Hz {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (whole, milli) = (self.0 / 1000, self.0 % 1000);
        if milli == 0 {
            write!(f, "{whole}")
        } else {
            let s = format!("{whole}.{milli:03}");
            f.write_str(s.trim_end_matches('0'))
        }
    }
}

/// `transform`: rotation, then flip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transform {
    #[default]
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "90")]
    R90,
    #[serde(rename = "180")]
    R180,
    #[serde(rename = "270")]
    R270,
    #[serde(rename = "flipped")]
    Flipped,
    #[serde(rename = "flipped-90")]
    Flipped90,
    #[serde(rename = "flipped-180")]
    Flipped180,
    #[serde(rename = "flipped-270")]
    Flipped270,
}

impl Transform {
    pub const ALL: [Self; 8] = [
        Self::Normal,
        Self::R90,
        Self::R180,
        Self::R270,
        Self::Flipped,
        Self::Flipped90,
        Self::Flipped180,
        Self::Flipped270,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::R90 => "90",
            Self::R180 => "180",
            Self::R270 => "270",
            Self::Flipped => "flipped",
            Self::Flipped90 => "flipped-90",
            Self::Flipped180 => "flipped-180",
            Self::Flipped270 => "flipped-270",
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|t| t.name() == s)
            .ok_or_else(|| {
                format!(
                    "bad transform `{s}`; use one of {}",
                    Self::ALL.map(Self::name).join(", ")
                )
            })
    }

    /// Whether width and height trade places.
    pub const fn turns(self) -> bool {
        matches!(
            self,
            Self::R90 | Self::R270 | Self::Flipped90 | Self::Flipped270
        )
    }
}

/// The scale range, and its unit: `wp_fractional_scale_v1` counts 120ths.
pub const SCALE_MIN: f64 = 1.0;
pub const SCALE_MAX: f64 = 4.0;

/// `scale` rounded to the protocol's 1/120.
pub fn round_scale(scale: f64) -> f64 {
    (scale * 120.0).round() / 120.0
}

pub fn check_scale(scale: f64) -> Result<f64, String> {
    if (SCALE_MIN..=SCALE_MAX).contains(&scale) {
        Ok(round_scale(scale))
    } else {
        Err(format!(
            "scale must be from {SCALE_MIN} to {SCALE_MAX}, got {scale}"
        ))
    }
}

/// One `[output."<match>"]` table; unset keys are `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutputSettings {
    pub mode: Option<ModeSpec>,
    pub scale: Option<f64>,
    pub position: Option<(i32, i32)>,
    pub transform: Option<Transform>,
    pub enabled: Option<bool>,
    pub primary: Option<bool>,
}

impl OutputSettings {
    /// `self` with the keys `over` sets.
    pub fn merged(&self, over: &Self) -> Self {
        Self {
            mode: over.mode.or(self.mode),
            scale: over.scale.or(self.scale),
            position: over.position.or(self.position),
            transform: over.transform.or(self.transform),
            enabled: over.enabled.or(self.enabled),
            primary: over.primary.or(self.primary),
        }
    }
}

/// A table and what it matches: `"*"`, a connector or
/// `"<make> <model> <serial>"`.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputRule {
    pub pattern: String,
    pub settings: OutputSettings,
    pub line: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct RawOutput {
    mode: Option<Spanned<String>>,
    scale: Option<Spanned<f64>>,
    position: Option<Spanned<Vec<i64>>>,
    transform: Option<Spanned<String>>,
    adaptive_sync: Option<bool>,
    enabled: Option<bool>,
    primary: Option<bool>,
}

pub(super) fn build_outputs(
    raw: BTreeMap<String, Spanned<RawOutput>>,
    at: impl Fn(Range<usize>, String) -> ConfigError,
    line: impl Fn(&Range<usize>) -> usize,
    warnings: &mut Vec<String>,
) -> Result<Vec<OutputRule>, ConfigError> {
    let mut rules = Vec::new();
    for (pattern, o) in raw {
        let span = o.span();
        let o = o.into_inner();
        let name = pattern.trim().to_owned();
        if name.is_empty() {
            return Err(at(span, "an output table needs a name".into()));
        }
        let mode = match o.mode {
            None => None,
            Some(m) => Some(ModeSpec::parse(m.get_ref()).map_err(|e| at(m.span(), e))?),
        };
        let scale = match o.scale {
            None => None,
            Some(s) => Some(check_scale(*s.get_ref()).map_err(|e| at(s.span(), e))?),
        };
        let position = match o.position {
            None => None,
            Some(p) => match p.get_ref()[..] {
                [x, y] => match (i32::try_from(x), i32::try_from(y)) {
                    (Ok(x), Ok(y)) => Some((x, y)),
                    _ => return Err(at(p.span(), "position is out of range".into())),
                },
                _ => {
                    return Err(at(
                        p.span(),
                        "position must be [x, y] in logical pixels".into(),
                    ));
                }
            },
        };
        let transform = match o.transform {
            None => None,
            Some(t) => Some(Transform::parse(t.get_ref()).map_err(|e| at(t.span(), e))?),
        };
        if o.adaptive_sync.is_some() {
            warnings.push(format!(
                "`[output.\"{name}\"] adaptive-sync` is not supported yet and is ignored"
            ));
        }
        rules.push(OutputRule {
            pattern: name,
            settings: OutputSettings {
                mode,
                scale,
                position,
                transform,
                enabled: o.enabled,
                primary: o.primary,
            },
            line: Some(line(&span)),
        });
    }
    Ok(rules)
}

/// `[workspace] output = { 1 = "DP-1" }`: workspace number to an output
/// name or match string.
pub(super) fn build_workspace_outputs(
    raw: Option<Spanned<BTreeMap<String, String>>>,
    at: impl Fn(Range<usize>, String) -> ConfigError,
) -> Result<BTreeMap<u8, String>, ConfigError> {
    let Some(raw) = raw else {
        return Ok(BTreeMap::new());
    };
    let span = raw.span();
    let mut out = BTreeMap::new();
    for (num, output) in raw.into_inner() {
        let n = num
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=WORKSPACES).contains(n))
            .ok_or_else(|| {
                at(
                    span.clone(),
                    format!("workspace output: `{num}` is not a workspace from 1 to {WORKSPACES}"),
                )
            })?;
        if output.trim().is_empty() {
            return Err(at(
                span.clone(),
                format!("workspace output: workspace {n} needs an output name"),
            ));
        }
        out.insert(n, output.trim().to_owned());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_parse_and_show() {
        assert_eq!(ModeSpec::parse("preferred"), Ok(ModeSpec::Preferred));
        assert_eq!(
            ModeSpec::parse("2560x1440"),
            Ok(ModeSpec::Size {
                width: 2560,
                height: 1440
            })
        );
        let m = ModeSpec::parse("1920x1080@59.94").unwrap();
        assert_eq!(
            m,
            ModeSpec::Exact {
                width: 1920,
                height: 1080,
                refresh: 59_940
            }
        );
        assert_eq!(m.to_string(), "1920x1080@59.94");
        assert_eq!(
            ModeSpec::parse("3840x2160@60").unwrap().to_string(),
            "3840x2160@60"
        );
        for bad in ["", "1920", "0x10", "axb", "1920x1080@", "1920x1080@0"] {
            assert!(ModeSpec::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn transforms_and_scales() {
        assert_eq!(Transform::parse("flipped-90"), Ok(Transform::Flipped90));
        assert!(Transform::parse("sideways").is_err());
        assert!(Transform::R270.turns() && !Transform::Flipped.turns());
        assert_eq!(check_scale(1.5), Ok(1.5));
        assert_eq!(check_scale(1.333), Ok(160.0 / 120.0));
        assert!(check_scale(0.5).is_err() && check_scale(4.5).is_err());
    }
}
