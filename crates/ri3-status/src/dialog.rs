//! The session dialog (RFC 0013, `spec/status-bar.md#session-dialog`):
//! which buttons it has, the keys, and how it looks. `app.rs` gives it a
//! layer surface in the middle of the focused output that takes the
//! keyboard until it is answered.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{Row, button, column, container, text};
use iced::{Background, Border, Element, Length};
use ri3_core::command::PowerAction;
use ri3_core::theme::Theme;

use crate::panels::Key;

/// A button of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Lock,
    LogOut,
    Power(PowerAction),
    Cancel,
}

impl Choice {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::LogOut => "Log out",
            Self::Power(PowerAction::Suspend) => "Suspend",
            Self::Power(PowerAction::Reboot) => "Reboot",
            Self::Power(PowerAction::PowerOff) => "Power off",
            Self::Cancel => "Cancel",
        }
    }

    /// The `ri3` command it runs; `None` for *Cancel*.
    pub const fn command(self) -> Option<&'static str> {
        match self {
            Self::Lock => Some("lock"),
            Self::LogOut => Some("exit"),
            Self::Power(a) => Some(a.name()),
            Self::Cancel => None,
        }
    }
}

/// The buttons for the power actions logind allows: *Lock*, *Log out*,
/// those actions in their order, and *Cancel* last.
pub fn buttons(allowed: &[PowerAction]) -> Vec<Choice> {
    let mut out = vec![Choice::Lock, Choice::LogOut];
    out.extend(
        PowerAction::ALL
            .into_iter()
            .filter(|a| allowed.contains(a))
            .map(Choice::Power),
    );
    out.push(Choice::Cancel);
    out
}

/// What a key or click asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    /// Close the dialog: *Cancel* or `Escape`.
    Close,
    /// Close it, then run this command.
    Run(&'static str),
}

/// The open dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub output: String,
    buttons: Vec<Choice>,
    /// The button with the keyboard focus.
    selected: usize,
}

impl Dialog {
    /// A dialog on `output`. *Cancel* has the focus, so an `Enter`
    /// typed by accident does nothing harmful.
    pub fn new(output: &str, allowed: &[PowerAction]) -> Self {
        let buttons = buttons(allowed);
        Self {
            output: output.to_owned(),
            selected: buttons.len().saturating_sub(1),
            buttons,
        }
    }

    pub fn buttons(&self) -> &[Choice] {
        &self.buttons
    }

    pub fn selected(&self) -> Option<Choice> {
        self.buttons.get(self.selected).copied()
    }

    fn step(&mut self, forward: bool) {
        let n = self.buttons.len().max(1);
        self.selected = if forward {
            (self.selected + 1) % n
        } else {
            (self.selected + n - 1) % n
        };
    }

    pub fn key(&mut self, key: &Key) -> Outcome {
        match key {
            Key::Escape => Outcome::Close,
            Key::Enter => self.choose(self.selected),
            Key::Left | Key::Up | Key::Tab { back: true } => {
                self.step(false);
                Outcome::None
            }
            Key::Right | Key::Down | Key::Tab { back: false } => {
                self.step(true);
                Outcome::None
            }
            _ => Outcome::None,
        }
    }

    /// Button `i` was pressed.
    pub fn choose(&mut self, i: usize) -> Outcome {
        match self.buttons.get(i).map(|c| c.command()) {
            Some(Some(command)) => Outcome::Run(command),
            Some(None) => Outcome::Close,
            None => Outcome::None,
        }
    }
}

/// The dialog's title.
pub const TITLE: &str = "Leave the session?";
/// Space around the content and between buttons.
pub const PAD: f32 = 16.0;
const SPACING: f32 = 8.0;

/// The size of a button for text of `size` pixels, `font`.
fn button_size(font: iced::Font, size: f32) -> (f32, f32) {
    let widest = buttons(&PowerAction::ALL)
        .iter()
        .map(|c| ri3_ui::text::width(c.label(), font, size))
        .fold(0.0, f32::max);
    ((widest + 2.0 * PAD).ceil(), (size * 1.3 + 16.0).ceil())
}

/// The surface's size for `dialog`.
pub fn size(dialog: &Dialog, font: iced::Font, size: f32) -> (u32, u32) {
    let (bw, bh) = button_size(font, size);
    let actions = dialog.buttons.len().saturating_sub(1).max(1) as f32;
    let row = actions * bw + (actions - 1.0) * SPACING;
    let title = ri3_ui::text::width(TITLE, font, size);
    let width = row.max(title) + 2.0 * PAD;
    let title_h = (size * 1.3).ceil();
    let height = 2.0 * PAD + title_h + 2.0 * bh + 2.0 * SPACING;
    (width.ceil() as u32, height.ceil() as u32)
}

/// The dialog: the title, the action buttons in a row, *Cancel* under
/// them. The focused button is drawn in `accent`.
pub fn view<'a, M: Clone + 'a>(
    dialog: &Dialog,
    theme: &Theme,
    font: iced::Font,
    size: f32,
    press: impl Fn(usize) -> M,
) -> Element<'a, M> {
    let color = ri3_ui::color;
    let (bw, bh) = button_size(font, size);
    let make = |i: usize, c: Choice| {
        let focused = dialog.selected() == Some(c);
        let (bg, fg) = if focused {
            (theme.accent, theme.background)
        } else {
            (theme.surface, theme.text)
        };
        button(
            text(c.label())
                .font(font)
                .size(size)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .width(Length::Fixed(bw))
        .height(Length::Fixed(bh))
        .padding(0)
        .on_press(press(i))
        .style(move |_, _| button::Style {
            background: Some(Background::Color(color(bg))),
            text_color: color(fg),
            border: Border::default().rounded(4),
            ..button::Style::default()
        })
    };
    let last = dialog.buttons().len().saturating_sub(1);
    let actions = Row::with_children(
        dialog
            .buttons()
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != last)
            .map(|(i, &c)| make(i, c).into()),
    )
    .spacing(SPACING);
    let cancel = dialog.buttons().get(last).map(|&c| make(last, c));
    let title = text(TITLE)
        .font(font)
        .size(size)
        .color(color(theme.text))
        .wrapping(text::Wrapping::None);
    let mut content = column![title, actions]
        .spacing(SPACING)
        .align_x(Horizontal::Center);
    if let Some(cancel) = cancel {
        content = content.push(cancel);
    }
    let (bg, edge) = (color(theme.background), color(theme.surface));
    container(content)
        .padding(PAD)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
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

#[cfg(test)]
mod tests {
    use super::*;
    use PowerAction::{PowerOff, Reboot, Suspend};

    #[test]
    fn buttons_for_each_logind_answer() {
        assert_eq!(
            buttons(&[]),
            [Choice::Lock, Choice::LogOut, Choice::Cancel],
            "without logind"
        );
        assert_eq!(
            buttons(&[PowerOff, Suspend]),
            [
                Choice::Lock,
                Choice::LogOut,
                Choice::Power(Suspend),
                Choice::Power(PowerOff),
                Choice::Cancel
            ]
        );
        assert_eq!(buttons(&PowerAction::ALL).len(), 6);
        assert_eq!(buttons(&[Reboot])[2], Choice::Power(Reboot));
    }

    #[test]
    fn cancel_has_the_focus_and_enter_on_it_only_closes() {
        let mut d = Dialog::new("DP-1", &PowerAction::ALL);
        assert_eq!(d.selected(), Some(Choice::Cancel));
        assert_eq!(d.key(&Key::Enter), Outcome::Close);
        assert_eq!(d.key(&Key::Escape), Outcome::Close);
    }

    #[test]
    fn keys_move_between_buttons_and_wrap() {
        let mut d = Dialog::new("DP-1", &[]);
        assert_eq!(d.key(&Key::Right), Outcome::None);
        assert_eq!(d.selected(), Some(Choice::Lock));
        assert_eq!(d.key(&Key::Enter), Outcome::Run("lock"));
        d.key(&Key::Tab { back: false });
        assert_eq!(d.key(&Key::Enter), Outcome::Run("exit"));
        d.key(&Key::Left);
        d.key(&Key::Tab { back: true });
        assert_eq!(d.selected(), Some(Choice::Cancel));
        assert_eq!(d.key(&Key::Text("x".into())), Outcome::None);
    }

    #[test]
    fn clicks_run_the_buttons_commands() {
        let mut d = Dialog::new("DP-1", &[Suspend, Reboot, PowerOff]);
        let commands: Vec<Outcome> = (0..d.buttons().len() + 1).map(|i| d.choose(i)).collect();
        assert_eq!(
            commands,
            [
                Outcome::Run("lock"),
                Outcome::Run("exit"),
                Outcome::Run("suspend"),
                Outcome::Run("reboot"),
                Outcome::Run("poweroff"),
                Outcome::Close,
                Outcome::None,
            ]
        );
    }
}
