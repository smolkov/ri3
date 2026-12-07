//! `[input."<match>"]`: libinput settings for pointers, touchpads and
//! touch screens (RFC 0007, `spec/configuration.md#input-devices`).

use std::collections::BTreeMap;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use toml::Spanned;

use super::ConfigError;

/// What kind of device a table is for, as `"type:<kind>"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Keyboard,
    Pointer,
    Touchpad,
    Touch,
    Other,
}

impl DeviceKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Pointer => "pointer",
            Self::Touchpad => "touchpad",
            Self::Touch => "touch",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccelProfile {
    Adaptive,
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClickMethod {
    ButtonAreas,
    Clickfinger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScrollMethod {
    TwoFinger,
    Edge,
    OnButtonDown,
    None,
}

/// One table; unset keys keep libinput's default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct InputSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tap: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tap_drag: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tap_drag_lock: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub natural_scroll: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accel_profile: Option<AccelProfile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accel_speed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_handed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub middle_emulation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_while_typing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub click_method: Option<ClickMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scroll_method: Option<ScrollMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scroll_factor: Option<f64>,
}

macro_rules! merge {
    ($a:expr, $b:expr, $($f:ident),*) => {
        InputSettings { $($f: $b.$f.or($a.$f)),* }
    };
}

impl InputSettings {
    /// `self` with the keys `over` sets.
    pub fn merged(&self, over: &Self) -> Self {
        merge!(
            self,
            over,
            enabled,
            tap,
            tap_drag,
            tap_drag_lock,
            natural_scroll,
            accel_profile,
            accel_speed,
            left_handed,
            middle_emulation,
            disable_while_typing,
            click_method,
            scroll_method,
            scroll_factor
        )
    }

    /// What `ri3` sets unless the config says otherwise: touchpads tap
    /// to click and scroll naturally.
    pub fn defaults(kind: DeviceKind) -> Self {
        match kind {
            DeviceKind::Touchpad => Self {
                tap: Some(true),
                natural_scroll: Some(true),
                ..Self::default()
            },
            _ => Self::default(),
        }
    }
}

/// A table and what it matches: `"*"`, `"type:<kind>"` or a device name.
#[derive(Clone, Debug, PartialEq)]
pub struct InputRule {
    pub pattern: String,
    pub settings: InputSettings,
}

/// The settings for a device: the defaults, then `"*"`, then its type,
/// then its name, each key overriding the one before.
pub fn settings_for(rules: &[InputRule], name: &str, kind: DeviceKind) -> InputSettings {
    let type_pattern = format!("type:{}", kind.name());
    let mut out = InputSettings::defaults(kind);
    for pattern in ["*", type_pattern.as_str(), name] {
        for r in rules.iter().filter(|r| r.pattern == pattern) {
            out = out.merged(&r.settings);
        }
    }
    out
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct RawInput {
    enabled: Option<bool>,
    tap: Option<bool>,
    tap_drag: Option<bool>,
    tap_drag_lock: Option<bool>,
    natural_scroll: Option<bool>,
    accel_profile: Option<AccelProfile>,
    accel_speed: Option<Spanned<f64>>,
    left_handed: Option<bool>,
    middle_emulation: Option<bool>,
    disable_while_typing: Option<bool>,
    click_method: Option<ClickMethod>,
    scroll_method: Option<ScrollMethod>,
    scroll_factor: Option<Spanned<f64>>,
    // Keyboard layouts per device come later.
    layout: Option<String>,
    variant: Option<String>,
    options: Option<String>,
}

const KINDS: [&str; 4] = ["keyboard", "pointer", "touchpad", "touch"];

pub(super) fn build_inputs(
    raw: BTreeMap<String, Spanned<RawInput>>,
    at: impl Fn(Range<usize>, String) -> ConfigError,
    warnings: &mut Vec<String>,
) -> Result<Vec<InputRule>, ConfigError> {
    let mut rules = Vec::new();
    for (pattern, i) in raw {
        let span = i.span();
        let i = i.into_inner();
        let pattern = pattern.trim().to_owned();
        if pattern.is_empty() {
            return Err(at(span, "an input table needs a name".into()));
        }
        if let Some(kind) = pattern.strip_prefix("type:")
            && !KINDS.contains(&kind)
        {
            return Err(at(
                span,
                format!(
                    "unknown device type `{kind}`; use one of {}",
                    KINDS.join(", ")
                ),
            ));
        }
        let ranged =
            |v: Option<Spanned<f64>>, name: &str, range: Range<f64>, inclusive_end: bool| {
                let Some(v) = v else {
                    return Ok(None);
                };
                let x = *v.get_ref();
                let ok = x >= range.start && (x < range.end || (inclusive_end && x == range.end));
                if ok {
                    Ok(Some(x))
                } else {
                    Err(at(
                        v.span(),
                        format!(
                            "{name} must be from {} to {}, got {x}",
                            range.start, range.end
                        ),
                    ))
                }
            };
        if i.layout.is_some() || i.variant.is_some() || i.options.is_some() {
            warnings.push(format!(
                "`[input.\"{pattern}\"]` keyboard layouts per device are not supported yet and are ignored"
            ));
        }
        rules.push(InputRule {
            settings: InputSettings {
                enabled: i.enabled,
                tap: i.tap,
                tap_drag: i.tap_drag,
                tap_drag_lock: i.tap_drag_lock,
                natural_scroll: i.natural_scroll,
                accel_profile: i.accel_profile,
                accel_speed: ranged(i.accel_speed, "accel-speed", -1.0..1.0, true)?,
                left_handed: i.left_handed,
                middle_emulation: i.middle_emulation,
                disable_while_typing: i.disable_while_typing,
                click_method: i.click_method,
                scroll_method: i.scroll_method,
                scroll_factor: ranged(i.scroll_factor, "scroll-factor", 0.1..10.0, true)?,
            },
            pattern,
        });
    }
    Ok(rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_beats_type_beats_star_beats_defaults() {
        let rule = |pattern: &str, settings: InputSettings| InputRule {
            pattern: pattern.into(),
            settings,
        };
        let rules = [
            rule(
                "Mouse",
                InputSettings {
                    accel_speed: Some(-0.3),
                    ..InputSettings::default()
                },
            ),
            rule(
                "*",
                InputSettings {
                    natural_scroll: Some(false),
                    left_handed: Some(true),
                    ..InputSettings::default()
                },
            ),
            rule(
                "type:pointer",
                InputSettings {
                    accel_profile: Some(AccelProfile::Flat),
                    accel_speed: Some(0.5),
                    ..InputSettings::default()
                },
            ),
        ];
        let mouse = settings_for(&rules, "Mouse", DeviceKind::Pointer);
        assert_eq!(mouse.accel_speed, Some(-0.3));
        assert_eq!(mouse.accel_profile, Some(AccelProfile::Flat));
        assert_eq!(mouse.left_handed, Some(true));
        let pad = settings_for(&rules, "Pad", DeviceKind::Touchpad);
        assert_eq!(pad.tap, Some(true), "touchpads tap by default");
        assert_eq!(pad.natural_scroll, Some(false), "\"*\" beats the default");
        assert_eq!(pad.accel_profile, None);
        let none = settings_for(&[], "Keyboard", DeviceKind::Keyboard);
        assert_eq!(none, InputSettings::default());
    }
}
