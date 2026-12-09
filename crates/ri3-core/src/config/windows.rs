//! `[windows]`, `[floating]` and `[[window]]` rules (RFC 0015).

use std::ops::Range;

use serde::Deserialize;
use toml::{Spanned, Value};

use super::ConfigError;
use crate::rules::{Actions, Pattern, Rule};
use crate::tree::{
    BorderStyle, FloatingOptions, HideEdgeBorders, Length, MouseWarping, Position, Size2,
    TreeOptions, WORKSPACES,
};

/// Largest size in pixels a floating window may be given.
const MAX_PX: i64 = 100_000;
/// Pixels per `move` of a floating window.
pub const FLOATING_STEP_RANGE: std::ops::RangeInclusive<i64> = 1..=500;

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct RawWindows {
    border: Option<Spanned<String>>,
    floating_border: Option<Spanned<String>>,
    hide_edge_borders: Option<Spanned<String>>,
    mouse_warping: Option<Spanned<String>>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct RawFloating {
    size: Option<Spanned<Value>>,
    min_size: Option<Spanned<Value>>,
    max_size: Option<Spanned<Value>>,
    step: Option<Spanned<i64>>,
    dialogs: Option<bool>,
    dialog_border: Option<Spanned<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct RawRule {
    app_id: Option<Spanned<String>>,
    title: Option<Spanned<String>>,
    class: Option<Spanned<String>>,
    instance: Option<Spanned<String>>,
    floating: Option<bool>,
    focus: Option<bool>,
    size: Option<Spanned<Value>>,
    position: Option<Spanned<Value>>,
    border: Option<Spanned<String>>,
    workspace: Option<Spanned<i64>>,
}

type At<'a> = &'a dyn Fn(Range<usize>, String) -> ConfigError;

fn style(s: &Spanned<String>, key: &str, at: At) -> Result<BorderStyle, ConfigError> {
    BorderStyle::parse(s.get_ref()).ok_or_else(|| {
        at(
            s.span(),
            format!("unknown {key} `{}`; use normal, pixel or none", s.get_ref()),
        )
    })
}

/// Sets the `[windows]` and `[floating]` options in `tree`.
pub fn build_options(
    windows: RawWindows,
    floating: RawFloating,
    tree: &mut TreeOptions,
    at: At,
) -> Result<(), ConfigError> {
    if let Some(s) = &windows.border {
        tree.border = style(s, "border", at)?;
    }
    if let Some(s) = &windows.floating_border {
        tree.floating_border = style(s, "floating-border", at)?;
    }
    if let Some(s) = &windows.hide_edge_borders {
        tree.hide_edge_borders = HideEdgeBorders::parse(s.get_ref()).ok_or_else(|| {
            at(
                s.span(),
                format!(
                    "unknown hide-edge-borders `{}`; use none, smart or both",
                    s.get_ref()
                ),
            )
        })?;
    }
    if let Some(s) = &windows.mouse_warping {
        tree.mouse_warping = MouseWarping::parse(s.get_ref()).ok_or_else(|| {
            at(
                s.span(),
                format!(
                    "unknown mouse-warping `{}`; use output or none",
                    s.get_ref()
                ),
            )
        })?;
    }

    let d = FloatingOptions::default();
    let size2 = |v: &Option<Spanned<Value>>, key: &str| -> Result<Option<Size2>, ConfigError> {
        v.as_ref()
            .map(|v| size(v.get_ref()).map_err(|m| at(v.span(), format!("`{key}`: {m}"))))
            .transpose()
    };
    let opts = FloatingOptions {
        size: size2(&floating.size, "size")?,
        min_size: size2(&floating.min_size, "min-size")?.unwrap_or(d.min_size),
        max_size: size2(&floating.max_size, "max-size")?.unwrap_or(d.max_size),
        dialogs: floating.dialogs.unwrap_or(d.dialogs),
        dialog_border: match &floating.dialog_border {
            Some(s) => style(s, "dialog-border", at)?,
            None => d.dialog_border,
        },
    };
    // Both in pixels, or both in percent: then the minimum must not be
    // over the maximum.
    for i in 0..2 {
        let over = match (opts.min_size.get(i), opts.max_size.get(i)) {
            (Some(Length::Px(a)), Some(Length::Px(b))) => a > b,
            (Some(Length::Percent(a)), Some(Length::Percent(b))) => a > b,
            _ => false,
        };
        if over && let Some(v) = &floating.min_size {
            return Err(at(v.span(), "`min-size` is larger than `max-size`".into()));
        }
    }
    tree.floating = opts;
    if let Some(step) = floating.step {
        let n = *step.get_ref();
        if !FLOATING_STEP_RANGE.contains(&n) {
            return Err(at(
                step.span(),
                format!(
                    "floating step must be from {} to {} pixels, got {n}",
                    FLOATING_STEP_RANGE.start(),
                    FLOATING_STEP_RANGE.end()
                ),
            ));
        }
        tree.floating_step = i32::try_from(n).unwrap_or(20);
    }
    Ok(())
}

/// `[[window]]` tables, in file order.
pub fn build_rules(raw: Vec<Spanned<RawRule>>, at: At) -> Result<Vec<Rule>, ConfigError> {
    let mut rules = Vec::new();
    for entry in raw {
        let span = entry.span();
        let r = entry.into_inner();
        let pattern = |p: &Option<Spanned<String>>| -> Result<Option<Pattern>, ConfigError> {
            p.as_ref()
                .map(|p| Pattern::new(p.get_ref()).map_err(|m| at(p.span(), m)))
                .transpose()
        };
        let rule = Rule {
            app_id: pattern(&r.app_id)?,
            title: pattern(&r.title)?,
            class: pattern(&r.class)?,
            instance: pattern(&r.instance)?,
            actions: Actions {
                floating: r.floating,
                focus: r.focus,
                size: r
                    .size
                    .as_ref()
                    .map(|v| size(v.get_ref()).map_err(|m| at(v.span(), format!("`size`: {m}"))))
                    .transpose()?,
                position: r
                    .position
                    .as_ref()
                    .map(|v| position(v.get_ref()).map_err(|m| at(v.span(), m)))
                    .transpose()?,
                border: r
                    .border
                    .as_ref()
                    .map(|s| style(s, "border", at))
                    .transpose()?,
                workspace: r
                    .workspace
                    .map(|w| {
                        let n = *w.get_ref();
                        u8::try_from(n)
                            .ok()
                            .filter(|n| (1..=WORKSPACES).contains(n))
                            .ok_or_else(|| {
                                at(
                                    w.span(),
                                    format!(
                                        "workspace must be a number from 1 to {WORKSPACES}, got {n}"
                                    ),
                                )
                            })
                    })
                    .transpose()?,
            },
        };
        if rule.app_id.is_none()
            && rule.title.is_none()
            && rule.class.is_none()
            && rule.instance.is_none()
        {
            return Err(at(
                span,
                "a `[[window]]` rule needs `app-id`, `title`, `class` or `instance`".into(),
            ));
        }
        rules.push(rule);
    }
    Ok(rules)
}

/// One length: an integer in pixels, or `"N%"`.
fn length(v: &Value, percent_min: u8) -> Result<Length, String> {
    match v {
        Value::Integer(n) => i32::try_from(*n)
            .ok()
            .filter(|n| (-MAX_PX..=MAX_PX).contains(&i64::from(*n)))
            .map(Length::Px)
            .ok_or_else(|| format!("{n} pixels is too large")),
        Value::String(s) => match Length::parse_percent(s) {
            Some(Length::Percent(p)) if p >= percent_min => Ok(Length::Percent(p)),
            _ => Err(format!(
                "`{s}` is not a percentage from {percent_min}% to 100%"
            )),
        },
        other => Err(format!(
            "`{other}` is neither pixels nor a percentage such as \"50%\""
        )),
    }
}

fn pair(v: &Value) -> Result<[&Value; 2], String> {
    match v {
        Value::Array(a) => match a.as_slice() {
            [x, y] => Ok([x, y]),
            _ => Err("needs two values, width and height or x and y".into()),
        },
        _ => Err("needs two values, such as [800, 600] or [\"50%\", \"50%\"]".into()),
    }
}

/// `[w, h]`: positive pixels or 1 % to 100 %.
fn size(v: &Value) -> Result<Size2, String> {
    let [w, h] = pair(v)?;
    let one = |v: &Value| match length(v, 1)? {
        Length::Px(n) if n < 1 => Err(format!("{n} pixels is not a size")),
        l => Ok(l),
    };
    Ok([one(w)?, one(h)?])
}

/// `"center"` or `[x, y]`: pixels, or 0 % to 100 %.
fn position(v: &Value) -> Result<Position, String> {
    if let Value::String(s) = v {
        return if s == "center" {
            Ok(Position::Center)
        } else {
            Err(format!("unknown position `{s}`; use \"center\" or [x, y]"))
        };
    }
    let [x, y] = pair(v).map_err(|m| format!("`position` {m}"))?;
    Ok(Position::At([length(x, 0)?, length(y, 0)?]))
}
