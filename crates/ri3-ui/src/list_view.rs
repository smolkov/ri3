//! Drawing a [`List`](crate::list::List) panel: the query field, an
//! error line, a separator and the rows, in a framed box. The runner and
//! the command panel look the same through it (`spec/panels.md`,
//! `spec/theme.md`).

use iced::alignment::Vertical;
use iced::mouse::ScrollDelta;
use iced::widget::{Column, Space, container, mouse_area, row, text};
use iced::{Background, Border, Element, Length};
use ri3_core::theme::{Rgba, Theme};

/// Space around the content.
pub const PAD: f32 = 8.0;
/// Space around the separator line under the query.
const SEPARATOR: f32 = 9.0;
/// Space inside a row, left and right.
const ROW_PAD: f32 = 6.0;
/// Space between a row's parts.
const GAP: f32 = 16.0;
/// Width, unless the output is narrower.
pub const WIDTH: u32 = 600;
/// Rows shown at most.
pub const ROWS: usize = 10;

/// The panel's width on an output `output` pixels wide.
pub fn width(output: u32) -> u32 {
    WIDTH.min(output.saturating_sub(32)).max(1)
}

/// The theme, font and width a panel is drawn with.
#[derive(Clone, Copy)]
pub struct Look<'t> {
    pub theme: &'t Theme,
    pub font: iced::Font,
    pub size: f32,
    pub width: u32,
}

/// What a row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// A name, a muted description after it, and a muted key on the
    /// right; each cut with "…" to fit.
    Item {
        name: String,
        description: Option<String>,
        key: Option<String>,
    },
    /// A line of its own, such as `Run "…"`; muted unless selected.
    Message(String),
    /// A name, a muted description, and a strip of colour squares on
    /// the right: a theme's palette. `dim` greys out a row that cannot
    /// be chosen.
    Swatches {
        name: String,
        description: String,
        colours: Vec<Rgba>,
        dim: bool,
    },
}

pub struct Row<M> {
    pub content: Content,
    pub selected: bool,
    pub on_click: Option<M>,
}

/// A whole panel.
pub struct View<M> {
    /// Shown muted before the query, followed by ` › `.
    pub prefix: Option<String>,
    pub query: String,
    pub error: Option<String>,
    pub rows: Vec<Row<M>>,
}

impl Look<'_> {
    /// One row's height.
    pub fn row_height(&self) -> f32 {
        (self.size * 1.3 + 10.0).ceil()
    }

    /// The panel's height with `rows` rows (at least one) and an error
    /// line when `error`.
    pub fn height(&self, rows: usize, error: bool) -> u32 {
        let r = self.row_height();
        let error = if error { r } else { 0.0 };
        (2.0 * PAD + r + error + SEPARATOR + rows.max(1) as f32 * r).ceil() as u32
    }

    /// The room for text in a row.
    fn text_width(&self) -> f32 {
        self.width as f32 - 2.0 * PAD - 2.0 * ROW_PAD - 2.0
    }

    fn label<'a>(&self, content: impl text::IntoFragment<'a>, c: Rgba) -> text::Text<'a> {
        text(content)
            .font(self.font)
            .size(self.size)
            .color(crate::color(c))
            .wrapping(text::Wrapping::None)
    }

    fn cut(&self, s: &str, room: f32) -> String {
        crate::text::ellipsize(s, self.font, self.size, room.max(0.0)).into_owned()
    }

    fn line<'a, M: 'a>(&self, content: impl Into<Element<'a, M>>) -> Element<'a, M> {
        container(content)
            .height(Length::Fixed(self.row_height()))
            .width(Length::Fill)
            .align_y(Vertical::Center)
            .into()
    }

    /// Draws `view`; the wheel over the rows gives `scroll(rows down)`.
    pub fn view<'a, M: Clone + 'a>(
        &self,
        view: View<M>,
        scroll: impl Fn(i32) -> M + 'a,
    ) -> Element<'a, M> {
        let t = self.theme;
        let mut content = Column::new().push(self.query_field(view.prefix, view.query));
        if let Some(e) = view.error {
            let e = self.cut(&e, self.text_width());
            content = content.push(self.line(self.label(e, t.urgent)));
        }
        content = content.push(separator(t));
        let rows = Column::with_children(view.rows.into_iter().map(|r| self.row(r)));
        content = content.push(mouse_area(rows).on_scroll(move |d| {
            scroll(match d {
                ScrollDelta::Lines { y, .. } => -y.signum() as i32,
                ScrollDelta::Pixels { y, .. } => -(y / 20.0) as i32,
            })
        }));
        let (bg, edge) = (crate::color(t.background), crate::color(t.surface));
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

    /// The query, with the cursor at its end.
    fn query_field<'a, M: 'a>(&self, prefix: Option<String>, query: String) -> Element<'a, M> {
        let t = self.theme;
        let mut field = row![];
        if let Some(p) = prefix {
            field = field.push(self.label(format!("{p} › "), t.text_muted));
        }
        field = field
            .push(self.label(query, t.text))
            .push(self.label("▏", t.accent));
        let (bg, edge) = (crate::color(t.surface), crate::color(t.accent));
        self.line(
            container(field)
                .padding([2, 6])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg)),
                    border: Border {
                        color: edge,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..container::Style::default()
                }),
        )
    }

    fn row<'a, M: Clone + 'a>(&self, r: Row<M>) -> Element<'a, M> {
        let t = self.theme;
        let room = self.text_width();
        let (main, muted) = if r.selected {
            (t.background, t.background)
        } else {
            (t.text, t.text_muted)
        };
        let content: Element<'a, M> = match r.content {
            Content::Message(m) => {
                let c = if r.selected { main } else { muted };
                self.label(self.cut(&m, room), c).into()
            }
            Content::Item {
                name,
                description,
                key,
            } => {
                let key_width = key
                    .as_deref()
                    .map_or(0.0, |k| crate::text::width(k, self.font, self.size) + GAP);
                let room = room - key_width;
                let mut line = row![];
                match description {
                    None => line = line.push(self.label(self.cut(&name, room), main)),
                    Some(desc) => {
                        let name = self.cut(&name, room / 2.0);
                        let used = crate::text::width(&name, self.font, self.size).max(room * 0.4);
                        let desc = self.cut(&desc, room - used - GAP);
                        line = line
                            .push(
                                container(self.label(name, main)).width(Length::Fixed(used + GAP)),
                            )
                            .push(self.label(desc, muted));
                    }
                }
                if let Some(k) = key {
                    line = line
                        .push(Space::new().width(Length::Fill))
                        .push(self.label(k, muted));
                }
                line.into()
            }
            Content::Swatches {
                name,
                description,
                colours,
                dim,
            } => {
                let side = (self.size * 0.9).round();
                let strip = colours.len() as f32 * (side + 2.0);
                let room = room - strip - GAP;
                let name_colour = if dim && !r.selected { muted } else { main };
                let name = self.cut(&name, room / 2.0);
                let used = crate::text::width(&name, self.font, self.size).max(room * 0.4);
                let desc = self.cut(&description, room - used - GAP);
                let mut swatches = row![].spacing(2);
                for c in colours {
                    let (fill, edge) = (crate::color(c), crate::color(t.text_muted));
                    swatches = swatches.push(
                        container(Space::new())
                            .width(Length::Fixed(side))
                            .height(Length::Fixed(side))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(fill)),
                                border: Border {
                                    color: edge,
                                    width: 0.5,
                                    radius: 2.0.into(),
                                },
                                ..container::Style::default()
                            }),
                    );
                }
                row![
                    container(self.label(name, name_colour)).width(Length::Fixed(used + GAP)),
                    self.label(desc, muted),
                    Space::new().width(Length::Fill),
                    swatches,
                ]
                .align_y(Vertical::Center)
                .into()
            }
        };
        let bg = crate::color(t.accent);
        let selected = r.selected;
        let frame = container(content)
            .height(Length::Fixed(self.row_height()))
            .width(Length::Fill)
            .align_y(Vertical::Center)
            .padding([0.0, ROW_PAD])
            .style(move |_| container::Style {
                background: selected.then_some(Background::Color(bg)),
                border: Border::default().rounded(4),
                ..container::Style::default()
            });
        match r.on_click {
            Some(m) => mouse_area(frame).on_press(m).into(),
            None => frame.into(),
        }
    }
}

fn separator<'a, M: 'a>(theme: &Theme) -> Element<'a, M> {
    let line = crate::color(theme.surface);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_fits_the_output() {
        assert_eq!(width(1920), 600);
        assert_eq!(width(632), 600);
        assert_eq!(width(500), 468);
        assert_eq!(width(0), 1);
    }

    #[test]
    fn height_counts_rows_and_the_error() {
        let theme = Theme::default();
        let look = Look {
            theme: &theme,
            font: iced::Font::DEFAULT,
            size: 10.0,
            width: 600,
        };
        let r = look.row_height();
        assert_eq!(r, 23.0);
        let base = look.height(1, false);
        assert_eq!(look.height(0, false), base);
        assert_eq!(look.height(3, false), base + 2 * 23);
        assert_eq!(look.height(1, true), base + 23);
    }
}
