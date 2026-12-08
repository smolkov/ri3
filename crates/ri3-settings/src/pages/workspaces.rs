//! The *Workspaces* part of the Appearance page (RFC 0016,
//! `spec/settings.md`): the bar's label format, and per workspace its
//! name, icon, whether the bar always shows it, and its first layout.
//! Output stays on the Display page.

use std::collections::BTreeMap;

use iced::widget::{Column, column, pick_list, row, text, text_input, toggler};
use iced::{Alignment, Element};
use ri3_core::config::Config;
use ri3_core::config::workspaces::{DEFAULT_LABEL, ICON_MAX, NAME_MAX};
use ri3_core::tree::WORKSPACES;

use super::{LABEL, NOTE, setting};
use crate::config_file::Edit;

/// The label formats offered, and how they look for `1` named `web`.
pub const FORMATS: [Format; 5] = [
    Format("{num}: {name}", "1: web"),
    Format("{num} {icon} {name}", "1 <icon> web"),
    Format("{num} {name}", "1 web"),
    Format("{name}", "web"),
    Format("{num}", "1"),
];

/// A label format and its example.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format(pub &'static str, &'static str);

impl std::fmt::Display for Format {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

/// The layouts offered; `default` follows the output's shape.
const LAYOUTS: [&str; 5] = ["default", "splith", "splitv", "tabbed", "stacked"];

/// A text field of a workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Name,
    Icon,
}

impl Field {
    const fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Icon => "icon",
        }
    }

    const fn max(self) -> usize {
        match self {
            Self::Name => NAME_MAX,
            Self::Icon => ICON_MAX,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Format(Format),
    Typed(u8, Field, String),
    Done(u8, Field),
    Persistent(u8, bool),
    Layout(u8, &'static str),
}

/// Text being typed, by workspace and field, until *Enter*.
#[derive(Debug, Default)]
pub struct Workspaces {
    typing: BTreeMap<(u8, Field), String>,
}

impl Workspaces {
    /// The keys to write; `Err` with what is wrong.
    pub fn update(&mut self, message: Message) -> Result<Vec<Edit>, String> {
        Ok(match message {
            Message::Format(f) => vec![Edit::set_or_default(
                &["bar", "workspaces", "label"],
                f.0,
                DEFAULT_LABEL,
            )],
            Message::Typed(n, field, s) => {
                self.typing.insert((n, field), s);
                Vec::new()
            }
            Message::Done(n, field) => {
                let Some(typed) = self.typing.get(&(n, field)) else {
                    return Ok(Vec::new());
                };
                let value = typed.trim().to_owned();
                if value.chars().count() > field.max() {
                    return Err(format!(
                        "A workspace {} is at most {} characters.",
                        field.key(),
                        field.max()
                    ));
                }
                self.typing.remove(&(n, field));
                let num = n.to_string();
                let path = ["workspace", num.as_str(), field.key()];
                if value.is_empty() {
                    vec![Edit::remove(&path)]
                } else {
                    vec![Edit::set(&path, value)]
                }
            }
            Message::Persistent(n, on) => {
                let num = n.to_string();
                vec![Edit::set_or_default(
                    &["workspace", num.as_str(), "persistent"],
                    on,
                    false,
                )]
            }
            Message::Layout(n, layout) => {
                let num = n.to_string();
                let path = ["workspace", num.as_str(), "layout"];
                if layout == "default" {
                    vec![Edit::remove(&path)]
                } else {
                    vec![Edit::set(&path, layout)]
                }
            }
        })
    }

    pub fn view<'a>(&'a self, config: &'a Config) -> Element<'a, Message> {
        let label = &config.bar.workspaces.label;
        let current = FORMATS.into_iter().find(|f| f.0 == label);
        let mut col = Column::new()
            .spacing(10)
            .push(text("Workspaces").size(LABEL).style(text::secondary));
        col = col.push(setting(
            "Label in the bar",
            Some(match current {
                Some(_) => "An empty name or icon is left out.".into(),
                None => format!("The config sets `{label}`."),
            }),
            pick_list(FORMATS, current, Message::Format).width(200),
        ));
        col = col.push(
            row![
                text("").width(24),
                text("Name").size(NOTE).width(160),
                text("Icon").size(NOTE).width(60),
                text("Layout").size(NOTE).width(120),
                text("Always in the bar").size(NOTE),
            ]
            .spacing(8),
        );
        for n in 1..=WORKSPACES {
            let ws = config.tree.workspaces.get(&n);
            let persistent = config
                .bar
                .workspaces
                .each
                .get(&n)
                .is_some_and(|w| w.persistent);
            let field = |f: Field, width: f32| {
                let set = ws.map_or("", |w| match f {
                    Field::Name => w.name.as_str(),
                    Field::Icon => w.icon.as_str(),
                });
                let value = self.typing.get(&(n, f)).map_or(set, String::as_str);
                text_input("", value)
                    .on_input(move |s| Message::Typed(n, f, s))
                    .on_submit(Message::Done(n, f))
                    .size(NOTE)
                    .width(width)
            };
            let layout = ws.and_then(|w| w.layout).map_or("default", |l| l.name());
            col = col.push(
                row![
                    text(n.to_string()).size(NOTE).width(24),
                    field(Field::Name, 160.0),
                    field(Field::Icon, 60.0),
                    pick_list(LAYOUTS, Some(layout), move |l| Message::Layout(n, l))
                        .text_size(NOTE)
                        .width(120),
                    toggler(persistent).on_toggle(move |on| Message::Persistent(n, on)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        column![col].into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_writes_workspace_tables() {
        let mut w = Workspaces::default();
        assert_eq!(
            w.update(Message::Format(FORMATS[2])).unwrap(),
            vec![Edit::set(&["bar", "workspaces", "label"], "{num} {name}")]
        );
        assert_eq!(
            w.update(Message::Format(FORMATS[0])).unwrap(),
            vec![Edit::remove(&["bar", "workspaces", "label"])]
        );
        assert!(
            w.update(Message::Typed(2, Field::Name, " web ".into()))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            w.update(Message::Done(2, Field::Name)).unwrap(),
            vec![Edit::set(&["workspace", "2", "name"], "web")]
        );
        w.update(Message::Typed(2, Field::Icon, String::new()))
            .unwrap();
        assert_eq!(
            w.update(Message::Done(2, Field::Icon)).unwrap(),
            vec![Edit::remove(&["workspace", "2", "icon"])]
        );
        w.update(Message::Typed(3, Field::Icon, "abcde".into()))
            .unwrap();
        assert!(w.update(Message::Done(3, Field::Icon)).is_err());
        assert_eq!(
            w.update(Message::Persistent(1, true)).unwrap(),
            vec![Edit::set(&["workspace", "1", "persistent"], true)]
        );
        assert_eq!(
            w.update(Message::Layout(2, "tabbed")).unwrap(),
            vec![Edit::set(&["workspace", "2", "layout"], "tabbed")]
        );
        assert_eq!(
            w.update(Message::Layout(2, "default")).unwrap(),
            vec![Edit::remove(&["workspace", "2", "layout"])]
        );
    }

    #[test]
    fn the_edits_load() {
        let edits = [
            Edit::set(&["workspace", "2", "name"], "web"),
            Edit::set(&["workspace", "2", "layout"], "tabbed"),
            Edit::set(&["workspace", "1", "persistent"], true),
            Edit::set(&["bar", "workspaces", "label"], "{num} {name}"),
        ];
        let text =
            ri3_core::config::edit::apply("[workspace]\nauto-back-and-forth = true\n", &edits)
                .unwrap();
        let c = Config::parse(&text).unwrap();
        assert_eq!(c.tree.workspaces[&2].name, "web");
        assert!(c.bar.workspaces.each[&1].persistent);
        assert_eq!(c.bar.workspaces.label_of(2), "2 web");
    }
}
