//! The Bluetooth page (`spec/settings.md`, RFC 0009): the adapter, this
//! computer's name and visibility, the paired devices, and the pairing
//! view: prepare, choose, pair, set up. BlueZ and PipeWire keep all of
//! it; the page writes nothing to the config.

use std::time::{Duration, Instant};

use iced::widget::{
    Column, button, checkbox, column, container, pick_list, row, text, text_input, toggler,
};
use iced::{Alignment, Element, Length};
use ri3_services::bluetooth::{
    Answer, Device, Kind, Prompt, Request, State, bars, has_microphone, profiles,
};
use ri3_services::sound;

use super::{LABEL, NOTE, heading, warning};

/// Visibility is asked for again this often; BlueZ ends it after 3
/// minutes, so a window that dies does not leave the computer visible.
pub const RENEW_VISIBLE: Duration = Duration::from_secs(120);
/// Scanning stops after this long.
pub const SCAN_TIME: Duration = Duration::from_secs(60);
/// How long *Use for sound now* waits for the device's sound to appear.
pub const SOUND_WAIT: Duration = Duration::from_secs(5);

/// The filter above the list of devices found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Audio,
    Input,
    Phones,
    Other,
}

impl Filter {
    const ALL: [Self; 5] = [
        Self::All,
        Self::Audio,
        Self::Input,
        Self::Phones,
        Self::Other,
    ];

    fn keeps(self, kind: Kind) -> bool {
        match self {
            Self::All => true,
            Self::Audio => kind.is_audio(),
            Self::Input => kind.is_input(),
            Self::Phones => kind == Kind::Phone,
            Self::Other => !kind.is_audio() && !kind.is_input() && kind != Kind::Phone,
        }
    }
}

impl std::fmt::Display for Filter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::All => "All",
            Self::Audio => "Audio",
            Self::Input => "Input",
            Self::Phones => "Phones",
            Self::Other => "Other",
        })
    }
}

/// The sound profile of a headset: quality or the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    High,
    Headset,
}

impl Quality {
    const ALL: [Self; 2] = [Self::High, Self::Headset];

    /// Whether a card profile name is this choice.
    fn matches(self, profile: &str) -> bool {
        match self {
            Self::High => profile.starts_with("a2dp-sink"),
            Self::Headset => profile.starts_with("headset-head-unit"),
        }
    }
}

impl std::fmt::Display for Quality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::High => "High quality (no microphone)",
            Self::Headset => "Headset (with microphone, lower quality)",
        })
    }
}

/// Where the pairing view is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    Choose,
    Pair(String),
    SetUp(String),
}

#[derive(Debug)]
struct Pairing {
    stage: Stage,
    filter: Filter,
    unnamed: bool,
    /// Devices found, in the order shown: a new one goes in by strength
    /// and does not move the others.
    order: Vec<String>,
    scan_since: Option<Instant>,
    use_sound: bool,
    /// Waiting for the paired device's sound: its address and since when.
    sound_wait: Option<(String, Instant)>,
    sound_note: Option<&'static str>,
    key_test: String,
}

impl Pairing {
    fn new() -> Self {
        Self {
            stage: Stage::Choose,
            filter: Filter::All,
            unnamed: false,
            order: Vec::new(),
            scan_since: Some(Instant::now()),
            use_sound: true,
            sound_wait: None,
            sound_note: None,
            key_test: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Power(bool),
    Adapter(String),
    Alias(String),
    AliasDone,
    Visible(bool),
    /// Connects or disconnects a paired device.
    Connection(String),
    Expand(String),
    Trust(String, bool),
    Block(String, bool),
    Rename(String, String),
    RenameDone,
    SoundSettings(String),
    Remove(String),
    RemoveSure,
    Cancel,
    Answer(u32, Answer),
    Pin(String),
    AddDevice,
    Filter(Filter),
    Unnamed(bool),
    StopScan,
    ScanAgain,
    Pair(String),
    CancelPair,
    RemoveAndPair(String),
    UseSound(bool),
    Quality(Quality),
    TestSound,
    KeyTest(String),
    PairAnother,
    Done,
    Tick,
}

/// What the window does after a message.
#[derive(Debug, Default)]
pub struct Out {
    pub bluetooth: Vec<Request>,
    pub sound: Vec<sound::Request>,
    /// Open the Sound page, with this card shown.
    pub sound_page: Option<Option<u32>>,
}

impl Out {
    fn bt(r: Request) -> Self {
        Self {
            bluetooth: vec![r],
            ..Self::default()
        }
    }

    fn bts(r: Vec<Request>) -> Self {
        Self {
            bluetooth: r,
            ..Self::default()
        }
    }
}

#[derive(Debug, Default)]
pub struct Bluetooth {
    pairing: Option<Pairing>,
    expanded: Option<String>,
    remove: Option<String>,
    rename: Option<(String, String)>,
    alias: Option<String>,
    /// The user turned visibility on, and when it was last asked for.
    visible: Option<Instant>,
    pin: String,
}

/// The sound server's name part for a device: `00_11_22_33_44_55`.
fn sound_id(address: &str) -> String {
    address.replace(':', "_")
}

/// The sound card of a Bluetooth device.
fn card<'a>(address: &str, sound: &'a sound::State) -> Option<&'a sound::Card> {
    let id = sound_id(address);
    sound
        .cards
        .iter()
        .find(|c| c.bluetooth && c.name.contains(&id))
}

impl Bluetooth {
    /// The page is left: nothing stays visible or scanning.
    pub fn left(&mut self) -> Vec<Request> {
        let mut out = Vec::new();
        if self.visible.take().is_some() || self.pairing.is_some() {
            out.push(Request::Discoverable(false));
        }
        if self.pairing.take().is_some() {
            out.push(Request::Scan(false));
        }
        out
    }

    /// The Bluetooth state changed: new devices go into the list of the
    /// pairing view, and a device paired and connected moves to set-up.
    pub fn changed(&mut self, state: &State, sound_state: &sound::State) -> Vec<sound::Request> {
        let Some(p) = &mut self.pairing else {
            return Vec::new();
        };
        let found: Vec<&Device> = state.devices.iter().filter(|d| !d.paired).collect();
        p.order
            .retain(|path| found.iter().any(|d| d.path == *path) || p.stage != Stage::Choose);
        for d in &found {
            if p.order.contains(&d.path) {
                continue;
            }
            let strength = d.rssi.unwrap_or(i16::MIN);
            let at = p.order.iter().position(|o| {
                state
                    .device(o)
                    .is_some_and(|other| other.rssi.unwrap_or(i16::MIN) < strength)
            });
            match at {
                Some(i) => p.order.insert(i, d.path.clone()),
                None => p.order.push(d.path.clone()),
            }
        }
        if let Stage::Pair(path) = &p.stage
            && let Some(d) = state.device(path)
            && d.paired
            && d.connected
            && state.busy(path).is_none()
        {
            if d.kind.is_audio() && p.use_sound {
                p.sound_wait = Some((d.address.clone(), Instant::now()));
            }
            p.stage = Stage::SetUp(path.clone());
        }
        self.follow_sound(sound_state)
    }

    /// *Use for sound now*: the device's output (and microphone) become
    /// the defaults once the sound server has them.
    pub fn follow_sound(&mut self, sound_state: &sound::State) -> Vec<sound::Request> {
        let Some(p) = &mut self.pairing else {
            return Vec::new();
        };
        let Some((address, since)) = p.sound_wait.clone() else {
            return Vec::new();
        };
        let id = sound_id(&address);
        let output = sound_state.outputs.iter().find(|d| d.name.contains(&id));
        let Some(output) = output else {
            if since.elapsed() >= SOUND_WAIT {
                p.sound_wait = None;
                p.sound_note =
                    Some("The device's sound did not appear; pick it on the Sound page.");
            }
            return Vec::new();
        };
        p.sound_wait = None;
        let mut out = vec![sound::Request::DefaultOutput(output.name.clone())];
        if let Some(input) = sound_state.inputs.iter().find(|d| d.name.contains(&id)) {
            out.push(sound::Request::DefaultInput(input.name.clone()));
        }
        out
    }

    pub fn update(&mut self, message: Message, state: &State, sound_state: &sound::State) -> Out {
        match message {
            Message::Power(on) => Out::bt(Request::Power(on)),
            Message::Adapter(path) => Out::bt(Request::Adapter(path)),
            Message::Alias(s) => {
                self.alias = Some(s);
                Out::default()
            }
            Message::AliasDone => match self.alias.take() {
                Some(name) if !name.trim().is_empty() => {
                    Out::bt(Request::Alias(name.trim().to_owned()))
                }
                _ => Out::default(),
            },
            Message::Visible(on) => {
                self.visible = on.then(Instant::now);
                Out::bt(Request::Discoverable(on))
            }
            Message::Connection(path) => match state.device(&path) {
                _ if state.busy(&path).is_some() => Out::default(),
                Some(d) if d.connected => Out::bt(Request::Disconnect(path)),
                Some(_) => Out::bt(Request::Connect(path)),
                None => Out::default(),
            },
            Message::Expand(path) => {
                if self.expanded.as_deref() == Some(path.as_str()) {
                    self.expanded = None;
                } else {
                    self.expanded = Some(path);
                }
                self.rename = None;
                self.remove = None;
                Out::default()
            }
            Message::Trust(path, on) => Out::bt(Request::Trust(path, on)),
            Message::Block(path, on) => Out::bt(Request::Block(path, on)),
            Message::Rename(path, s) => {
                self.rename = Some((path, s));
                Out::default()
            }
            Message::RenameDone => match self.rename.take() {
                Some((path, name)) if !name.trim().is_empty() => {
                    Out::bt(Request::Rename(path, name.trim().to_owned()))
                }
                _ => Out::default(),
            },
            Message::SoundSettings(path) => Out {
                sound_page: Some(
                    state
                        .device(&path)
                        .and_then(|d| card(&d.address, sound_state))
                        .map(|c| c.index),
                ),
                ..Out::default()
            },
            Message::Remove(path) => {
                self.remove = Some(path);
                Out::default()
            }
            Message::RemoveSure => match self.remove.take() {
                Some(path) => {
                    self.expanded = None;
                    Out::bt(Request::Remove(path))
                }
                None => Out::default(),
            },
            Message::Cancel => {
                self.remove = None;
                self.rename = None;
                Out::default()
            }
            Message::Answer(id, answer) => {
                self.pin.clear();
                Out::bt(Request::Answer(id, answer))
            }
            Message::Pin(s) => {
                self.pin = s
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .take(16)
                    .collect();
                Out::default()
            }
            Message::AddDevice => {
                self.pairing = Some(Pairing::new());
                let mut r = Vec::new();
                if state.adapter().is_some_and(|a| !a.powered) {
                    r.push(Request::Power(true));
                }
                r.extend([Request::Discoverable(true), Request::Scan(true)]);
                Out::bts(r)
            }
            Message::Filter(f) => {
                if let Some(p) = &mut self.pairing {
                    p.filter = f;
                }
                Out::default()
            }
            Message::Unnamed(on) => {
                if let Some(p) = &mut self.pairing {
                    p.unnamed = on;
                }
                Out::default()
            }
            Message::StopScan => {
                if let Some(p) = &mut self.pairing {
                    p.scan_since = None;
                }
                Out::bt(Request::Scan(false))
            }
            Message::ScanAgain => {
                if let Some(p) = &mut self.pairing {
                    p.scan_since = Some(Instant::now());
                    p.stage = Stage::Choose;
                }
                Out::bt(Request::Scan(true))
            }
            Message::Pair(path) => {
                if let Some(p) = &mut self.pairing {
                    p.stage = Stage::Pair(path.clone());
                    p.scan_since = None;
                }
                // Scanning slows pairing down.
                Out::bts(vec![Request::Scan(false), Request::Pair(path)])
            }
            Message::CancelPair => match self.pairing.as_mut().map(|p| p.stage.clone()) {
                Some(Stage::Pair(path)) => {
                    if let Some(p) = &mut self.pairing {
                        p.stage = Stage::Choose;
                    }
                    Out::bt(Request::Cancel(path))
                }
                _ => Out::default(),
            },
            Message::RemoveAndPair(path) => {
                if let Some(p) = &mut self.pairing {
                    p.stage = Stage::Pair(path.clone());
                }
                Out::bts(vec![Request::Remove(path.clone()), Request::Pair(path)])
            }
            Message::UseSound(on) => {
                if let Some(p) = &mut self.pairing {
                    p.use_sound = on;
                    if on
                        && let Stage::SetUp(path) = &p.stage
                        && let Some(d) = state.device(path)
                    {
                        p.sound_wait = Some((d.address.clone(), Instant::now()));
                    }
                }
                Out {
                    sound: self.follow_sound(sound_state),
                    ..Out::default()
                }
            }
            Message::Quality(q) => {
                let Some(d) = self.setup_device(state) else {
                    return Out::default();
                };
                let Some(c) = card(&d.address, sound_state) else {
                    return Out::default();
                };
                let profile = c
                    .profiles
                    .iter()
                    .filter(|p| p.available && q.matches(&p.name))
                    .map(|p| p.name.clone())
                    .next();
                match profile {
                    Some(p) => Out {
                        sound: vec![sound::Request::Profile(c.index, p)],
                        ..Out::default()
                    },
                    None => Out::default(),
                }
            }
            Message::TestSound => {
                let Some(d) = self.setup_device(state) else {
                    return Out::default();
                };
                let id = sound_id(&d.address);
                match sound_state.outputs.iter().find(|o| o.name.contains(&id)) {
                    Some(o) => Out {
                        sound: vec![sound::Request::TestSound(o.name.clone())],
                        ..Out::default()
                    },
                    None => Out::default(),
                }
            }
            Message::KeyTest(s) => {
                if let Some(p) = &mut self.pairing {
                    p.key_test = s;
                }
                Out::default()
            }
            Message::PairAnother => {
                if let Some(p) = &mut self.pairing {
                    *p = Pairing::new();
                }
                Out::bts(vec![Request::Discoverable(true), Request::Scan(true)])
            }
            Message::Done => {
                self.pairing = None;
                let mut r = vec![Request::Scan(false)];
                if self.visible.is_none() {
                    r.push(Request::Discoverable(false));
                }
                Out::bts(r)
            }
            Message::Tick => self.tick(sound_state),
        }
    }

    fn tick(&mut self, sound_state: &sound::State) -> Out {
        let mut out = Out::default();
        if let Some(since) = self.visible
            && since.elapsed() >= RENEW_VISIBLE
        {
            self.visible = Some(Instant::now());
            out.bluetooth.push(Request::Discoverable(true));
        }
        if let Some(p) = &mut self.pairing
            && let Some(since) = p.scan_since
            && since.elapsed() >= SCAN_TIME
        {
            p.scan_since = None;
            out.bluetooth.push(Request::Scan(false));
        }
        out.sound = self.follow_sound(sound_state);
        out
    }

    fn setup_device<'a>(&self, state: &'a State) -> Option<&'a Device> {
        match &self.pairing.as_ref()?.stage {
            Stage::SetUp(path) => state.device(path),
            _ => None,
        }
    }

    pub fn view<'a>(
        &'a self,
        state: &'a State,
        sound_state: &'a sound::State,
    ) -> Element<'a, Message> {
        let adapter = state.adapter();
        let powered = adapter.is_some_and(|a| a.powered);
        let mut col = column![
            row![
                heading("Bluetooth"),
                container(
                    toggler(powered).on_toggle_maybe(adapter.is_some().then_some(Message::Power))
                )
                .width(Length::Fill)
                .align_x(Alignment::End),
            ]
            .align_y(Alignment::Center)
        ]
        .spacing(14);
        if !state.service {
            return col
                .push(text("Bluetooth service is not running").size(LABEL))
                .push(
                    text("Start it with `systemctl start bluetooth`.")
                        .size(NOTE)
                        .style(text::secondary),
                )
                .into();
        }
        let Some(adapter) = adapter else {
            return col.push(text("No Bluetooth adapter").size(LABEL)).into();
        };
        if state.adapters.len() > 1 {
            let names: Vec<String> = state
                .adapters
                .iter()
                .map(|a| format!("{} ({})", a.name, a.address))
                .collect();
            let current = names
                .get(
                    state
                        .adapters
                        .iter()
                        .position(|a| a.path == state.adapter)
                        .unwrap_or(0),
                )
                .cloned();
            let paths: Vec<String> = state.adapters.iter().map(|a| a.path.clone()).collect();
            let names2 = names.clone();
            col = col.push(
                row![
                    text("Adapter").size(LABEL).width(Length::Fill),
                    pick_list(names, current, move |n| {
                        let i = names2.iter().position(|x| *x == n).unwrap_or(0);
                        Message::Adapter(paths.get(i).cloned().unwrap_or_default())
                    })
                    .width(260),
                ]
                .align_y(Alignment::Center),
            );
        }
        if let Some(e) = &state.error {
            col = col.push(warning(e.clone()));
        }
        if let Some(p) = &state.prompt {
            col = col.push(self.prompt_view(p, state));
        }
        if !powered {
            return col
                .push(text("Bluetooth is off").size(LABEL))
                .push(button(text("Turn on").size(NOTE)).on_press(Message::Power(true)))
                .into();
        }
        if let Some(p) = &self.pairing {
            return col.push(self.pairing_view(p, state, sound_state)).into();
        }
        let alias = self.alias.clone().unwrap_or_else(|| adapter.name.clone());
        col = col
            .push(text("This computer").size(LABEL).style(text::secondary))
            .push(
                row![
                    text("Name").size(LABEL).width(Length::Fill),
                    text_input("name", &alias)
                        .on_input(Message::Alias)
                        .on_submit(Message::AliasDone)
                        .size(NOTE)
                        .width(220),
                ]
                .align_y(Alignment::Center),
            )
            .push(
                row![
                    column![
                        text("Visible to other devices").size(LABEL),
                        text("Only while this page is shown.")
                            .size(NOTE)
                            .style(text::secondary),
                    ]
                    .width(Length::Fill),
                    toggler(self.visible.is_some()).on_toggle(Message::Visible),
                ]
                .align_y(Alignment::Center),
            );
        col = col.push(
            row![
                text("My devices")
                    .size(LABEL)
                    .style(text::secondary)
                    .width(Length::Fill),
                button(text("Add device…").size(NOTE)).on_press(Message::AddDevice),
            ]
            .align_y(Alignment::Center),
        );
        let paired = state.paired();
        if paired.is_empty() {
            col = col.push(text("No paired devices").size(NOTE).style(text::secondary));
        }
        for d in paired {
            col = col.push(self.device_row(d, state));
            if self.expanded.as_deref() == Some(d.path.as_str()) {
                col = col.push(self.details(d, state));
            }
        }
        col.into()
    }

    fn device_row<'a>(&self, d: &'a Device, state: &'a State) -> Element<'a, Message> {
        let status = if let Some(b) = state.busy(&d.path) {
            b.to_string()
        } else if let Some(f) = state.failure(&d.path) {
            f.message()
        } else if d.connected {
            "Connected".to_owned()
        } else {
            "Not connected".to_owned()
        };
        let failed = state.failure(&d.path).is_some() && state.busy(&d.path).is_none();
        let battery = d.battery.map(|b| format!("🔋 {b} %")).unwrap_or_default();
        button(
            row![
                text(d.kind.icon()).size(LABEL).width(28),
                text(d.name.clone()).size(LABEL).width(Length::Fill),
                text(battery).size(NOTE).width(70),
                text(status)
                    .size(NOTE)
                    .style(if failed {
                        text::danger
                    } else {
                        text::secondary
                    })
                    .width(Length::Shrink),
                text(if self.expanded.as_deref() == Some(d.path.as_str()) {
                    "▴"
                } else {
                    "▾"
                })
                .size(LABEL),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .style(button::text)
        .width(Length::Fill)
        .on_press(Message::Expand(d.path.clone()))
        .into()
    }

    fn details<'a>(&'a self, d: &'a Device, state: &'a State) -> Element<'a, Message> {
        let offers = profiles(&d.uuids);
        let mut col = column![
            text(format!("{} · {}", d.kind, d.address))
                .size(NOTE)
                .style(text::secondary),
        ]
        .spacing(8);
        if !offers.is_empty() {
            col = col.push(
                text(format!("Offers: {}", offers.join(", ")))
                    .size(NOTE)
                    .style(text::secondary),
            );
        }
        let path = d.path.clone();
        let name = match &self.rename {
            Some((p, n)) if *p == d.path => n.clone(),
            _ => d.name.clone(),
        };
        let p1 = d.path.clone();
        let p2 = d.path.clone();
        col = col.push(
            row![
                text("Name").size(NOTE).width(90),
                text_input("name", &name)
                    .on_input(move |s| Message::Rename(path.clone(), s))
                    .on_submit(Message::RenameDone)
                    .size(NOTE)
                    .width(220),
            ]
            .align_y(Alignment::Center),
        );
        col = col.push(
            row![
                toggler(d.trusted)
                    .label("Trusted: connects without asking")
                    .text_size(NOTE)
                    .on_toggle(move |on| Message::Trust(p1.clone(), on)),
                toggler(d.blocked)
                    .label("Blocked")
                    .text_size(NOTE)
                    .on_toggle(move |on| Message::Block(p2.clone(), on)),
            ]
            .spacing(24),
        );
        let busy = state.busy(&d.path);
        let connection = match busy {
            Some(b) => b.to_string(),
            None if d.connected => "Disconnect".to_owned(),
            None => "Connect".to_owned(),
        };
        let mut buttons = row![
            button(text(connection).size(NOTE))
                .on_press_maybe(busy.is_none().then(|| Message::Connection(d.path.clone())))
        ]
        .spacing(8);
        if d.kind.is_audio() {
            buttons = buttons.push(
                button(text("Sound settings").size(NOTE))
                    .style(button::secondary)
                    .on_press(Message::SoundSettings(d.path.clone())),
            );
        }
        if self.remove.as_deref() == Some(d.path.as_str()) {
            buttons = buttons
                .push(text("Remove it? It must be paired again to be used.").size(NOTE))
                .push(
                    button(text("Remove").size(NOTE))
                        .style(button::danger)
                        .on_press(Message::RemoveSure),
                )
                .push(
                    button(text("Cancel").size(NOTE))
                        .style(button::secondary)
                        .on_press(Message::Cancel),
                );
        } else {
            buttons = buttons.push(
                button(text("Remove").size(NOTE))
                    .style(button::text)
                    .on_press(Message::Remove(d.path.clone())),
            );
        }
        col = col.push(buttons.align_y(Alignment::Center));
        container(col)
            .padding(10)
            .style(container::rounded_box)
            .into()
    }

    fn prompt_view<'a>(&'a self, p: &'a Prompt, state: &'a State) -> Element<'a, Message> {
        let who = state
            .device(p.device())
            .map_or_else(|| "A device".to_owned(), |d| d.name.clone());
        let yes_no = |id: u32| {
            row![
                button(text("Yes").size(NOTE)).on_press(Message::Answer(id, Answer::Yes)),
                button(text("No").size(NOTE))
                    .style(button::secondary)
                    .on_press(Message::Answer(id, Answer::No)),
            ]
            .spacing(8)
        };
        let body: Element<'a, Message> = match p {
            Prompt::Confirm { id, passkey, .. } => column![
                text(format!("Does {who} show {passkey:06}?")).size(LABEL),
                yes_no(*id),
            ]
            .spacing(8)
            .into(),
            Prompt::TypePasskey {
                passkey, entered, ..
            } => {
                let digits = format!("{passkey:06}");
                let typed = usize::from(*entered).min(digits.len());
                column![
                    text(format!("Type this on {who}:")).size(LABEL),
                    row![
                        text(digits.get(..typed).unwrap_or("").to_owned())
                            .size(32)
                            .style(text::secondary),
                        text(digits.get(typed..).unwrap_or("").to_owned()).size(32),
                    ],
                    text("Then press Enter on the keyboard.").size(NOTE),
                ]
                .spacing(6)
                .into()
            }
            Prompt::TypePin { pin, .. } => column![
                text(format!("Type this on {who}:")).size(LABEL),
                text(pin.clone()).size(32),
                text("Then press Enter on the keyboard.").size(NOTE),
            ]
            .spacing(6)
            .into(),
            Prompt::EnterPin { id, .. } | Prompt::EnterPasskey { id, .. } => {
                let id = *id;
                let passkey = matches!(p, Prompt::EnterPasskey { .. });
                let answer = if passkey {
                    self.pin.parse::<u32>().ok().map(Answer::Passkey)
                } else {
                    (!self.pin.is_empty()).then(|| Answer::Pin(self.pin.clone()))
                };
                let mut r = row![
                    text_input("PIN", &self.pin)
                        .on_input(Message::Pin)
                        .on_submit_maybe(answer.clone().map(|a| Message::Answer(id, a)))
                        .size(NOTE)
                        .width(140),
                    button(text("Pair").size(NOTE))
                        .on_press_maybe(answer.map(|a| Message::Answer(id, a))),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                if !passkey {
                    for fixed in ["0000", "1234"] {
                        r = r.push(
                            button(text(fixed).size(NOTE))
                                .style(button::secondary)
                                .on_press(Message::Answer(id, Answer::Pin(fixed.to_owned()))),
                        );
                    }
                }
                r = r.push(
                    button(text("Cancel").size(NOTE))
                        .style(button::text)
                        .on_press(Message::Answer(id, Answer::No)),
                );
                column![
                    text(format!("Enter the PIN of {who}")).size(LABEL),
                    text("Older headsets and speakers often use 0000 or 1234.")
                        .size(NOTE)
                        .style(text::secondary),
                    r,
                ]
                .spacing(6)
                .into()
            }
            Prompt::Authorize { id, service, .. } => column![
                text(match service {
                    Some(_) => format!("{who} wants to connect. Allow it?"),
                    None => format!("{who} wants to pair. Allow it?"),
                })
                .size(LABEL),
                yes_no(*id),
            ]
            .spacing(8)
            .into(),
        };
        container(body)
            .padding(12)
            .width(Length::Fill)
            .style(container::rounded_box)
            .into()
    }

    fn pairing_view<'a>(
        &'a self,
        p: &'a Pairing,
        state: &'a State,
        sound_state: &'a sound::State,
    ) -> Element<'a, Message> {
        match &p.stage {
            Stage::Choose => self.choose_view(p, state),
            Stage::Pair(path) => pair_view(path, state),
            Stage::SetUp(path) => match state.device(path) {
                Some(d) => setup_view(p, d, sound_state, self.rename.as_ref()),
                None => pair_view(path, state),
            },
        }
    }

    fn choose_view<'a>(&'a self, p: &'a Pairing, state: &'a State) -> Element<'a, Message> {
        let scanning = p.scan_since.is_some();
        let mut col = column![
            row![
                text("Add a device").size(LABEL).width(Length::Fill),
                button(text("Close").size(NOTE))
                    .style(button::secondary)
                    .on_press(Message::Done),
            ]
            .align_y(Alignment::Center),
            hints(),
            row![
                pick_list(Filter::ALL, Some(p.filter), Message::Filter)
                    .text_size(NOTE)
                    .width(110),
                checkbox(p.unnamed)
                    .label("Show unnamed devices")
                    .text_size(NOTE)
                    .on_toggle(Message::Unnamed),
                container(if scanning {
                    button(text("Stop").size(NOTE))
                        .style(button::secondary)
                        .on_press(Message::StopScan)
                } else {
                    button(text("Scan again").size(NOTE)).on_press(Message::ScanAgain)
                })
                .width(Length::Fill)
                .align_x(Alignment::End),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ]
        .spacing(10);
        let shown: Vec<&Device> = p
            .order
            .iter()
            .filter_map(|path| state.device(path))
            .filter(|d| !d.paired && p.filter.keeps(d.kind) && (p.unnamed || d.named))
            .collect();
        if shown.is_empty() {
            col = col.push(
                text(if scanning {
                    "Searching…"
                } else {
                    "Nothing found. Put the device in pairing mode and scan again."
                })
                .size(NOTE)
                .style(text::secondary),
            );
        }
        let mut list = Column::new().spacing(2);
        for d in shown {
            list = list.push(
                button(
                    row![
                        text(d.kind.icon()).size(LABEL).width(28),
                        text(d.name.clone()).size(LABEL).width(Length::Fill),
                        text(d.kind.to_string()).size(NOTE).width(120),
                        text(signal(d)).size(NOTE).width(48),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .style(button::text)
                .width(Length::Fill)
                .on_press(Message::Pair(d.path.clone())),
            );
        }
        col.push(list).into()
    }
}

/// The hint for putting a device in pairing mode, by kind.
fn hints<'a>() -> Element<'a, Message> {
    column![
        text("Headphones and speakers: hold the power or Bluetooth button until the light blinks.")
            .size(NOTE),
        text("Keyboards and mice: press the pairing or connect button.").size(NOTE),
        text("Phones: open Bluetooth settings on the phone.").size(NOTE),
    ]
    .spacing(2)
    .into()
}

fn signal(d: &Device) -> String {
    let n = usize::from(bars(d.rssi));
    ['▂', '▄', '▆', '█']
        .iter()
        .enumerate()
        .map(|(i, &c)| if i < n { c } else { '_' })
        .collect()
}

fn pair_view<'a>(path: &'a str, state: &'a State) -> Element<'a, Message> {
    let name = state
        .device(path)
        .map_or_else(|| path.to_owned(), |d| d.name.clone());
    let mut col = column![text(name).size(LABEL)].spacing(10);
    if let Some(b) = state.busy(path) {
        col = col.push(text(b.to_string()).size(LABEL)).push(
            button(text("Cancel").size(NOTE))
                .style(button::secondary)
                .on_press(Message::CancelPair),
        );
    } else if let Some(f) = state.failure(path) {
        col = col.push(text(f.message()).size(LABEL).style(text::danger));
        let mut r = row![
            button(text("Try again").size(NOTE)).on_press(Message::Pair(path.to_owned())),
            button(text("Back").size(NOTE))
                .style(button::secondary)
                .on_press(Message::ScanAgain),
        ]
        .spacing(8);
        if *f == ri3_services::bluetooth::Failure::AlreadyPaired {
            r = r.push(
                button(text("Remove and pair again").size(NOTE))
                    .on_press(Message::RemoveAndPair(path.to_owned())),
            );
        }
        col = col.push(r);
    } else {
        col = col.push(text("Pairing…").size(LABEL));
    }
    col.into()
}

fn setup_view<'a>(
    p: &'a Pairing,
    d: &'a Device,
    sound_state: &'a sound::State,
    rename: Option<&(String, String)>,
) -> Element<'a, Message> {
    let mut col = column![text(format!("{} {} is connected", d.kind.icon(), d.name)).size(LABEL),]
        .spacing(10);
    if d.kind.is_audio() {
        col = col.push(
            toggler(p.use_sound)
                .label("Use for sound now")
                .text_size(NOTE)
                .on_toggle(Message::UseSound),
        );
        if let Some(n) = p.sound_note {
            col = col.push(warning(n.to_owned()));
        }
        if let Some(c) = card(&d.address, sound_state) {
            if has_microphone(d) {
                let current = Quality::ALL.into_iter().find(|q| q.matches(&c.active));
                col = col.push(
                    row![
                        text("Sound quality").size(NOTE).width(110),
                        pick_list(Quality::ALL, current, Message::Quality)
                            .text_size(NOTE)
                            .width(300),
                    ]
                    .align_y(Alignment::Center),
                );
            }
            let id = sound_id(&d.address);
            let codec = sound_state
                .outputs
                .iter()
                .find(|o| o.name.contains(&id))
                .map(|o| o.codec.to_uppercase())
                .filter(|c| !c.is_empty());
            if let Some(codec) = codec {
                col = col.push(
                    text(format!("Codec: {codec}"))
                        .size(NOTE)
                        .style(text::secondary),
                );
            }
        }
        let testing = sound_state.testing.as_ref();
        col = col.push(
            button(
                text(testing.map_or_else(|| "Test sound".to_owned(), |c| format!("Playing: {c}")))
                    .size(NOTE),
            )
            .style(button::secondary)
            .on_press_maybe(testing.is_none().then_some(Message::TestSound)),
        );
    }
    match d.kind {
        Kind::Keyboard => {
            col = col.push(
                text_input("Type here to try the keyboard", &p.key_test)
                    .on_input(Message::KeyTest)
                    .size(NOTE),
            );
        }
        Kind::Mouse | Kind::GameController | Kind::Input => {
            col = col.push(text("Move the device to try it.").size(NOTE));
        }
        Kind::Phone => {
            let offers = profiles(&d.uuids);
            if !offers.is_empty() {
                col = col.push(
                    text(format!("The phone offers: {}", offers.join(", ")))
                        .size(NOTE)
                        .style(text::secondary),
                );
            }
        }
        _ => {}
    }
    let name = match rename {
        Some((path, typed)) if *path == d.path => typed.clone(),
        _ => d.name.clone(),
    };
    let path = d.path.clone();
    col = col.push(
        row![
            text("Name").size(NOTE).width(110),
            text_input("name", &name)
                .on_input(move |s| Message::Rename(path.clone(), s))
                .on_submit(Message::RenameDone)
                .size(NOTE)
                .width(220),
        ]
        .align_y(Alignment::Center),
    );
    let path = d.path.clone();
    col = col.push(
        toggler(d.trusted)
            .label("Connect automatically")
            .text_size(NOTE)
            .on_toggle(move |on| Message::Trust(path.clone(), on)),
    );
    col.push(
        row![
            button(text("Done").size(NOTE)).on_press(Message::Done),
            button(text("Pair another").size(NOTE))
                .style(button::secondary)
                .on_press(Message::PairAnother),
        ]
        .spacing(8),
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ri3_services::bluetooth::Adapter;

    fn dev(path: &str, rssi: i16, paired: bool) -> Device {
        Device {
            path: path.into(),
            address: "00:11:22:33:44:55".into(),
            name: path.into(),
            named: true,
            kind: Kind::Headphones,
            paired,
            rssi: Some(rssi),
            ..Device::default()
        }
    }

    fn state(devices: Vec<Device>) -> State {
        State {
            service: true,
            adapters: vec![Adapter {
                path: "/hci0".into(),
                powered: false,
                ..Adapter::default()
            }],
            adapter: "/hci0".into(),
            devices,
            ..State::default()
        }
    }

    #[test]
    fn adding_turns_on_scans_and_found_devices_keep_their_place() {
        let s = state(vec![dev("a", -70, false)]);
        let snd = sound::State::default();
        let mut b = Bluetooth::default();
        let out = b.update(Message::AddDevice, &s, &snd);
        assert_eq!(
            out.bluetooth,
            vec![
                Request::Power(true),
                Request::Discoverable(true),
                Request::Scan(true)
            ]
        );
        b.changed(&s, &snd);
        // A stronger one goes above, a weaker one below; `a` stays.
        let s = state(vec![
            dev("a", -70, false),
            dev("b", -50, false),
            dev("c", -90, false),
        ]);
        b.changed(&s, &snd);
        assert_eq!(b.pairing.as_ref().unwrap().order, ["b", "a", "c"]);
        // Leaving the page stops it all.
        assert_eq!(
            b.left(),
            vec![Request::Discoverable(false), Request::Scan(false)]
        );
    }

    #[test]
    fn a_paired_headphone_becomes_the_default_output() {
        let mut s = state(vec![dev("a", -60, false)]);
        let mut snd = sound::State::default();
        let mut b = Bluetooth::default();
        b.update(Message::AddDevice, &s, &snd);
        let out = b.update(Message::Pair("a".into()), &s, &snd);
        assert_eq!(
            out.bluetooth,
            vec![Request::Scan(false), Request::Pair("a".into())]
        );
        s.devices[0].paired = true;
        s.devices[0].connected = true;
        assert!(b.changed(&s, &snd).is_empty(), "no sink yet");
        assert!(matches!(
            b.pairing.as_ref().map(|p| &p.stage),
            Some(Stage::SetUp(_))
        ));
        snd.outputs.push(sound::Device {
            name: "bluez_output.00_11_22_33_44_55.1".into(),
            ..sound::Device::default()
        });
        assert_eq!(
            b.follow_sound(&snd),
            vec![sound::Request::DefaultOutput(
                "bluez_output.00_11_22_33_44_55.1".into()
            )]
        );
        // Once only.
        assert!(b.follow_sound(&snd).is_empty());
    }

    #[test]
    fn visibility_is_renewed_and_ends_with_the_page() {
        let s = state(Vec::new());
        let snd = sound::State::default();
        let mut b = Bluetooth::default();
        assert_eq!(
            b.update(Message::Visible(true), &s, &snd).bluetooth,
            vec![Request::Discoverable(true)]
        );
        b.visible = Some(Instant::now() - RENEW_VISIBLE);
        assert_eq!(
            b.update(Message::Tick, &s, &snd).bluetooth,
            vec![Request::Discoverable(true)]
        );
        assert_eq!(b.left(), vec![Request::Discoverable(false)]);
        assert!(b.left().is_empty());
    }

    #[test]
    fn a_click_opens_the_row_and_the_button_connects() {
        let mut s = state(vec![dev("a", -60, true)]);
        let snd = sound::State::default();
        let mut b = Bluetooth::default();
        assert!(
            b.update(Message::Expand("a".into()), &s, &snd)
                .bluetooth
                .is_empty()
        );
        assert_eq!(b.expanded.as_deref(), Some("a"));
        assert_eq!(
            b.update(Message::Connection("a".into()), &s, &snd)
                .bluetooth,
            vec![Request::Connect("a".into())]
        );
        s.devices[0].connected = true;
        assert_eq!(
            b.update(Message::Connection("a".into()), &s, &snd)
                .bluetooth,
            vec![Request::Disconnect("a".into())]
        );
        // A second click closes it.
        b.update(Message::Expand("a".into()), &s, &snd);
        assert_eq!(b.expanded, None);
    }

    #[test]
    fn filters() {
        assert!(Filter::Audio.keeps(Kind::Headset));
        assert!(!Filter::Audio.keeps(Kind::Mouse));
        assert!(Filter::Input.keeps(Kind::GameController));
        assert!(Filter::Other.keeps(Kind::Computer));
        assert!(Quality::High.matches("a2dp-sink-aac"));
        assert!(Quality::Headset.matches("headset-head-unit-msbc"));
    }
}
