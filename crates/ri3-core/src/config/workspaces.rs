//! `[workspace]`: the settings of all workspaces, and one table per
//! workspace, `[workspace.<n>]` (RFC 0016, `spec/workspaces.md`), with
//! the label formats the bar builds from them.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use serde::de::{self, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use toml::Spanned;

use super::ConfigError;
use crate::tree::{Layout, WORKSPACES, WorkspaceSettings};

/// `[workspace.<n>] name`: at most this many characters.
pub const NAME_MAX: usize = 32;
/// `[workspace.<n>] icon`: at most this many characters.
pub const ICON_MAX: usize = 4;
/// `[bar.workspaces] label` when not set.
pub const DEFAULT_LABEL: &str = "{num}: {name}";

/// What the bar needs to know of one workspace from its table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceLabel {
    pub name: String,
    pub icon: String,
    /// This workspace's label format, instead of `[bar.workspaces] label`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The bar shows it even when it does not exist.
    pub persistent: bool,
    /// Its outputs, the first connected one first; empty for any.
    pub output: Vec<String>,
}

// ---- the section as written -----------------------------------------------

/// `[workspace]`: shared keys, and number keys holding one table each.
/// Read by hand, as the two kinds of keys share the table.
#[derive(Default)]
pub(super) struct RawWorkspace {
    auto_back_and_forth: Option<bool>,
    output: Option<Spanned<BTreeMap<String, OneOrMany>>>,
    each: BTreeMap<u8, Spanned<RawOne>>,
    /// Keys that are none of the above, with where they are.
    unknown: Vec<Spanned<String>>,
}

#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::One(s) => vec![s],
            Self::Many(v) => v,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RawOne {
    name: Option<Spanned<String>>,
    icon: Option<Spanned<String>>,
    label: Option<Spanned<String>>,
    output: Option<Spanned<OneOrMany>>,
    layout: Option<Spanned<String>>,
    persistent: Option<bool>,
}

impl<'de> Deserialize<'de> for RawWorkspace {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = RawWorkspace;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("the `[workspace]` table")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<RawWorkspace, A::Error> {
                let mut raw = RawWorkspace::default();
                while let Some(key) = map.next_key::<Spanned<String>>()? {
                    match key.get_ref().as_str() {
                        "auto-back-and-forth" => raw.auto_back_and_forth = Some(map.next_value()?),
                        "output" => raw.output = Some(map.next_value()?),
                        k => match workspace_number(k) {
                            Some(n) => {
                                if raw.each.insert(n, map.next_value()?).is_some() {
                                    return Err(de::Error::custom(format!(
                                        "workspace {n} has two tables"
                                    )));
                                }
                            }
                            None => {
                                map.next_value::<IgnoredAny>()?;
                                raw.unknown.push(key);
                            }
                        },
                    }
                }
                Ok(raw)
            }
        }
        d.deserialize_map(V)
    }
}

/// `"1"` to `"10"`, as a workspace number.
fn workspace_number(key: &str) -> Option<u8> {
    key.trim()
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=WORKSPACES).contains(n))
}

/// What `[workspace]` gives.
pub(super) struct Built {
    pub auto_back_and_forth: Option<bool>,
    pub settings: BTreeMap<u8, WorkspaceSettings>,
    pub labels: BTreeMap<u8, WorkspaceLabel>,
}

impl RawWorkspace {
    pub(super) fn build(
        self,
        at: impl Fn(Range<usize>, String) -> ConfigError,
    ) -> Result<Built, ConfigError> {
        if let Some(key) = self.unknown.first() {
            let name = key.get_ref();
            let message = if name == "names" {
                "`[workspace] names` is not a key; give each workspace a table, as in \
                 `[workspace.2]` with `name = \"web\"` and `icon = \"…\"`"
                    .to_owned()
            } else if name.trim().parse::<i64>().is_ok() {
                format!("`[workspace.{name}]`: workspaces are numbered 1 to {WORKSPACES}")
            } else {
                format!(
                    "unknown key `{name}` in `[workspace]`; use `auto-back-and-forth`, \
                     `output`, or a table `[workspace.<n>]` for n 1 to {WORKSPACES}"
                )
            };
            return Err(at(key.span(), message));
        }
        let mut settings: BTreeMap<u8, WorkspaceSettings> = BTreeMap::new();
        let mut labels: BTreeMap<u8, WorkspaceLabel> = BTreeMap::new();
        // The short form, `[workspace] output = { 9 = "HDMI-A-1" }`.
        let short_span = self.output.as_ref().map(Spanned::span);
        if let Some(raw) = self.output {
            let span = raw.span();
            for (num, output) in raw.into_inner() {
                let n = workspace_number(&num).ok_or_else(|| {
                    at(
                        span.clone(),
                        format!(
                            "workspace output: `{num}` is not a workspace from 1 to {WORKSPACES}"
                        ),
                    )
                })?;
                let outputs = check_outputs(output.into_vec()).map_err(|m| {
                    at(span.clone(), format!("workspace output: workspace {n} {m}"))
                })?;
                settings.entry(n).or_default().outputs.clone_from(&outputs);
                labels.entry(n).or_default().output = outputs;
            }
        }
        for (n, one) in self.each {
            let one = one.into_inner();
            let s = settings.entry(n).or_default();
            let l = labels.entry(n).or_default();
            if let Some(name) = one.name {
                let v = name.get_ref().trim();
                if v.contains('\n') {
                    return Err(at(
                        name.span(),
                        format!("workspace {n}: `name` is one line"),
                    ));
                }
                if v.chars().count() > NAME_MAX {
                    return Err(at(
                        name.span(),
                        format!("workspace {n}: `name` is at most {NAME_MAX} characters"),
                    ));
                }
                v.clone_into(&mut s.name);
                v.clone_into(&mut l.name);
            }
            if let Some(icon) = one.icon {
                let v = icon.get_ref().trim();
                if v.contains('\n') || v.chars().count() > ICON_MAX {
                    return Err(at(
                        icon.span(),
                        format!(
                            "workspace {n}: `icon` is at most {ICON_MAX} characters on one line"
                        ),
                    ));
                }
                v.clone_into(&mut s.icon);
                v.clone_into(&mut l.icon);
            }
            if let Some(label) = one.label {
                check_label(label.get_ref())
                    .map_err(|m| at(label.span(), format!("workspace {n}: {m}")))?;
                l.label = Some(label.into_inner());
            }
            if let Some(output) = one.output {
                if !s.outputs.is_empty() {
                    let line_span = short_span.clone().unwrap_or_else(|| output.span());
                    return Err(at(
                        line_span,
                        format!(
                            "workspace {n} has an output in both `[workspace] output` and \
                             `[workspace.{n}] output`; keep one"
                        ),
                    ));
                }
                let outputs = check_outputs(output.get_ref().clone().into_vec())
                    .map_err(|m| at(output.span(), format!("workspace {n} {m}")))?;
                s.outputs.clone_from(&outputs);
                l.output = outputs;
            }
            if let Some(layout) = one.layout {
                s.layout = Some(Layout::from_name(layout.get_ref().trim()).ok_or_else(|| {
                    at(
                        layout.span(),
                        format!(
                            "workspace {n}: unknown layout `{}`; use splith, splitv, tabbed or stacked",
                            layout.get_ref()
                        ),
                    )
                })?);
            }
            l.persistent = one.persistent.unwrap_or(false);
        }
        settings.retain(|_, s| *s != WorkspaceSettings::default());
        labels.retain(|_, l| *l != WorkspaceLabel::default());
        Ok(Built {
            auto_back_and_forth: self.auto_back_and_forth,
            settings,
            labels,
        })
    }
}

/// Output names trimmed; none of them empty, at least one.
fn check_outputs(list: Vec<String>) -> Result<Vec<String>, String> {
    let list: Vec<String> = list.iter().map(|o| o.trim().to_owned()).collect();
    if list.is_empty() || list.iter().any(String::is_empty) {
        return Err("needs an output name".into());
    }
    Ok(list)
}

// ---- labels -----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Num,
    Name,
    Icon,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Text(String),
    Field(Field),
}

/// Splits a label format into text and `{num}`, `{name}`, `{icon}`.
fn tokens(format: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                text.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                text.push('}');
            }
            '{' => {
                let mut word = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => word.push(c),
                        None => return Err(format!("label `{format}`: a `{{` is not closed")),
                    }
                }
                let field = match word.as_str() {
                    "num" => Field::Num,
                    "name" => Field::Name,
                    "icon" => Field::Icon,
                    _ => {
                        return Err(format!(
                            "label `{format}`: unknown `{{{word}}}`; use {{num}}, {{name}} and \
                             {{icon}}, and {{{{ }}}} for braces"
                        ));
                    }
                };
                if !text.is_empty() {
                    out.push(Token::Text(std::mem::take(&mut text)));
                }
                out.push(Token::Field(field));
            }
            '}' => {
                return Err(format!(
                    "label `{format}`: a `}}` without `{{`; write `}}}}`"
                ));
            }
            c => text.push(c),
        }
    }
    if !text.is_empty() {
        out.push(Token::Text(text));
    }
    Ok(out)
}

/// Whether `format` is a label format: `{num}`, `{name}` and `{icon}`,
/// at least one of them, and `{{`/`}}` for braces.
pub fn check_label(format: &str) -> Result<(), String> {
    let t = tokens(format)?;
    if t.iter().any(|t| matches!(t, Token::Field(_))) {
        Ok(())
    } else {
        Err(format!(
            "label `{format}` has none of {{num}}, {{name}} and {{icon}}"
        ))
    }
}

/// Characters that join a placeholder to the rest of a label.
fn is_joiner(c: char) -> bool {
    c == ' ' || c == ':'
}

/// The label of workspace `num` by `format`. An empty placeholder is left
/// out with the spaces and `:` that join it to the rest; the label is
/// never empty, at least the number. A bad format gives the number.
pub fn format_label(format: &str, num: u8, name: &str, icon: &str) -> String {
    let Ok(tokens) = tokens(format) else {
        return num.to_string();
    };
    // Each piece: its text, and whether it is text from the format.
    let mut pieces: Vec<(String, bool)> = Vec::new();
    let mut empty = Vec::new();
    for t in tokens {
        let (piece, is_empty) = match t {
            Token::Text(s) => ((s, true), false),
            Token::Field(Field::Num) => ((num.to_string(), false), false),
            Token::Field(Field::Name) => ((name.to_owned(), false), name.is_empty()),
            Token::Field(Field::Icon) => ((icon.to_owned(), false), icon.is_empty()),
        };
        if is_empty {
            empty.push(pieces.len());
        }
        pieces.push(piece);
    }
    for i in empty {
        // The text before it, unless nothing is shown before that: then
        // the text after it. Values are never trimmed.
        let shown_before = |b: usize| {
            pieces
                .get(..b)
                .is_some_and(|p| p.iter().any(|x| !x.0.is_empty()))
        };
        match i.checked_sub(1) {
            Some(b) if shown_before(b) => {
                if let Some((text, true)) = pieces.get_mut(b) {
                    let kept = text.trim_end_matches(is_joiner).len();
                    text.truncate(kept);
                }
            }
            _ => {
                if let Some((text, true)) = pieces.get_mut(i + 1) {
                    *text = text.trim_start_matches(is_joiner).to_owned();
                }
            }
        }
    }
    let label: String = pieces.into_iter().map(|p| p.0).collect();
    let label = label.trim();
    if label.is_empty() {
        num.to_string()
    } else {
        label.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_leave_out_empty_parts() {
        let f = format_label;
        assert_eq!(f("{num}: {name}", 2, "web", ""), "2: web");
        assert_eq!(f("{num}: {name}", 4, "", ""), "4");
        assert_eq!(f("{num} {icon} {name}", 1, "term", "T"), "1 T term");
        assert_eq!(f("{num} {icon} {name}", 1, "term", ""), "1 term");
        assert_eq!(f("{num} {icon} {name}", 1, "", "T"), "1 T");
        assert_eq!(f("{num} {icon} {name}", 1, "", ""), "1");
        assert_eq!(f("{icon} {name}", 3, "mail", ""), "mail");
        assert_eq!(f("{icon}", 9, "chat", ""), "9");
        assert_eq!(f("{icon}", 9, "chat", "C"), "C");
        assert_eq!(f("{name}", 5, "", ""), "5");
        assert_eq!(f("{{{num}}}", 7, "", ""), "{7}");
        assert_eq!(f("{bad}", 7, "x", ""), "7");
    }

    #[test]
    fn label_formats_are_checked() {
        assert!(check_label("{num}: {name}").is_ok());
        assert!(check_label("{icon}").is_ok());
        assert!(check_label("{{x}} {num}").is_ok());
        assert!(check_label("web").unwrap_err().contains("none of"));
        assert!(
            check_label("{num} {title}")
                .unwrap_err()
                .contains("{title}")
        );
        assert!(check_label("{num").is_err());
        assert!(check_label("{num} }").is_err());
    }
}
