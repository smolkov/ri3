//! The pages of the settings window and what they share.

pub mod appearance;
pub mod bluetooth;
pub mod display;
pub mod input;
pub mod keys;
pub mod power;
pub mod sound;
pub mod wifi;
pub mod workspaces;
mod xkb;

use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Length};

use crate::config_file::Edit;

/// What a page asks the window to do after a message.
#[derive(Debug, Default)]
pub enum Change {
    #[default]
    None,
    /// Write these keys to the config, then `reload`.
    Edits(Vec<Edit>),
    /// Run a command in `ri3`.
    Command(String),
    /// Run these commands in `ri3`, in order.
    Commands(Vec<String>),
    /// Start or stop recording a key combination in `ri3`.
    RecordKeys(bool),
}

/// The pages in the list, in the spec's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Appearance,
    Display,
    Keys,
    Input,
    Power,
    Wifi,
    Bluetooth,
    Sound,
}

impl Page {
    /// The pages built so far.
    pub const BUILT: &[Self] = &[
        Self::Appearance,
        Self::Display,
        Self::Keys,
        Self::Input,
        Self::Power,
        Self::Wifi,
        Self::Bluetooth,
        Self::Sound,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Display => "Display",
            Self::Keys => "Keys",
            Self::Input => "Input",
            Self::Power => "Power",
            Self::Wifi => "Wi-Fi",
            Self::Bluetooth => "Bluetooth",
            Self::Sound => "Sound",
        }
    }

    /// The page `settings <page>` names; `None` when it is not built yet.
    pub fn from_settings(page: ri3_core::command::SettingsPage) -> Option<Self> {
        use ri3_core::command::SettingsPage as S;
        match page {
            S::Appearance => Some(Self::Appearance),
            S::Power => Some(Self::Power),
            S::Input | S::Keyboard | S::Mouse | S::Touchpad => Some(Self::Input),
            S::Display => Some(Self::Display),
            S::Keys => Some(Self::Keys),
            S::Wifi => Some(Self::Wifi),
            S::Sound => Some(Self::Sound),
            S::Bluetooth => Some(Self::Bluetooth),
        }
    }
}

/// Text size of headings, labels and notes.
pub const HEADING: f32 = 20.0;
pub const LABEL: f32 = 14.0;
pub const NOTE: f32 = 12.0;

/// A section title.
pub fn heading<'a, M: 'a>(title: &'a str) -> Element<'a, M> {
    text(title).size(HEADING).into()
}

/// One setting: its label on the left, the control on the right, and an
/// optional note under the label.
pub fn setting<'a, M: 'a>(
    label: &'a str,
    note: Option<String>,
    control: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let mut left = column![text(label).size(LABEL)].spacing(2);
    if let Some(n) = note {
        left = left.push(text(n).size(NOTE).style(text::secondary));
    }
    row![
        container(left).width(Length::Fill),
        container(control.into()).align_x(Alignment::End)
    ]
    .align_y(Alignment::Center)
    .spacing(16)
    .into()
}

/// The device group `settings keyboard`, `mouse` or `touchpad` selects.
pub fn input_group(page: ri3_core::command::SettingsPage) -> Option<input::Group> {
    use ri3_core::command::SettingsPage as S;
    match page {
        S::Keyboard => Some(input::Group::Keyboards),
        S::Mouse => Some(input::Group::Mice),
        S::Touchpad => Some(input::Group::Touchpads),
        _ => None,
    }
}

/// A note in the warning colour.
pub fn warning<'a, M: 'a>(message: String) -> Element<'a, M> {
    text(message).size(NOTE).style(text::warning).into()
}
