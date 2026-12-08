//! A small picture of a theme (RFC 0010): the bar with its workspaces, a
//! window with its focused border and title bar, and a panel row, each
//! in the theme's colours. The theme grid and the colour editor of the
//! Appearance page draw with it.

use iced::widget::{Space, column, container, row, text};
use iced::{Background, Border, Element, Length};
use ri3_core::theme::{Rgba, Theme, Windows};
use ri3_ui::color;

/// What the picture is drawn from.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub bar: Theme,
    pub panels: Theme,
    pub windows: Windows,
    /// The desktop behind the window.
    pub background: Rgba,
}

impl Look {
    /// A theme known only by its palette: every part uses it.
    pub fn of_palette(p: &Theme) -> Self {
        let layer = ri3_core::theme::Layer {
            palette: ri3_core::theme::Role::ALL
                .into_iter()
                .map(|r| (r, p.get(r)))
                .collect(),
            ..ri3_core::theme::Layer::default()
        };
        Self::of(&ri3_core::theme::Resolved::new(
            "",
            &layer,
            ri3_core::config::Font::default(),
        ))
    }

    pub fn of(t: &ri3_core::theme::Resolved) -> Self {
        Self {
            bar: t.bar,
            panels: t.panels,
            windows: t.windows,
            background: t.palette.background,
        }
    }
}

fn block<'a, M: 'a>(fill: Rgba, w: f32, h: f32) -> container::Container<'a, M> {
    container(Space::new())
        .width(Length::Fixed(w))
        .height(Length::Fixed(h))
        .style(move |_| container::Style {
            background: Some(Background::Color(color(fill))),
            ..container::Style::default()
        })
}

fn boxed<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    fill: Rgba,
    edge: Option<(Rgba, f32)>,
) -> container::Container<'a, M> {
    let (edge, width) = edge.unwrap_or((fill, 0.0));
    container(content).style(move |_| container::Style {
        background: Some(Background::Color(color(fill))),
        border: Border {
            color: color(edge),
            width,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    })
}

/// The picture, `width` pixels wide.
pub fn preview<'a, M: 'a>(look: Look, width: f32) -> Element<'a, M> {
    let small = 9.0;
    let bar = look.bar;
    let p = look.panels;
    let w = look.windows;
    let bar_strip = boxed(
        row![
            block(bar.accent, 10.0, 8.0),
            block(bar.surface, 10.0, 8.0),
            block(bar.surface, 10.0, 8.0),
            Space::new().width(Length::Fill),
            text("12:00").size(small).color(color(bar.text)),
        ]
        .spacing(2)
        .align_y(iced::Alignment::Center),
        bar.background,
        None,
    )
    .padding([2, 4])
    .width(Length::Fill);
    let border = f32::from(u8::try_from(w.border_width.min(4)).unwrap_or(2)).max(1.0);
    let window = boxed(
        column![
            boxed(
                text("Window")
                    .size(small)
                    .color(color(w.focused_title_text)),
                w.focused_title,
                None,
            )
            .padding([0, 4])
            .width(Length::Fill),
            boxed(
                text("Text").size(small).color(color(p.text)),
                p.background,
                None,
            )
            .padding(4)
            .width(Length::Fill)
            .height(Length::Fill),
        ],
        p.background,
        Some((w.focused_border, border)),
    )
    .width(Length::FillPortion(3))
    .height(Length::Fill);
    let panel = boxed(
        column![
            boxed(
                text("Item").size(small).color(color(p.background)),
                p.accent,
                None
            )
            .padding([0, 3])
            .width(Length::Fill),
            text("Hint").size(small).color(color(p.text_muted)),
            row![
                block(p.success, 6.0, 6.0),
                block(p.warning, 6.0, 6.0),
                block(p.urgent, 6.0, 6.0),
            ]
            .spacing(2),
        ]
        .spacing(2),
        p.surface,
        Some((w.unfocused_border, 1.0)),
    )
    .padding(3)
    .width(Length::FillPortion(2));
    let desktop = boxed(
        row![window, panel].spacing(6).padding(6),
        look.background,
        None,
    )
    .width(Length::Fill)
    .height(Length::Fill);
    container(column![bar_strip, desktop])
        .width(Length::Fixed(width))
        .height(Length::Fixed(width * 0.6))
        .into()
}
