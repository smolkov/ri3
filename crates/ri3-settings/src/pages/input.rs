//! The Input page (RFC 0008, `spec/settings.md`): keyboards, mice,
//! touchpads and touch screens, with a device list on the left of the
//! page. *All …* entries write `[keyboard]` and `[input."type:<kind>"]`;
//! a device row writes `[input."<device name>"]`.

use std::time::Instant;

use iced::mouse::ScrollDelta;
use iced::widget::{
    Column, button, column, container, mouse_area, pick_list, row, slider, text, text_input,
    toggler,
};
use iced::{Alignment, Element, Length};
use ri3_core::config::input::{InputRule, InputSettings};
use ri3_core::config::{Config, DeviceKind, Keyboard};
use ri3_core::ipc::InputInfo;
use ri3_core::keys::KeyCombo;

use super::xkb;
use super::{Change, LABEL, NOTE, setting, warning};
use crate::config_file::Edit;

/// A group of the device list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Keyboards,
    Mice,
    Touchpads,
    Touch,
}

impl Group {
    const ALL: [Self; 4] = [Self::Keyboards, Self::Mice, Self::Touchpads, Self::Touch];

    const fn title(self) -> &'static str {
        match self {
            Self::Keyboards => "Keyboards",
            Self::Mice => "Mice",
            Self::Touchpads => "Touchpads",
            Self::Touch => "Touch screens",
        }
    }

    const fn all_label(self) -> &'static str {
        match self {
            Self::Keyboards => "All keyboards",
            Self::Mice => "All mice",
            Self::Touchpads => "All touchpads",
            Self::Touch => "All touch screens",
        }
    }

    pub const fn kind(self) -> DeviceKind {
        match self {
            Self::Keyboards => DeviceKind::Keyboard,
            Self::Mice => DeviceKind::Pointer,
            Self::Touchpads => DeviceKind::Touchpad,
            Self::Touch => DeviceKind::Touch,
        }
    }

    const fn of(kind: DeviceKind) -> Option<Self> {
        match kind {
            DeviceKind::Keyboard => Some(Self::Keyboards),
            DeviceKind::Pointer => Some(Self::Mice),
            DeviceKind::Touchpad => Some(Self::Touchpads),
            DeviceKind::Touch => Some(Self::Touch),
            DeviceKind::Other => None,
        }
    }
}

/// An entry of the device list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    All(Group),
    Device { name: String, group: Group },
}

impl Entry {
    const fn group(&self) -> Group {
        match self {
            Self::All(g) | Self::Device { group: g, .. } => *g,
        }
    }

    /// The `[input."…"]` table it writes.
    fn table(&self) -> String {
        match self {
            Self::All(g) => format!("type:{}", g.kind().name()),
            Self::Device { name, .. } => name.clone(),
        }
    }
}

/// A key of `[input]` that the page shows as a switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Enabled,
    Tap,
    TapDrag,
    TapDragLock,
    NaturalScroll,
    LeftHanded,
    MiddleEmulation,
    DisableWhileTyping,
    /// `accel-profile`: on is `adaptive`, off `flat`.
    Acceleration,
    /// `scroll-method`: on is `on-button-down`, for a mouse.
    ScrollOnButton,
}

impl Flag {
    const fn key(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Tap => "tap",
            Self::TapDrag => "tap-drag",
            Self::TapDragLock => "tap-drag-lock",
            Self::NaturalScroll => "natural-scroll",
            Self::LeftHanded => "left-handed",
            Self::MiddleEmulation => "middle-emulation",
            Self::DisableWhileTyping => "disable-while-typing",
            Self::Acceleration => "accel-profile",
            Self::ScrollOnButton => "scroll-method",
        }
    }

    /// The value in `s`, if a table sets it.
    fn get(self, s: &InputSettings) -> Option<bool> {
        use ri3_core::config::input::{AccelProfile, ScrollMethod};
        match self {
            Self::Enabled => s.enabled,
            Self::Tap => s.tap,
            Self::TapDrag => s.tap_drag,
            Self::TapDragLock => s.tap_drag_lock,
            Self::NaturalScroll => s.natural_scroll,
            Self::LeftHanded => s.left_handed,
            Self::MiddleEmulation => s.middle_emulation,
            Self::DisableWhileTyping => s.disable_while_typing,
            Self::Acceleration => s.accel_profile.map(|p| p == AccelProfile::Adaptive),
            Self::ScrollOnButton => s.scroll_method.map(|m| m == ScrollMethod::OnButtonDown),
        }
    }

    /// What libinput does when nothing sets it, as most devices have it.
    const fn usual(self) -> bool {
        matches!(
            self,
            Self::Enabled | Self::TapDrag | Self::DisableWhileTyping | Self::Acceleration
        )
    }

    /// The value written for `on`.
    fn value(self, on: bool) -> toml_edit::Value {
        match self {
            Self::Acceleration => (if on { "adaptive" } else { "flat" }).into(),
            Self::ScrollOnButton => (if on { "on-button-down" } else { "none" }).into(),
            _ => on.into(),
        }
    }
}

/// A key the page shows as a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// `accel-speed`, -1 to 1.
    Speed,
    /// `scroll-factor`, 0.1 to 10.
    ScrollSpeed,
}

impl Level {
    const fn key(self) -> &'static str {
        match self {
            Self::Speed => "accel-speed",
            Self::ScrollSpeed => "scroll-factor",
        }
    }

    fn get(self, s: &InputSettings) -> Option<f64> {
        match self {
            Self::Speed => s.accel_speed,
            Self::ScrollSpeed => s.scroll_factor,
        }
    }

    const fn usual(self) -> f64 {
        match self {
            Self::Speed => 0.0,
            Self::ScrollSpeed => 1.0,
        }
    }
}

/// A key the page shows as a list of choices: its key and the values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    ClickMethod,
    Scrolling,
}

impl Pick {
    const fn key(self) -> &'static str {
        match self {
            Self::ClickMethod => "click-method",
            Self::Scrolling => "scroll-method",
        }
    }

    /// `(value, label)`, the usual one first.
    const fn choices(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::ClickMethod => &[
                (
                    "button-areas",
                    "Bottom areas: the right corner is a right click",
                ),
                (
                    "clickfinger",
                    "Number of fingers: two is a right click, three a middle click",
                ),
            ],
            Self::Scrolling => &[
                ("two-finger", "Two fingers"),
                ("edge", "Edge"),
                ("none", "Off"),
            ],
        }
    }

    fn get(self, s: &InputSettings) -> Option<&'static str> {
        use ri3_core::config::input::{ClickMethod, ScrollMethod};
        match self {
            Self::ClickMethod => s.click_method.map(|m| match m {
                ClickMethod::ButtonAreas => "button-areas",
                ClickMethod::Clickfinger => "clickfinger",
            }),
            Self::Scrolling => s.scroll_method.map(|m| match m {
                ScrollMethod::TwoFinger => "two-finger",
                ScrollMethod::Edge => "edge",
                ScrollMethod::OnButtonDown => "on-button-down",
                ScrollMethod::None => "none",
            }),
        }
    }
}

/// A choice in a pick list: the written value and its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    value: &'static str,
    label: &'static str,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

/// The key combination that switches layouts, as an XKB `grp:` option.
const SWITCH_KEYS: &[(&str, &str)] = &[
    ("", "None"),
    ("grp:alt_shift_toggle", "Alt+Shift"),
    ("grp:shifts_toggle", "Both Shift keys"),
    ("grp:caps_toggle", "Caps Lock"),
    ("grp:ctrl_shift_toggle", "Ctrl+Shift"),
    ("grp:win_space_toggle", "Super+Space"),
];

/// XKB options the page shows as switches.
const OPTION_SWITCHES: &[(&str, &str)] = &[
    ("caps:escape", "Caps Lock as Escape"),
    ("ctrl:nocaps", "Caps Lock as Ctrl"),
    ("compose:ralt", "Right Alt as Compose key"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Delay,
    Rate,
}

/// What the test area saw last.
#[derive(Clone, Debug)]
pub enum Test {
    Left,
    Right,
    Middle,
    Double,
    Scroll(f32, f32),
}

#[derive(Clone, Debug)]
pub enum Message {
    Select(Entry),
    Flag(Flag, bool),
    Slide(Level, f64),
    SlideDone(Level),
    Pick(Pick, Choice),
    Reset(&'static str),
    /// Remove the table of a device that is not connected.
    Forget(String),
    LayoutQuery(String),
    AddLayout(String),
    RemoveLayout(usize),
    MoveLayout(usize),
    Variant(usize, Choice2),
    SwitchKeys(Choice),
    XkbOption(&'static str, bool),
    OtherOptions(String),
    OtherOptionsDone,
    RepeatSlide(Repeat, u32),
    RepeatDone(Repeat),
    NumLock(bool),
    TypeTest(String),
    Test(Test),
}

/// A variant in its pick list: its name and description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice2 {
    name: String,
    label: String,
}

impl std::fmt::Display for Choice2 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Debug)]
pub struct Input {
    /// The devices `ri3` has, from `get_inputs`.
    devices: Vec<InputInfo>,
    selected: Entry,
    /// The device used last, from the `input` event.
    found: Option<(String, Instant)>,
    /// A slider while it is dragged: not written until it is let go.
    sliding: Option<(Level, f64)>,
    repeat_sliding: Option<(Repeat, u32)>,
    layouts: Vec<xkb::Layout>,
    layout_query: String,
    other_options: Option<String>,
    type_test: String,
    test: Option<Test>,
    error: Option<String>,
}

impl Input {
    pub fn new(group: Option<Group>) -> Self {
        Self {
            devices: Vec::new(),
            selected: Entry::All(group.unwrap_or(Group::Keyboards)),
            found: None,
            sliding: None,
            repeat_sliding: None,
            layouts: xkb::load(),
            layout_query: String::new(),
            other_options: None,
            type_test: String::new(),
            test: None,
            error: None,
        }
    }

    pub fn select_group(&mut self, group: Group) {
        self.selected = Entry::All(group);
    }

    pub fn set_devices(&mut self, devices: Vec<InputInfo>) {
        self.devices = devices;
    }

    /// Whether `name` is a device the page knows; else the window asks
    /// `ri3` for the devices again.
    pub fn knows(&self, name: &str) -> bool {
        self.devices.iter().any(|d| d.name == name)
    }

    /// A device was used: its row lights up.
    pub fn used(&mut self, name: &str) {
        self.found = Some((name.to_owned(), Instant::now()));
    }

    fn device(&self, name: &str) -> Option<&InputInfo> {
        self.devices.iter().find(|d| d.name == name)
    }

    /// The settings of the selected entry from everything above it, and
    /// its own table.
    fn settings(&self, config: &Config) -> (InputSettings, InputSettings) {
        inherited_and_own(&config.inputs, &self.selected)
    }

    pub fn update(&mut self, message: Message, config: &Config) -> Change {
        self.error = None;
        let table = self.selected.table();
        let path = |key: &str| ["input".to_owned(), table.clone(), key.to_owned()];
        let (inherited, _) = self.settings(config);
        // An *All …* entry writes nothing for a value it would inherit
        // anyway; a device row writes what the user picked.
        let write = |key: &str, value: toml_edit::Value, same: bool| -> Change {
            let p = path(key);
            let p: Vec<&str> = p.iter().map(String::as_str).collect();
            if same && matches!(self.selected, Entry::All(_)) {
                Change::Edits(vec![Edit::remove(&p)])
            } else {
                Change::Edits(vec![Edit::set(&p, value)])
            }
        };
        match message {
            Message::Select(e) => {
                self.selected = e;
                self.sliding = None;
                self.test = None;
                Change::None
            }
            Message::Flag(f, on) => {
                let base = f.get(&inherited).unwrap_or_else(|| f.usual());
                write(f.key(), f.value(on), on == base)
            }
            Message::Slide(l, v) => {
                self.sliding = Some((l, v));
                Change::None
            }
            Message::SlideDone(l) => match self.sliding.take() {
                Some((sl, v)) if sl == l => {
                    let v = (v * 100.0).round() / 100.0;
                    let base = l.get(&inherited).unwrap_or_else(|| l.usual());
                    write(l.key(), v.into(), (v - base).abs() < 1e-9)
                }
                _ => Change::None,
            },
            Message::Pick(p, c) => {
                let base = p.get(&inherited).unwrap_or(p.choices()[0].0);
                write(p.key(), c.value.into(), c.value == base)
            }
            Message::Reset(key) => {
                let p = path(key);
                let p: Vec<&str> = p.iter().map(String::as_str).collect();
                Change::Edits(vec![Edit::remove(&p)])
            }
            Message::Forget(name) => Change::Edits(vec![Edit::remove(&["input", &name])]),
            Message::Test(t) => {
                self.test = Some(t);
                Change::None
            }
            Message::TypeTest(s) => {
                self.type_test = s;
                Change::None
            }
            keyboard => self.update_keyboard(keyboard, &config.keyboard),
        }
    }

    fn update_keyboard(&mut self, message: Message, k: &Keyboard) -> Change {
        let mut layouts = layout_list(k);
        let keyboard = |key: &'static str| ["keyboard", key];
        let layouts_edit = |list: &[(String, String)]| {
            let names: Vec<&str> = list.iter().map(|(l, _)| l.as_str()).collect();
            let variants: Vec<&str> = list.iter().map(|(_, v)| v.as_str()).collect();
            let variant = if variants.iter().all(|v| v.is_empty()) {
                String::new()
            } else {
                variants.join(",")
            };
            let d = Keyboard::default();
            Change::Edits(vec![
                Edit::set_or_default(&keyboard("layout"), names.join(","), d.layout),
                Edit::set_or_default(&keyboard("variant"), variant, d.variant),
            ])
        };
        match message {
            Message::LayoutQuery(q) => {
                self.layout_query = q;
                Change::None
            }
            Message::AddLayout(name) => {
                self.layout_query.clear();
                if layouts.iter().any(|(l, v)| *l == name && v.is_empty()) {
                    return Change::None;
                }
                layouts.push((name, String::new()));
                layouts_edit(&layouts)
            }
            Message::RemoveLayout(i) => {
                if layouts.len() <= 1 {
                    self.error = Some("At least one layout is needed.".into());
                    return Change::None;
                }
                if i < layouts.len() {
                    layouts.remove(i);
                }
                layouts_edit(&layouts)
            }
            Message::MoveLayout(i) => {
                // Up by one; the first becomes the default.
                if i > 0 && i < layouts.len() {
                    layouts.swap(i - 1, i);
                }
                layouts_edit(&layouts)
            }
            Message::Variant(i, v) => {
                if let Some(l) = layouts.get_mut(i) {
                    l.1 = v.name;
                }
                layouts_edit(&layouts)
            }
            Message::SwitchKeys(c) => {
                let mut options: Vec<&str> = options_of(k)
                    .into_iter()
                    .filter(|o| !o.starts_with("grp:"))
                    .collect();
                if !c.value.is_empty() {
                    options.push(c.value);
                }
                Change::Edits(vec![Edit::set_or_default(
                    &keyboard("options"),
                    options.join(","),
                    String::new(),
                )])
            }
            Message::XkbOption(option, on) => {
                let mut options: Vec<&str> =
                    options_of(k).into_iter().filter(|o| *o != option).collect();
                if on {
                    // The two Caps Lock choices exclude each other.
                    if option.starts_with("caps:") || option == "ctrl:nocaps" {
                        options.retain(|o| !o.starts_with("caps:") && *o != "ctrl:nocaps");
                    }
                    options.push(option);
                }
                Change::Edits(vec![Edit::set_or_default(
                    &keyboard("options"),
                    options.join(","),
                    String::new(),
                )])
            }
            Message::OtherOptions(s) => {
                self.other_options = Some(s);
                Change::None
            }
            Message::OtherOptionsDone => {
                let Some(typed) = self.other_options.take() else {
                    return Change::None;
                };
                let mut options: Vec<String> = options_of(k)
                    .into_iter()
                    .filter(|o| is_shown_option(o))
                    .map(str::to_owned)
                    .collect();
                options.extend(
                    typed
                        .split([',', ' '])
                        .map(str::trim)
                        .filter(|o| !o.is_empty() && !is_shown_option(o))
                        .map(str::to_owned),
                );
                Change::Edits(vec![Edit::set_or_default(
                    &keyboard("options"),
                    options.join(","),
                    String::new(),
                )])
            }
            Message::RepeatSlide(r, v) => {
                self.repeat_sliding = Some((r, v));
                Change::None
            }
            Message::RepeatDone(r) => match self.repeat_sliding.take() {
                Some((sr, v)) if sr == r => {
                    let d = Keyboard::default();
                    let (key, default) = match r {
                        Repeat::Delay => ("repeat-delay", d.repeat_delay),
                        Repeat::Rate => ("repeat-rate", d.repeat_rate),
                    };
                    Change::Edits(vec![Edit::set_or_default(
                        &keyboard(key),
                        i64::from(v),
                        i64::from(default),
                    )])
                }
                _ => Change::None,
            },
            Message::NumLock(on) => Change::Edits(vec![Edit::set_or_default(
                &keyboard("numlock"),
                on,
                Keyboard::default().numlock,
            )]),
            _ => Change::None,
        }
    }

    pub fn view<'a>(&'a self, config: &'a Config) -> Element<'a, Message> {
        let list = self.device_list(config);
        let body = self.entry_view(config);
        row![
            container(list).width(220),
            container(body).width(Length::Fill)
        ]
        .spacing(24)
        .into()
    }

    fn device_list<'a>(&'a self, config: &'a Config) -> Element<'a, Message> {
        let mut col = Column::new().spacing(2);
        let lit = self
            .found
            .as_ref()
            .filter(|(_, at)| at.elapsed().as_secs() < 2)
            .map(|(n, _)| n.as_str());
        let entry_button = |label: String, entry: Entry, found: bool| {
            let selected = entry == self.selected;
            let label = if found { format!("● {label}") } else { label };
            button(text(label).size(LABEL))
                .style(if selected {
                    button::primary
                } else {
                    button::text
                })
                .width(Length::Fill)
                .on_press(Message::Select(entry))
        };
        for g in Group::ALL {
            let devices: Vec<&InputInfo> = self
                .devices
                .iter()
                .filter(|d| Group::of(d.kind) == Some(g))
                .collect();
            if devices.is_empty() && !matches!(&self.selected, e if e.group() == g) {
                continue;
            }
            col = col.push(text(g.title()).size(NOTE).style(text::secondary));
            col = col.push(entry_button(g.all_label().to_owned(), Entry::All(g), false));
            for d in devices {
                col = col.push(entry_button(
                    d.name.clone(),
                    Entry::Device {
                        name: d.name.clone(),
                        group: g,
                    },
                    lit == Some(d.name.as_str()),
                ));
            }
        }
        let gone: Vec<&InputRule> = config
            .inputs
            .iter()
            .filter(|r| r.pattern != "*" && !r.pattern.starts_with("type:"))
            .filter(|r| !self.knows(&r.pattern))
            .collect();
        if !gone.is_empty() {
            col = col.push(text("Not connected").size(NOTE).style(text::secondary));
            for r in gone {
                col = col.push(
                    row![
                        text(r.pattern.clone())
                            .size(LABEL)
                            .style(text::secondary)
                            .width(Length::Fill),
                        button(text("Remove").size(NOTE))
                            .style(button::text)
                            .on_press(Message::Forget(r.pattern.clone()))
                    ]
                    .align_y(Alignment::Center),
                );
            }
        }
        col = col.push(
            text("Press a key or move a device to find it in the list.")
                .size(NOTE)
                .style(text::secondary),
        );
        col.into()
    }

    /// Whether the selected entry has the control for `key`: every key of
    /// its kind for an *All …* entry, what the device supports for a row.
    fn has(&self, key: &str) -> bool {
        match &self.selected {
            Entry::All(_) => true,
            Entry::Device { name, .. } => self
                .device(name)
                .is_none_or(|d| d.supported.is_empty() || d.supported.iter().any(|k| k == key)),
        }
    }

    fn entry_view<'a>(&'a self, config: &'a Config) -> Element<'a, Message> {
        let (inherited, own) = self.settings(config);
        let group = self.selected.group();
        let title = match &self.selected {
            Entry::All(g) => g.all_label().to_owned(),
            Entry::Device { name, .. } => name.clone(),
        };
        let mut col = column![heading_owned(title)].spacing(14);
        let device_row = matches!(self.selected, Entry::Device { .. });

        // The note and *Reset* beside a value set on a device row.
        let marker = |key: &'static str, set: bool| -> Option<Element<'a, Message>> {
            if !device_row {
                return None;
            }
            Some(if set {
                button(text("Reset").size(NOTE))
                    .style(button::text)
                    .on_press(Message::Reset(key))
                    .into()
            } else {
                text("inherited").size(NOTE).style(text::secondary).into()
            })
        };
        let flag =
            |label: &'a str, f: Flag, note: Option<String>| -> Option<Element<'a, Message>> {
                if !self.has(f.key()) {
                    return None;
                }
                let on = f
                    .get(&own)
                    .or_else(|| f.get(&inherited))
                    .unwrap_or_else(|| f.usual());
                let mut control = row![toggler(on).on_toggle(move |v| Message::Flag(f, v))]
                    .spacing(8)
                    .align_y(Alignment::Center);
                if let Some(m) = marker(f.key(), f.get(&own).is_some()) {
                    control = control.push(m);
                }
                Some(setting(label, note, control))
            };
        let level = |label: &'a str, l: Level, range: std::ops::RangeInclusive<f64>, step: f64| {
            if !self.has(l.key()) {
                return None;
            }
            let value = match self.sliding {
                Some((sl, v)) if sl == l => v,
                _ => l
                    .get(&own)
                    .or_else(|| l.get(&inherited))
                    .unwrap_or_else(|| l.usual()),
            };
            let mut control = row![
                slider(range, value, move |v| Message::Slide(l, v))
                    .step(step)
                    .on_release(Message::SlideDone(l))
                    .width(180),
                text(format!("{value:.1}")).size(NOTE).width(32)
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if let Some(m) = marker(l.key(), l.get(&own).is_some()) {
                control = control.push(m);
            }
            Some(setting(label, None, control))
        };
        let pick = |label: &'a str, p: Pick| {
            if !self.has(p.key()) {
                return None;
            }
            let choices: Vec<Choice> = p
                .choices()
                .iter()
                .map(|&(value, label)| Choice { value, label })
                .collect();
            let current = p
                .get(&own)
                .or_else(|| p.get(&inherited))
                .unwrap_or(p.choices()[0].0);
            let selected = choices.iter().find(|c| c.value == current).cloned();
            let mut control =
                row![pick_list(choices, selected, move |c| Message::Pick(p, c)).width(300)]
                    .spacing(8)
                    .align_y(Alignment::Center);
            if let Some(m) = marker(p.key(), p.get(&own).is_some()) {
                control = control.push(m);
            }
            Some(setting(label, None, control))
        };
        let push_all = |col: Column<'a, Message>, items: Vec<Option<Element<'a, Message>>>| {
            items.into_iter().flatten().fold(col, Column::push)
        };

        col = push_all(col, vec![flag("Enabled", Flag::Enabled, None)]);
        match group {
            Group::Keyboards if !device_row => col = col.push(self.keyboard_view(config)),
            Group::Keyboards => {
                col = col.push(
                    text(
                        "Layouts and options are set for all keyboards; per keyboard comes later.",
                    )
                    .size(NOTE)
                    .style(text::secondary),
                );
            }
            Group::Mice => {
                col = push_all(
                    col,
                    vec![
                        level("Pointer speed", Level::Speed, -1.0..=1.0, 0.1),
                        flag(
                            "Acceleration",
                            Flag::Acceleration,
                            Some("Off moves the pointer the same distance at any speed.".into()),
                        ),
                        flag(
                            "Left-handed",
                            Flag::LeftHanded,
                            Some("The right button is the primary one.".into()),
                        ),
                        flag("Natural scrolling", Flag::NaturalScroll, None),
                        level("Scroll speed", Level::ScrollSpeed, 0.1..=10.0, 0.1),
                        flag(
                            "Middle click by pressing both buttons",
                            Flag::MiddleEmulation,
                            None,
                        ),
                        flag(
                            "Scroll by holding a button",
                            Flag::ScrollOnButton,
                            Some("For trackballs and trackpoints.".into()),
                        ),
                    ],
                );
                col = col.push(self.test_area(false));
            }
            Group::Touchpads => {
                let tap = Flag::Tap
                    .get(&own)
                    .or_else(|| Flag::Tap.get(&inherited))
                    .unwrap_or(false);
                let mut items = vec![flag("Tap to click", Flag::Tap, None)];
                if tap {
                    items.push(flag("Tap and drag", Flag::TapDrag, None));
                    items.push(flag(
                        "Drag lock",
                        Flag::TapDragLock,
                        Some("Lifting the finger during a drag does not end it.".into()),
                    ));
                }
                items.extend([
                    pick("Click method", Pick::ClickMethod),
                    pick("Scrolling", Pick::Scrolling),
                    flag("Natural scrolling", Flag::NaturalScroll, None),
                    level("Scroll speed", Level::ScrollSpeed, 0.1..=10.0, 0.1),
                    level("Pointer speed", Level::Speed, -1.0..=1.0, 0.1),
                    flag("Acceleration", Flag::Acceleration, None),
                    flag("Disable while typing", Flag::DisableWhileTyping, None),
                    flag("Left-handed", Flag::LeftHanded, None),
                    flag(
                        "Middle click by pressing both buttons",
                        Flag::MiddleEmulation,
                        None,
                    ),
                ]);
                col = push_all(col, items);
                col = col.push(self.test_area(true));
            }
            Group::Touch => {
                col = col.push(
                    text("Mapping a touch screen to a display comes later.")
                        .size(NOTE)
                        .style(text::secondary),
                );
            }
        }
        if let Some(e) = &self.error {
            col = col.push(warning(e.clone()));
        }
        col.into()
    }

    fn keyboard_view<'a>(&'a self, config: &'a Config) -> Element<'a, Message> {
        let k = &config.keyboard;
        let layouts = layout_list(k);
        let mut list = Column::new().spacing(4);
        for (i, (name, variant)) in layouts.iter().enumerate() {
            let known = self.layouts.iter().find(|l| l.name == *name);
            let description = known.map_or(name.as_str(), |l| l.description.as_str());
            let mut variants: Vec<Choice2> = vec![Choice2 {
                name: String::new(),
                label: "Standard".into(),
            }];
            if let Some(l) = known {
                variants.extend(l.variants.iter().map(|(n, d)| Choice2 {
                    name: n.clone(),
                    label: d.clone(),
                }));
            }
            let selected = variants.iter().find(|c| c.name == *variant).cloned();
            let mut r = row![
                text(if i == 0 {
                    format!("{description} ({name}), default")
                } else {
                    format!("{description} ({name})")
                })
                .size(LABEL)
                .width(Length::Fill),
                pick_list(variants, selected, move |v| Message::Variant(i, v)).width(220),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if i > 0 {
                r = r.push(
                    button(text("Up").size(NOTE))
                        .style(button::text)
                        .on_press(Message::MoveLayout(i)),
                );
            }
            if layouts.len() > 1 {
                r = r.push(
                    button(text("Remove").size(NOTE))
                        .style(button::text)
                        .on_press(Message::RemoveLayout(i)),
                );
            }
            list = list.push(r);
        }
        let mut found = Column::new().spacing(2);
        for l in xkb::search(&self.layouts, &self.layout_query, 8) {
            found = found.push(
                button(text(format!("{} ({})", l.description, l.name)).size(LABEL))
                    .style(button::text)
                    .on_press(Message::AddLayout(l.name.clone())),
            );
        }
        let add = column![
            text_input(
                "Add a layout: type its name, such as German",
                &self.layout_query
            )
            .on_input(Message::LayoutQuery)
            .width(320),
            found
        ]
        .spacing(4);

        let options = options_of(k);
        let switch_choices: Vec<Choice> = SWITCH_KEYS
            .iter()
            .map(|&(value, label)| Choice { value, label })
            .collect();
        let current_switch = options
            .iter()
            .find(|o| o.starts_with("grp:"))
            .copied()
            .unwrap_or("");
        let selected_switch = switch_choices
            .iter()
            .find(|c| c.value == current_switch)
            .cloned();
        let clash = (current_switch == "grp:win_space_toggle")
            .then(|| binding_on(config, "Super+space"))
            .flatten()
            .map(|cmd| format!("Super+Space also runs the binding `{cmd}`."));

        let mut switches = Column::new().spacing(10);
        for &(option, label) in OPTION_SWITCHES {
            let on = options.contains(&option);
            switches = switches.push(setting(
                label,
                None,
                toggler(on).on_toggle(move |v| Message::XkbOption(option, v)),
            ));
        }
        let other: String = self.other_options.clone().unwrap_or_else(|| {
            options
                .iter()
                .filter(|o| !is_shown_option(o))
                .copied()
                .collect::<Vec<_>>()
                .join(",")
        });
        let delay = match self.repeat_sliding {
            Some((Repeat::Delay, v)) => v,
            _ => k.repeat_delay,
        };
        let rate = match self.repeat_sliding {
            Some((Repeat::Rate, v)) => v,
            _ => k.repeat_rate,
        };
        let mut col = column![
            text("Layouts").size(LABEL),
            list,
            add,
            setting(
                "Switch layouts with",
                clash,
                pick_list(switch_choices, selected_switch, Message::SwitchKeys).width(200),
            ),
            text("Options").size(LABEL),
            switches,
            setting(
                "Other XKB options",
                Some("Comma separated, such as `altwin:swap_alt_win`. Enter saves them.".into()),
                text_input("none", &other)
                    .on_input(Message::OtherOptions)
                    .on_submit(Message::OtherOptionsDone)
                    .width(260),
            ),
            setting(
                "Repeat delay",
                Some("How long a key is held before it repeats.".into()),
                row![
                    slider(150..=1000, delay, |v| Message::RepeatSlide(
                        Repeat::Delay,
                        v
                    ))
                    .step(10u32)
                    .on_release(Message::RepeatDone(Repeat::Delay))
                    .width(180),
                    text(format!("{delay} ms")).size(NOTE).width(60)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ),
            setting(
                "Repeat rate",
                None,
                row![
                    slider(5..=80, rate, |v| Message::RepeatSlide(Repeat::Rate, v))
                        .on_release(Message::RepeatDone(Repeat::Rate))
                        .width(180),
                    text(format!("{rate} / s")).size(NOTE).width(60)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ),
            text_input("Type here to try the repeat", &self.type_test)
                .on_input(Message::TypeTest)
                .width(320),
            setting(
                "Num Lock on at start",
                None,
                toggler(k.numlock).on_toggle(Message::NumLock)
            ),
        ]
        .spacing(12);
        if self.layouts.is_empty() {
            col = col.push(
                text("The XKB layout list was not found, so layouts cannot be searched.")
                    .size(NOTE)
                    .style(text::secondary),
            );
        }
        col.into()
    }

    fn test_area<'a>(&'a self, touchpad: bool) -> Element<'a, Message> {
        let seen = match &self.test {
            None => "Click, double-click or scroll here.".to_owned(),
            Some(Test::Left) => "Left click".into(),
            Some(Test::Right) => "Right click".into(),
            Some(Test::Middle) => "Middle click".into(),
            Some(Test::Double) => "Double click".into(),
            Some(Test::Scroll(x, y)) => {
                let v = if *y > 0.0 {
                    "up"
                } else if *y < 0.0 {
                    "down"
                } else {
                    ""
                };
                let h = if *x > 0.0 {
                    "left"
                } else if *x < 0.0 {
                    "right"
                } else {
                    ""
                };
                format!(
                    "Scrolled {v}{}{h}",
                    if v.is_empty() || h.is_empty() {
                        ""
                    } else {
                        " and "
                    }
                )
            }
        };
        let hint = if touchpad {
            "Taps count as clicks."
        } else {
            "Try the buttons and the wheel."
        };
        let area = container(
            column![
                text(seen).size(LABEL),
                text(hint).size(NOTE).style(text::secondary)
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(100)
        .style(container::rounded_box);
        column![
            text("Test area").size(LABEL),
            mouse_area(area)
                .on_press(Message::Test(Test::Left))
                .on_double_click(Message::Test(Test::Double))
                .on_right_press(Message::Test(Test::Right))
                .on_middle_press(Message::Test(Test::Middle))
                .on_scroll(|d| Message::Test(match d {
                    ScrollDelta::Lines { x, y } | ScrollDelta::Pixels { x, y } =>
                        Test::Scroll(x, y),
                }))
        ]
        .spacing(6)
        .into()
    }
}

fn heading_owned<'a, M: 'a>(title: String) -> Element<'a, M> {
    text(title).size(super::HEADING).into()
}

/// The settings `entry` gets from the tables above it, and its own table.
fn inherited_and_own(rules: &[InputRule], entry: &Entry) -> (InputSettings, InputSettings) {
    let kind = entry.group().kind();
    let type_pattern = format!("type:{}", kind.name());
    let table = entry.table();
    let above: Vec<&str> = match entry {
        Entry::All(_) => vec!["*"],
        Entry::Device { .. } => vec!["*", type_pattern.as_str()],
    };
    let mut inherited = InputSettings::defaults(kind);
    for pattern in above {
        for r in rules.iter().filter(|r| r.pattern == pattern) {
            inherited = inherited.merged(&r.settings);
        }
    }
    let own = rules
        .iter()
        .filter(|r| r.pattern == table)
        .fold(InputSettings::default(), |a, r| a.merged(&r.settings));
    (inherited, own)
}

/// `[keyboard] layout` and `variant` as pairs.
fn layout_list(k: &Keyboard) -> Vec<(String, String)> {
    let variants: Vec<&str> = k.variant.split(',').collect();
    k.layout
        .split(',')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(i, l)| {
            (
                l.to_owned(),
                variants.get(i).map_or("", |v| v.trim()).to_owned(),
            )
        })
        .collect()
}

fn options_of(k: &Keyboard) -> Vec<&str> {
    k.options
        .split(',')
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .collect()
}

/// Whether the page shows `option` as its own control.
fn is_shown_option(option: &str) -> bool {
    option.starts_with("grp:") || OPTION_SWITCHES.iter().any(|&(o, _)| o == option)
}

/// The command bound to `keys` in the default mode, if any.
fn binding_on(config: &Config, keys: &str) -> Option<String> {
    let combo = KeyCombo::parse(keys, config.modifier).ok()?;
    config
        .bindings(ri3_core::config::DEFAULT_MODE)
        .iter()
        .find(|b| b.combo == combo)
        .map(|b| b.text.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edits(c: Change) -> Vec<Edit> {
        match c {
            Change::Edits(e) => e,
            other => panic!("{other:?}"),
        }
    }

    fn page(selected: Entry) -> Input {
        let mut p = Input::new(None);
        p.selected = selected;
        p
    }

    fn mouse() -> Entry {
        Entry::Device {
            name: "Logitech G502".into(),
            group: Group::Mice,
        }
    }

    #[test]
    fn a_device_inherits_from_its_type_and_star() {
        let c = Config::parse(
            "[input.\"*\"]\nleft-handed = true\n[input.\"type:pointer\"]\naccel-profile = \"flat\"\n[input.\"Logitech G502\"]\nnatural-scroll = true\n",
        )
        .unwrap();
        let (inherited, own) = inherited_and_own(&c.inputs, &mouse());
        assert_eq!(inherited.left_handed, Some(true));
        assert_eq!(Flag::Acceleration.get(&inherited), Some(false));
        assert_eq!(own.natural_scroll, Some(true));
        assert_eq!(own.left_handed, None);
        // *All mice* gets only `*` from above.
        let (inherited, own) = inherited_and_own(&c.inputs, &Entry::All(Group::Mice));
        assert_eq!(inherited.accel_profile, None);
        assert_eq!(Flag::Acceleration.get(&own), Some(false));
        // Touchpads tap by default.
        let (inherited, _) = inherited_and_own(&c.inputs, &Entry::All(Group::Touchpads));
        assert_eq!(inherited.tap, Some(true));
    }

    #[test]
    fn a_device_row_writes_its_own_table_and_resets() {
        let c = Config::default();
        let mut p = page(mouse());
        assert_eq!(
            edits(p.update(Message::Flag(Flag::Acceleration, false), &c)),
            vec![Edit::set(
                &["input", "Logitech G502", "accel-profile"],
                "flat"
            )]
        );
        // The same as inherited is still written for a device.
        assert_eq!(
            edits(p.update(Message::Flag(Flag::NaturalScroll, false), &c)),
            vec![Edit::set(
                &["input", "Logitech G502", "natural-scroll"],
                false
            )]
        );
        assert_eq!(
            edits(p.update(Message::Reset("natural-scroll"), &c)),
            vec![Edit::remove(&["input", "Logitech G502", "natural-scroll"])]
        );
    }

    #[test]
    fn an_all_entry_writes_nothing_for_the_default() {
        let c = Config::default();
        let mut p = page(Entry::All(Group::Touchpads));
        // Touchpads tap by default: switching it on again removes the key.
        assert_eq!(
            edits(p.update(Message::Flag(Flag::Tap, true), &c)),
            vec![Edit::remove(&["input", "type:touchpad", "tap"])]
        );
        assert_eq!(
            edits(p.update(Message::Flag(Flag::Tap, false), &c)),
            vec![Edit::set(&["input", "type:touchpad", "tap"], false)]
        );
        assert_eq!(
            edits(p.update(
                Message::Pick(
                    Pick::ClickMethod,
                    Choice {
                        value: "clickfinger",
                        label: ""
                    }
                ),
                &c
            )),
            vec![Edit::set(
                &["input", "type:touchpad", "click-method"],
                "clickfinger"
            )]
        );
    }

    #[test]
    fn sliders_write_when_let_go() {
        let c = Config::default();
        let mut p = page(Entry::All(Group::Mice));
        assert!(matches!(
            p.update(Message::Slide(Level::Speed, 0.3), &c),
            Change::None
        ));
        assert_eq!(
            edits(p.update(Message::SlideDone(Level::Speed), &c)),
            vec![Edit::set(&["input", "type:pointer", "accel-speed"], 0.3)]
        );
        // Back to the usual value: nothing written.
        p.update(Message::Slide(Level::ScrollSpeed, 1.0), &c);
        assert_eq!(
            edits(p.update(Message::SlideDone(Level::ScrollSpeed), &c)),
            vec![Edit::remove(&["input", "type:pointer", "scroll-factor"])]
        );
        // A release without a drag does nothing.
        assert!(matches!(
            p.update(Message::SlideDone(Level::Speed), &c),
            Change::None
        ));
    }

    #[test]
    fn layouts_and_variants() {
        let c =
            Config::parse("[keyboard]\nlayout = \"us,de\"\nvariant = \",nodeadkeys\"\n").unwrap();
        assert_eq!(
            layout_list(&c.keyboard),
            vec![
                ("us".to_owned(), String::new()),
                ("de".to_owned(), "nodeadkeys".to_owned())
            ]
        );
        let mut p = page(Entry::All(Group::Keyboards));
        assert_eq!(
            edits(p.update(Message::AddLayout("ru".into()), &c)),
            vec![
                Edit::set(&["keyboard", "layout"], "us,de,ru"),
                Edit::set(&["keyboard", "variant"], ",nodeadkeys,"),
            ]
        );
        assert_eq!(
            edits(p.update(Message::MoveLayout(1), &c)),
            vec![
                Edit::set(&["keyboard", "layout"], "de,us"),
                Edit::set(&["keyboard", "variant"], "nodeadkeys,"),
            ]
        );
        // Back to the default `us` alone: both keys go.
        assert_eq!(
            edits(p.update(Message::RemoveLayout(1), &c)),
            vec![
                Edit::remove(&["keyboard", "layout"]),
                Edit::remove(&["keyboard", "variant"]),
            ]
        );
        let one = Config::default();
        assert!(matches!(
            p.update(Message::RemoveLayout(0), &one),
            Change::None
        ));
    }

    #[test]
    fn options_switches_and_the_switch_keys() {
        let c =
            Config::parse("[keyboard]\noptions = \"caps:escape,altwin:swap_alt_win\"\n").unwrap();
        let mut p = page(Entry::All(Group::Keyboards));
        assert_eq!(
            edits(p.update(
                Message::SwitchKeys(Choice {
                    value: "grp:alt_shift_toggle",
                    label: ""
                }),
                &c
            )),
            vec![Edit::set(
                &["keyboard", "options"],
                "caps:escape,altwin:swap_alt_win,grp:alt_shift_toggle"
            )]
        );
        // Caps Lock as Ctrl replaces Caps Lock as Escape.
        assert_eq!(
            edits(p.update(Message::XkbOption("ctrl:nocaps", true), &c)),
            vec![Edit::set(
                &["keyboard", "options"],
                "altwin:swap_alt_win,ctrl:nocaps"
            )]
        );
        // Other options keep the shown ones.
        p.update(Message::OtherOptions("compose:menu, ".into()), &c);
        assert_eq!(
            edits(p.update(Message::OtherOptionsDone, &c)),
            vec![Edit::set(
                &["keyboard", "options"],
                "caps:escape,compose:menu"
            )]
        );
    }

    #[test]
    fn repeat_and_num_lock() {
        let c = Config::default();
        let mut p = page(Entry::All(Group::Keyboards));
        p.update(Message::RepeatSlide(Repeat::Delay, 250), &c);
        assert_eq!(
            edits(p.update(Message::RepeatDone(Repeat::Delay), &c)),
            vec![Edit::set(&["keyboard", "repeat-delay"], 250)]
        );
        assert_eq!(
            edits(p.update(Message::NumLock(true), &c)),
            vec![Edit::set(&["keyboard", "numlock"], true)]
        );
    }

    #[test]
    fn a_device_not_connected_can_be_forgotten() {
        let c = Config::default();
        let mut p = page(Entry::All(Group::Mice));
        assert_eq!(
            edits(p.update(Message::Forget("Old Mouse".into()), &c)),
            vec![Edit::remove(&["input", "Old Mouse"])]
        );
    }

    #[test]
    fn controls_follow_what_a_device_supports() {
        let mut p = page(mouse());
        p.set_devices(vec![InputInfo {
            name: "Logitech G502".into(),
            kind: DeviceKind::Pointer,
            settings: InputSettings::default(),
            supported: vec!["accel-speed".into(), "natural-scroll".into()],
        }]);
        assert!(p.has("accel-speed"));
        assert!(!p.has("tap"));
        p.selected = Entry::All(Group::Mice);
        assert!(p.has("tap"));
    }
}
