//! The Sound page (`spec/settings.md`, RFC 0009): default output and
//! input, volume, balance, ports, the test sound, the level meter, card
//! profiles and codecs, the apps that play and record, and the volume
//! step. PipeWire keeps all of it but `[sound] step`.

use std::time::{Duration, Instant};

use iced::widget::{
    Column, button, column, container, mouse_area, pick_list, progress_bar, radio, row, slider,
    text,
};
use iced::{Alignment, Element, Length};
use ri3_core::config::{Config, SOUND_STEP_RANGE};
use ri3_services::sound::{App, Card, Device, Port, Request, State};

use super::{Change, LABEL, NOTE, heading, setting, warning};
use crate::config_file::Edit;

/// How long an app that stopped stays in the list.
pub const LINGER: Duration = Duration::from_secs(5);

/// Output or input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Output,
    Input,
}

#[derive(Clone, Debug)]
pub enum Message {
    Default(Side, String),
    Volume(Side, u32),
    Mute(Side),
    Balance(i32),
    Port(Side, PortChoice),
    Test,
    Profile(u32, ProfileChoice),
    AppVolume(u32, u32),
    AppMute(u32, bool),
    MoveApp(u32, DeviceChoice),
    MoveRecording(u32, DeviceChoice),
    Step(u8),
    StepDone,
    Restart,
    /// The restart finished: the error, if any.
    Restarted(Result<(), String>),
    Tick,
}

/// What the window does after a message.
#[derive(Debug, Default)]
pub struct Out {
    pub requests: Vec<Request>,
    pub change: Change,
    /// Restart the sound services.
    pub restart: bool,
}

impl Out {
    fn request(r: Request) -> Self {
        Self {
            requests: vec![r],
            ..Self::default()
        }
    }
}

/// A port in a drop-down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortChoice(Port);

impl std::fmt::Display for PortChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.description)?;
        if self.0.plugged == Some(false) {
            f.write_str(" (unplugged)")?;
        }
        Ok(())
    }
}

/// A card profile in a drop-down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileChoice {
    name: String,
    description: String,
    available: bool,
}

impl std::fmt::Display for ProfileChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.description)?;
        if !self.available {
            f.write_str(" (unavailable)")?;
        }
        Ok(())
    }
}

/// A device in an app's drop-down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceChoice {
    name: String,
    description: String,
}

impl std::fmt::Display for DeviceChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.description)
    }
}

/// Where *Restart sound* is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Fix {
    #[default]
    Idle,
    Running,
    Failed(String),
}

#[derive(Debug, Default)]
pub struct Sound {
    /// Apps that stopped playing, kept a moment so the list does not jump.
    gone: Vec<(App, Instant)>,
    /// The volume step while its slider moves.
    step: Option<u8>,
    /// The input level, 0 to 1.
    pub level: f32,
    /// The card *Sound settings* on the Bluetooth page asked for.
    pub focus_card: Option<u32>,
    fix: Fix,
}

impl Sound {
    /// The sound state changed: apps that stopped linger.
    pub fn changed(&mut self, old: &State, new: &State) {
        let now = Instant::now();
        for a in &old.apps {
            if !new.apps.iter().any(|n| n.index == a.index)
                && !self.gone.iter().any(|(g, _)| g.index == a.index)
            {
                self.gone.push((a.clone(), now));
            }
        }
        self.gone
            .retain(|(g, _)| !new.apps.iter().any(|n| n.index == g.index));
        if new.problem().is_none() {
            self.fix = Fix::Idle;
        }
    }

    pub fn update(&mut self, message: Message, state: &State, config: &Config) -> Out {
        match message {
            Message::Default(Side::Output, name) => Out::request(Request::DefaultOutput(name)),
            Message::Default(Side::Input, name) => Out::request(Request::DefaultInput(name)),
            Message::Volume(side, v) => match device(state, side) {
                Some(d) => Out::request(match side {
                    Side::Output => Request::OutputVolume(d.name.clone(), v),
                    Side::Input => Request::InputVolume(d.name.clone(), v),
                }),
                None => Out::default(),
            },
            Message::Mute(side) => match device(state, side) {
                Some(d) => Out::request(match side {
                    Side::Output => Request::OutputMute(d.name.clone(), !d.muted),
                    Side::Input => Request::InputMute(d.name.clone(), !d.muted),
                }),
                None => Out::default(),
            },
            Message::Balance(b) => match state.output() {
                Some(d) => Out::request(Request::Balance(d.name.clone(), b)),
                None => Out::default(),
            },
            Message::Port(side, PortChoice(p)) => match device(state, side) {
                Some(d) => Out::request(match side {
                    Side::Output => Request::OutputPort(d.name.clone(), p.name),
                    Side::Input => Request::InputPort(d.name.clone(), p.name),
                }),
                None => Out::default(),
            },
            Message::Test => match state.output() {
                Some(d) => Out::request(Request::TestSound(d.name.clone())),
                None => Out::default(),
            },
            Message::Profile(card, p) => Out::request(Request::Profile(card, p.name)),
            Message::AppVolume(i, v) => Out::request(Request::AppVolume(i, v)),
            Message::AppMute(i, m) => Out::request(Request::AppMute(i, m)),
            Message::MoveApp(i, d) => Out::request(Request::MoveApp(i, d.name)),
            Message::MoveRecording(i, d) => Out::request(Request::MoveRecording(i, d.name)),
            Message::Step(s) => {
                self.step = Some(s);
                Out::default()
            }
            Message::StepDone => match self.step.take() {
                Some(s) if s != config.sound.step => Out {
                    change: Change::Edits(vec![Edit::set_or_default(
                        &["sound", "step"],
                        i64::from(s),
                        5,
                    )]),
                    ..Out::default()
                },
                _ => Out::default(),
            },
            Message::Restart => {
                if self.fix == Fix::Running {
                    return Out::default();
                }
                self.fix = Fix::Running;
                Out {
                    restart: true,
                    ..Out::default()
                }
            }
            Message::Restarted(r) => {
                self.fix = match r {
                    Ok(()) => Fix::Idle,
                    Err(e) => Fix::Failed(e),
                };
                Out::default()
            }
            Message::Tick => {
                self.gone.retain(|(_, t)| t.elapsed() < LINGER);
                Out::default()
            }
        }
    }

    pub fn view<'a>(&'a self, state: &'a State, config: &Config) -> Element<'a, Message> {
        let mut col = column![heading("Sound")].spacing(14);
        if let Some(problem) = state.problem() {
            col = col.push(text(problem).size(LABEL));
            col = col.push(
                text("Restarting the sound services often brings back a sound card PipeWire could not open.")
                    .size(NOTE)
                    .style(text::secondary),
            );
            let label = match &self.fix {
                Fix::Running => "Restarting…",
                _ => "Restart sound",
            };
            col = col.push(
                button(text(label).size(NOTE))
                    .on_press_maybe((self.fix != Fix::Running).then_some(Message::Restart)),
            );
            if let Fix::Failed(e) = &self.fix {
                col = col.push(warning(format!("Restart failed: {e}")));
            }
            if !state.connected {
                return col.into();
            }
        }
        col = col
            .push(section("Output"))
            .push(self.side_view(state, Side::Output))
            .push(section("Input"))
            .push(self.side_view(state, Side::Input))
            .push(section("Devices"))
            .push(self.cards_view(state))
            .push(section("Apps"))
            .push(self.apps_view(state));
        let step = self.step.unwrap_or(config.sound.step);
        col.push(section("Behaviour"))
            .push(setting(
                "Volume step",
                Some(format!(
                    "{step} % per `volume up`, `volume down` and scroll step"
                )),
                slider(
                    *SOUND_STEP_RANGE.start()..=*SOUND_STEP_RANGE.end(),
                    step,
                    Message::Step,
                )
                .on_release(Message::StepDone)
                .width(200),
            ))
            .into()
    }

    fn side_view<'a>(&'a self, state: &'a State, side: Side) -> Element<'a, Message> {
        let (list, default) = match side {
            Side::Output => (&state.outputs, &state.default_output),
            Side::Input => (&state.inputs, &state.default_input),
        };
        let mut col = Column::new().spacing(8);
        if list.is_empty() {
            return col
                .push(
                    text(match side {
                        Side::Output => "No output device",
                        Side::Input => "No input device",
                    })
                    .size(NOTE)
                    .style(text::secondary),
                )
                .into();
        }
        // Radio buttons choose by index; the default is the one shown.
        let picked = list.iter().position(|d| d.name == *default);
        for (i, d) in list.iter().enumerate() {
            let label = if d.bluetooth {
                format!("{} (Bluetooth)", d.description)
            } else {
                d.description.clone()
            };
            let name = d.name.clone();
            col = col.push(
                radio(label, i, picked, move |_| {
                    Message::Default(side, name.clone())
                })
                .text_size(LABEL)
                .size(16),
            );
        }
        let Some(d) = device(state, side) else {
            return col.into();
        };
        let volume = d.volume.min(100);
        col = col.push(
            row![
                text("Volume").size(LABEL).width(80),
                slider(0..=100, volume, move |v| Message::Volume(side, v)).width(Length::Fill),
                text(format!("{} %", d.volume)).size(NOTE).width(50),
                button(text(if d.muted { "Unmute" } else { "Mute" }).size(NOTE))
                    .style(if d.muted {
                        button::primary
                    } else {
                        button::secondary
                    })
                    .on_press(Message::Mute(side)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        if side == Side::Output && d.can_balance {
            col = col.push(
                row![
                    text("Balance").size(LABEL).width(80),
                    text("L").size(NOTE),
                    mouse_area(slider(-100..=100, d.balance, Message::Balance).width(Length::Fill))
                        .on_double_click(Message::Balance(0)),
                    text("R").size(NOTE),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        if d.ports.len() > 1 {
            let choices: Vec<PortChoice> = d.ports.iter().cloned().map(PortChoice).collect();
            let current = choices.iter().find(|p| p.0.name == d.active_port).cloned();
            col = col.push(
                row![
                    text("Port").size(LABEL).width(80),
                    pick_list(choices, current, move |p| Message::Port(side, p))
                        .text_size(NOTE)
                        .width(280),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        if d.bluetooth && !d.codec.is_empty() {
            col = col.push(
                text(format!("Codec: {}", d.codec.to_uppercase()))
                    .size(NOTE)
                    .style(text::secondary),
            );
        }
        match side {
            Side::Output => {
                let label = state
                    .testing
                    .as_ref()
                    .map_or_else(|| "Test sound".to_owned(), |c| format!("Playing: {c}"));
                col = col.push(
                    button(text(label).size(NOTE))
                        .style(button::secondary)
                        .on_press_maybe(state.testing.is_none().then_some(Message::Test)),
                );
            }
            Side::Input => {
                col = col.push(
                    row![
                        text("Level").size(LABEL).width(80),
                        // The square root, as the quick panel shows it; never empty, which
                        // tiny-skia cannot draw.
                        progress_bar(0.0..=1.0, self.level.clamp(0.0, 1.0).sqrt().max(0.01))
                            .girth(8),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            }
        }
        col.into()
    }

    fn cards_view<'a>(&'a self, state: &'a State) -> Element<'a, Message> {
        let mut col = Column::new().spacing(8);
        if state.cards.is_empty() {
            return col
                .push(text("No sound cards").size(NOTE).style(text::secondary))
                .into();
        }
        for c in &state.cards {
            col = col.push(card_row(c, state, self.focus_card == Some(c.index)));
        }
        col.into()
    }

    fn apps_view<'a>(&'a self, state: &'a State) -> Element<'a, Message> {
        let mut col = Column::new().spacing(6);
        let outputs: Vec<DeviceChoice> = state.outputs.iter().map(choice).collect();
        let inputs: Vec<DeviceChoice> = state.inputs.iter().map(choice).collect();
        let mut playing: Vec<(&App, bool)> = state.apps.iter().map(|a| (a, false)).collect();
        playing.extend(self.gone.iter().map(|(a, _)| (a, true)));
        if playing.is_empty() && state.recordings.is_empty() {
            return col
                .push(
                    text("No app is playing sound")
                        .size(NOTE)
                        .style(text::secondary),
                )
                .into();
        }
        if !playing.is_empty() {
            col = col.push(text("Playing").size(NOTE).style(text::secondary));
        }
        for (a, gone) in playing {
            let current = state
                .outputs
                .iter()
                .find(|d| d.index == a.device)
                .map(choice);
            let index = a.index;
            let muted = a.muted;
            let name = text(a.name.clone()).size(LABEL).width(160);
            let name = if gone {
                name.style(text::secondary)
            } else {
                name
            };
            let mut r = row![name].spacing(10).align_y(Alignment::Center);
            if gone {
                r = r.push(text("stopped").size(NOTE).style(text::secondary));
            } else {
                r = r
                    .push(
                        slider(0..=100, a.volume.min(100), move |v| {
                            Message::AppVolume(index, v)
                        })
                        .width(Length::Fill),
                    )
                    .push(text(format!("{} %", a.volume)).size(NOTE).width(50))
                    .push(
                        button(text(if muted { "Unmute" } else { "Mute" }).size(NOTE))
                            .style(button::secondary)
                            .on_press(Message::AppMute(index, !muted)),
                    )
                    .push(
                        pick_list(outputs.clone(), current, move |d| {
                            Message::MoveApp(index, d)
                        })
                        .text_size(NOTE)
                        .width(200),
                    );
            }
            col = col.push(r);
        }
        if !state.recordings.is_empty() {
            col = col.push(text("Recording").size(NOTE).style(text::secondary));
        }
        for a in &state.recordings {
            let current = state
                .inputs
                .iter()
                .find(|d| d.index == a.device)
                .map(choice);
            let index = a.index;
            col = col.push(
                row![
                    text(format!("🎤 {}", a.name))
                        .size(LABEL)
                        .width(Length::Fill),
                    pick_list(inputs.clone(), current, move |d| Message::MoveRecording(
                        index, d
                    ))
                    .text_size(NOTE)
                    .width(200),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }
}

fn section(title: &str) -> Element<'_, Message> {
    text(title).size(LABEL).style(text::secondary).into()
}

/// The default device of a side.
fn device(state: &State, side: Side) -> Option<&Device> {
    match side {
        Side::Output => state.output(),
        Side::Input => state.input(),
    }
}

fn choice(d: &Device) -> DeviceChoice {
    DeviceChoice {
        name: d.name.clone(),
        description: d.description.clone(),
    }
}

fn card_row<'a>(c: &'a Card, state: &'a State, focused: bool) -> Element<'a, Message> {
    let choices: Vec<ProfileChoice> = c
        .profiles
        .iter()
        .map(|p| ProfileChoice {
            name: p.name.clone(),
            description: p.description.clone(),
            available: p.available,
        })
        .collect();
    let current = choices.iter().find(|p| p.name == c.active).cloned();
    let index = c.index;
    let mut left = column![text(c.description.clone()).size(LABEL)].spacing(2);
    if c.bluetooth {
        let codec = state
            .outputs
            .iter()
            .chain(&state.inputs)
            .find(|d| d.card == Some(c.index) && !d.codec.is_empty())
            .map(|d| d.codec.to_uppercase());
        left = left.push(
            text(match codec {
                Some(codec) => format!("Bluetooth · codec {codec}"),
                None => "Bluetooth".to_owned(),
            })
            .size(NOTE)
            .style(text::secondary),
        );
    }
    let body = row![
        left.width(Length::Fill),
        pick_list(choices, current, move |p| Message::Profile(index, p))
            .text_size(NOTE)
            .width(300),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if focused {
        container(body)
            .padding(6)
            .style(container::rounded_box)
            .into()
    } else {
        body.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            connected: true,
            outputs: vec![Device {
                name: "speakers".into(),
                index: 1,
                description: "Speakers".into(),
                volume: 60,
                can_balance: true,
                ..Device::default()
            }],
            inputs: vec![Device {
                name: "mic".into(),
                index: 2,
                ..Device::default()
            }],
            default_output: "speakers".into(),
            default_input: "mic".into(),
            apps: vec![App {
                index: 9,
                name: "Firefox".into(),
                device: 1,
                ..App::default()
            }],
            ..State::default()
        }
    }

    #[test]
    fn controls_become_requests() {
        let s = state();
        let c = Config::default();
        let mut p = Sound::default();
        let r = |p: &mut Sound, m| p.update(m, &s, &c).requests;
        assert_eq!(
            r(&mut p, Message::Volume(Side::Output, 40)),
            vec![Request::OutputVolume("speakers".into(), 40)]
        );
        assert_eq!(
            r(&mut p, Message::Mute(Side::Input)),
            vec![Request::InputMute("mic".into(), true)]
        );
        assert_eq!(
            r(&mut p, Message::Balance(0)),
            vec![Request::Balance("speakers".into(), 0)]
        );
        assert_eq!(
            r(&mut p, Message::Test),
            vec![Request::TestSound("speakers".into())]
        );
        assert_eq!(
            r(&mut p, Message::Default(Side::Input, "usb".into())),
            vec![Request::DefaultInput("usb".into())]
        );
    }

    #[test]
    fn the_step_is_written_on_release() {
        let s = state();
        let c = Config::default();
        let mut p = Sound::default();
        p.update(Message::Step(10), &s, &c);
        let out = p.update(Message::StepDone, &s, &c);
        assert!(
            matches!(&out.change, Change::Edits(e) if e == &vec![Edit::set(&["sound", "step"], 10i64)])
        );
        // The same value as now writes nothing.
        p.update(Message::Step(5), &s, &c);
        assert!(matches!(
            p.update(Message::StepDone, &s, &c).change,
            Change::None
        ));
    }

    #[test]
    fn stopped_apps_linger() {
        let old = state();
        let mut new = state();
        new.apps.clear();
        let mut p = Sound::default();
        p.changed(&old, &new);
        assert_eq!(p.gone.len(), 1);
        // It plays again: no longer gone.
        p.changed(&new, &old);
        assert!(p.gone.is_empty());
    }

    #[test]
    fn restart_runs_once() {
        let mut s = state();
        s.connected = false;
        let c = Config::default();
        let mut p = Sound::default();
        assert!(p.update(Message::Restart, &s, &c).restart);
        assert!(!p.update(Message::Restart, &s, &c).restart);
        p.update(Message::Restarted(Err("no systemd".into())), &s, &c);
        assert_eq!(p.fix, Fix::Failed("no systemd".into()));
    }
}
