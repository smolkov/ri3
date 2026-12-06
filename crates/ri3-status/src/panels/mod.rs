//! Quick panels (`spec/status-bar.md#quick-panels`): when they open,
//! switch and close, and where they go. The rules are a small state
//! machine with no I/O; `app.rs` turns its answers into layer surfaces.
//!
//! One panel is open at a time, in one layer surface. Switching from one
//! panel to the other keeps the surface, so the keyboard stays with it.

pub mod sound;
pub mod wifi;

use iced::alignment::Vertical;
use iced::widget::{Space, container, text};
use iced::{Background, Border, Element, Length};
use ri3_core::config::{Block, Position};
use ri3_core::theme::{Rgba, Theme};

/// The width of every panel, in pixels.
pub const WIDTH: u32 = 320;
/// Space around a panel's content.
pub const PAD: f32 = 8.0;

/// Which panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Wifi,
    Sound,
}

impl Kind {
    /// The panel a bar block opens.
    pub fn of(block: &Block) -> Option<Self> {
        match block {
            Block::Network => Some(Self::Wifi),
            Block::Volume => Some(Self::Sound),
            _ => None,
        }
    }
}

/// An open panel: which, and on which output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub kind: Kind,
    pub output: String,
}

/// What to do with the panel surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    None,
    /// Show this panel: in the open surface if it is on the same output,
    /// else in a new one.
    Show(Open),
    Close,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panels {
    pub open: Option<Open>,
}

impl Panels {
    fn show(&mut self, kind: Kind, output: &str) -> Change {
        let open = Open {
            kind,
            output: output.to_owned(),
        };
        self.open = Some(open.clone());
        Change::Show(open)
    }

    pub fn close(&mut self) -> Change {
        match self.open.take() {
            Some(_) => Change::Close,
            None => Change::None,
        }
    }

    pub fn is_open(&self, kind: Kind, output: &str) -> bool {
        self.open
            .as_ref()
            .is_some_and(|o| o.kind == kind && o.output == output)
    }

    /// A click on a block: opens its panel, or closes it when it is the
    /// one open.
    pub fn click(&mut self, kind: Kind, output: &str) -> Change {
        if self.is_open(kind, output) {
            self.close()
        } else {
            self.show(kind, output)
        }
    }

    /// The pointer moved onto a block: while the other panel is open on
    /// this bar, this block's panel takes its place.
    pub fn hover(&mut self, kind: Kind, output: &str) -> Change {
        match &self.open {
            Some(o) if o.kind != kind && o.output == output => self.show(kind, output),
            _ => Change::None,
        }
    }

    /// `wifi-panel` or `sound-panel`: toggles the panel, on `output`.
    pub fn command(&mut self, kind: Kind, output: &str) -> Change {
        if self.open.as_ref().is_some_and(|o| o.kind == kind) {
            self.close()
        } else {
            self.show(kind, output)
        }
    }

    /// The panel lost the keyboard: the user clicked outside. A busy
    /// panel (connecting, typing, dragging) stays.
    pub fn focus_lost(&mut self, busy: bool) -> Change {
        if busy { Change::None } else { self.close() }
    }

    pub fn output_removed(&mut self, output: &str) -> Change {
        if self.open.as_ref().is_some_and(|o| o.output == output) {
            self.close()
        } else {
            Change::None
        }
    }
}

/// Where a panel goes on its output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Anchored to the bottom edge (a bar at the bottom) instead of the
    /// top. Either way the bar's exclusive zone keeps it off the bar.
    pub bottom: bool,
    /// Distance from the output's right edge.
    pub right: i32,
}

/// Places a panel. `bar` is the position of the bar on that output, if
/// there is one; `block` the block's right edge (from the output's right
/// edge) and width, if the bar shows it. The panel's left edge lines up
/// with the block's, moved in to stay on the output; without a block it
/// goes to the top-right corner.
pub fn place(bar: Option<Position>, block: Option<(f32, f32)>, output_width: i32) -> Place {
    let width = WIDTH as f32;
    let (bottom, right) = match (bar, block) {
        (Some(p), Some((right, w))) => (p == Position::Bottom, right + w - width),
        _ => {
            return Place {
                bottom: false,
                right: 0,
            };
        }
    };
    let max = (output_width as f32 - width).max(0.0);
    Place {
        bottom,
        right: right.clamp(0.0, max).round() as i32,
    }
}

// The bar's layout, as `app.rs` builds it: padding at its ends, spacing
// between parts, and padding inside each block.
pub const BAR_PAD: f32 = 4.0;
pub const BAR_SPACING: f32 = 8.0;
pub const BLOCK_PAD: f32 = 4.0;

/// The right edge of each block, from the bar's right edge, given the
/// width of each block's text; `None` for hidden blocks. Blocks sit at
/// the right end of the bar in their order.
pub fn block_edges(text_widths: &[Option<f32>]) -> Vec<Option<f32>> {
    let mut right = BAR_PAD;
    let mut out = vec![None; text_widths.len()];
    for (i, w) in text_widths.iter().enumerate().rev() {
        if let Some(w) = w {
            out[i] = Some(right);
            right += w + 2.0 * BLOCK_PAD + BAR_SPACING;
        }
    }
    out
}

/// How tall a panel's rows are, for a font of `font_px` pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub font: iced::Font,
    pub size: f32,
    /// One row: a line of text with some air.
    pub row: f32,
}

impl Metrics {
    pub fn new(font: iced::Font, size: f32) -> Self {
        Self {
            font,
            size,
            row: (size * 1.3 + 10.0).ceil(),
        }
    }

    /// A smaller line, for details.
    pub fn small(&self) -> f32 {
        (self.size * 0.85).round()
    }
}

/// The height of a separator line with its space.
pub const SEPARATOR: f32 = 9.0;

/// A panel's height for rows and separators, with padding.
pub fn height(rows: usize, separators: usize, m: &Metrics) -> u32 {
    (2.0 * PAD + rows as f32 * m.row + separators as f32 * SEPARATOR).ceil() as u32
}

/// A row of `m.row` pixels with `content` centred vertically.
pub fn row<'a, M: 'a>(m: &Metrics, content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    container(content)
        .height(Length::Fixed(m.row))
        .width(Length::Fill)
        .align_y(Vertical::Center)
        .into()
}

/// A row drawn as selected (the keyboard is on it).
pub fn selected_row<'a, M: 'a>(
    m: &Metrics,
    theme: &Theme,
    selected: bool,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let bg = color(theme.surface);
    container(content)
        .height(Length::Fixed(m.row))
        .width(Length::Fill)
        .align_y(Vertical::Center)
        .padding([0, 4])
        .style(move |_| container::Style {
            background: selected.then_some(Background::Color(bg)),
            border: Border::default().rounded(4),
            ..container::Style::default()
        })
        .into()
}

pub fn separator<'a, M: 'a>(theme: &Theme) -> Element<'a, M> {
    let line = color(theme.surface);
    container(
        container(Space::new())
            .height(Length::Fixed(1.0))
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(line)),
                ..container::Style::default()
            }),
    )
    .height(Length::Fixed(SEPARATOR))
    .align_y(Vertical::Center)
    .into()
}

/// Text in the panel's font and `c`.
pub fn label<'a>(m: &Metrics, content: impl text::IntoFragment<'a>, c: Rgba) -> text::Text<'a> {
    text(content)
        .font(m.font)
        .size(m.size)
        .color(color(c))
        .wrapping(text::Wrapping::None)
}

/// The frame around a panel's content: `background`, with a `surface`
/// border.
pub fn frame<'a, M: 'a>(theme: &Theme, content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    let (bg, edge) = (color(theme.background), color(theme.surface));
    container(content)
        .padding(PAD)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                color: edge,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

pub fn color(c: Rgba) -> iced::Color {
    ri3_ui::color(c)
}

/// A key a panel reacts to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
    Tab {
        back: bool,
    },
    Up,
    Down,
    Left,
    Right,
    Backspace,
    /// Text typed, such as a letter of a password.
    Text(String),
}

impl Key {
    /// The panel key for an iced key press.
    pub fn from_iced(
        key: &iced::keyboard::Key,
        modifiers: iced::keyboard::Modifiers,
        text: Option<&str>,
    ) -> Option<Self> {
        use iced::keyboard::key::Named;
        Some(match key {
            iced::keyboard::Key::Named(named) => match named {
                Named::Escape => Self::Escape,
                Named::Enter => Self::Enter,
                Named::Tab => Self::Tab {
                    back: modifiers.shift(),
                },
                Named::ArrowUp => Self::Up,
                Named::ArrowDown => Self::Down,
                Named::ArrowLeft => Self::Left,
                Named::ArrowRight => Self::Right,
                Named::Backspace => Self::Backspace,
                Named::Space => Self::Text(" ".into()),
                _ => return None,
            },
            _ if modifiers.control() || modifiers.alt() || modifiers.logo() => return None,
            _ => Self::Text(text?.to_owned()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_opens_and_toggles() {
        let mut p = Panels::default();
        let wifi = Open {
            kind: Kind::Wifi,
            output: "DP-1".into(),
        };
        assert_eq!(p.click(Kind::Wifi, "DP-1"), Change::Show(wifi.clone()));
        assert_eq!(p.open, Some(wifi));
        // The open panel's block again closes it, and does not reopen it.
        assert_eq!(p.click(Kind::Wifi, "DP-1"), Change::Close);
        assert_eq!(p.open, None);
        assert_eq!(p.close(), Change::None);
        // One at a time: the other block replaces it.
        p.click(Kind::Wifi, "DP-1");
        assert!(matches!(p.click(Kind::Sound, "DP-1"), Change::Show(o) if o.kind == Kind::Sound));
        // The same block on another output's bar opens it there.
        assert!(
            matches!(p.click(Kind::Sound, "HDMI-A-1"), Change::Show(o) if o.output == "HDMI-A-1")
        );
    }

    #[test]
    fn hovering_switches_only_while_open_on_that_bar() {
        let mut p = Panels::default();
        assert_eq!(p.hover(Kind::Sound, "DP-1"), Change::None);
        p.click(Kind::Wifi, "DP-1");
        assert_eq!(p.hover(Kind::Wifi, "DP-1"), Change::None);
        assert_eq!(p.hover(Kind::Sound, "HDMI-A-1"), Change::None);
        assert!(matches!(p.hover(Kind::Sound, "DP-1"), Change::Show(o) if o.kind == Kind::Sound));
    }

    #[test]
    fn commands_toggle_on_the_focused_output() {
        let mut p = Panels::default();
        assert!(matches!(p.command(Kind::Sound, "DP-1"), Change::Show(_)));
        // The same panel is closed wherever it is.
        assert_eq!(p.command(Kind::Sound, "HDMI-A-1"), Change::Close);
        p.command(Kind::Sound, "DP-1");
        assert!(matches!(p.command(Kind::Wifi, "DP-1"), Change::Show(o) if o.kind == Kind::Wifi));
    }

    #[test]
    fn focus_loss_closes_unless_busy() {
        let mut p = Panels::default();
        p.click(Kind::Wifi, "DP-1");
        assert_eq!(p.focus_lost(true), Change::None);
        assert!(p.open.is_some());
        assert_eq!(p.focus_lost(false), Change::Close);
        assert_eq!(p.focus_lost(false), Change::None);
        p.click(Kind::Wifi, "DP-1");
        assert_eq!(p.output_removed("HDMI-A-1"), Change::None);
        assert_eq!(p.output_removed("DP-1"), Change::Close);
    }

    #[test]
    fn placement_under_the_block_and_on_the_output() {
        let top = Some(Position::Top);
        // A block 100 px wide whose right edge is 50 px from the output's
        // right edge: its left edge is 150 px in, so the panel's right
        // edge is 150 - 320 → moved in to the edge.
        assert_eq!(
            place(top, Some((50.0, 100.0)), 1920),
            Place {
                bottom: false,
                right: 0
            }
        );
        // Far from the edge: lined up with the block's left edge.
        assert_eq!(place(top, Some((500.0, 80.0)), 1920).right, 260);
        // Bottom bars put it above the block.
        assert!(place(Some(Position::Bottom), Some((500.0, 80.0)), 1920).bottom);
        // Past the left edge of a small output: moved in.
        assert_eq!(place(top, Some((950.0, 80.0)), 1000).right, 680);
        // No bar or no block: top-right corner.
        assert_eq!(
            place(None, Some((500.0, 80.0)), 1920),
            Place {
                bottom: false,
                right: 0
            }
        );
        assert!(!place(Some(Position::Bottom), None, 1920).bottom);
    }

    #[test]
    fn block_edges_from_the_right() {
        // Blocks: 40 px, hidden, 60 px. The last is 4 px from the edge;
        // the first after it, its padding and the spacing.
        let edges = block_edges(&[Some(40.0), None, Some(60.0)]);
        assert_eq!(edges, [Some(4.0 + 60.0 + 8.0 + 8.0), None, Some(4.0)]);
    }

    #[test]
    fn keys_from_iced() {
        use iced::keyboard::{Key as K, Modifiers, key::Named};
        let none = Modifiers::empty();
        assert_eq!(
            Key::from_iced(&K::Named(Named::Tab), Modifiers::SHIFT, None),
            Some(Key::Tab { back: true })
        );
        assert_eq!(
            Key::from_iced(&K::Character("m".into()), none, Some("m")),
            Some(Key::Text("m".into()))
        );
        assert_eq!(
            Key::from_iced(&K::Character("c".into()), Modifiers::CTRL, Some("c")),
            None
        );
    }
}
