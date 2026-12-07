//! Sound: what the volume block, the sound panel and the Sound page of the
//! settings window show, and the requests that change it. The PulseAudio backend (which PipeWire
//! serves) runs on a thread of its own, in [`pulse`]; this module has no
//! I/O, so it is tested with plain values. See `spec/sound.md`.

mod pulse;

use std::sync::mpsc::Sender;

use futures_channel::mpsc::{UnboundedReceiver, unbounded};

/// A port of a device, such as *Speakers* or *Headphones*.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub description: String,
    /// Whether something is plugged in; `None` without jack detection.
    pub plugged: Option<bool>,
}

/// An output or input device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// The server's name for it, used in requests.
    pub name: String,
    /// The server's index, which apps name their device by.
    pub index: u32,
    /// What people read, such as "Speakers (built-in)".
    pub description: String,
    /// Percent; may be over 100 when set elsewhere.
    pub volume: u32,
    pub muted: bool,
    pub ports: Vec<Port>,
    pub active_port: String,
    /// Left -100 to right 100; 0 also when the channels have no sides.
    pub balance: i32,
    /// Has left and right channels.
    pub can_balance: bool,
    /// The card it belongs to.
    pub card: Option<u32>,
    pub bluetooth: bool,
    /// The Bluetooth codec in use, such as `sbc` or `aac`.
    pub codec: String,
}

/// An app playing or recording sound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    /// The server's index of its stream.
    pub index: u32,
    pub name: String,
    pub volume: u32,
    pub muted: bool,
    /// The index of the device it plays on or records from.
    pub device: u32,
    /// An icon name from the app, if it gives one.
    pub icon: String,
}

/// A profile of a sound card, such as *Analog stereo duplex* or *Off*.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub description: String,
    pub available: bool,
}

/// A sound card: what its devices are depends on its profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub profiles: Vec<Profile>,
    /// The name of the active profile.
    pub active: String,
    pub bluetooth: bool,
}

/// Everything the block and the panel show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// False while there is no sound server.
    pub connected: bool,
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub default_output: String,
    pub default_input: String,
    /// Apps playing now (not paused), in the server's order.
    pub apps: Vec<App>,
    /// Apps recording now.
    pub recordings: Vec<App>,
    pub cards: Vec<Card>,
    /// The channel the test sound plays on now, such as "Front Left".
    pub testing: Option<String>,
}

impl State {
    pub fn output(&self) -> Option<&Device> {
        self.outputs.iter().find(|d| d.name == self.default_output)
    }

    pub fn input(&self) -> Option<&Device> {
        self.inputs.iter().find(|d| d.name == self.default_input)
    }

    /// What is wrong when there is no sound to control: no server, or a
    /// server without an output device.
    pub fn problem(&self) -> Option<&'static str> {
        if !self.connected {
            Some("Sound service not running")
        } else if self.outputs.is_empty() {
            Some("No output device")
        } else {
            None
        }
    }

    /// Applies a request at once, so the panel follows a slider before the
    /// server answers.
    pub fn apply(&mut self, request: &Request) {
        fn device<'a>(list: &'a mut [Device], name: &str) -> Option<&'a mut Device> {
            list.iter_mut().find(|d| d.name == name)
        }
        match request {
            Request::OutputVolume(name, v) => {
                if let Some(d) = device(&mut self.outputs, name) {
                    d.volume = *v;
                }
            }
            Request::OutputMute(name, m) => {
                if let Some(d) = device(&mut self.outputs, name) {
                    d.muted = *m;
                }
            }
            Request::InputVolume(name, v) => {
                if let Some(d) = device(&mut self.inputs, name) {
                    d.volume = *v;
                }
            }
            Request::InputMute(name, m) => {
                if let Some(d) = device(&mut self.inputs, name) {
                    d.muted = *m;
                }
            }
            Request::AppVolume(i, v) => {
                if let Some(a) = self.apps.iter_mut().find(|a| a.index == *i) {
                    a.volume = *v;
                }
            }
            Request::AppMute(i, m) => {
                if let Some(a) = self.apps.iter_mut().find(|a| a.index == *i) {
                    a.muted = *m;
                }
            }
            Request::DefaultOutput(name) => self.default_output.clone_from(name),
            Request::DefaultInput(name) => self.default_input.clone_from(name),
            Request::Balance(name, b) => {
                if let Some(d) = device(&mut self.outputs, name) {
                    d.balance = *b;
                }
            }
            Request::OutputPort(name, port) => {
                if let Some(d) = device(&mut self.outputs, name) {
                    d.active_port.clone_from(port);
                }
            }
            Request::InputPort(name, port) => {
                if let Some(d) = device(&mut self.inputs, name) {
                    d.active_port.clone_from(port);
                }
            }
            Request::Profile(card, profile) => {
                if let Some(c) = self.cards.iter_mut().find(|c| c.index == *card) {
                    c.active.clone_from(profile);
                }
            }
            Request::MoveApp(i, name) => {
                let to = self
                    .outputs
                    .iter()
                    .find(|d| d.name == *name)
                    .map(|d| d.index);
                if let (Some(a), Some(to)) = (self.apps.iter_mut().find(|a| a.index == *i), to) {
                    a.device = to;
                }
            }
            Request::MoveRecording(i, name) => {
                let to = self
                    .inputs
                    .iter()
                    .find(|d| d.name == *name)
                    .map(|d| d.index);
                if let (Some(a), Some(to)) =
                    (self.recordings.iter_mut().find(|a| a.index == *i), to)
                {
                    a.device = to;
                }
            }
            Request::Meter(_) | Request::TestSound(_) => {}
        }
    }

    /// The request for a sound command, if there is something to change.
    pub fn command(&self, action: Command, step: u8) -> Option<Request> {
        match action {
            Command::Up | Command::Down => {
                let out = self.output()?;
                let up = action == Command::Up;
                let volume = step_volume(out.volume, step, up);
                (volume != out.volume).then(|| Request::OutputVolume(out.name.clone(), volume))
            }
            Command::MuteToggle => {
                let out = self.output()?;
                Some(Request::OutputMute(out.name.clone(), !out.muted))
            }
            Command::MicMuteToggle => {
                let input = self.input()?;
                Some(Request::InputMute(input.name.clone(), !input.muted))
            }
        }
    }
}

/// A sound command from a key binding, the bar or the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Up,
    Down,
    MuteToggle,
    MicMuteToggle,
}

/// A change for the sound server. Volumes are percent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    OutputVolume(String, u32),
    OutputMute(String, bool),
    InputVolume(String, u32),
    InputMute(String, bool),
    AppVolume(u32, u32),
    AppMute(u32, bool),
    /// Makes it the default output and moves the playing apps to it.
    DefaultOutput(String),
    /// Makes it the default input and moves the recording apps to it.
    DefaultInput(String),
    /// Runs the input level meter, or stops it.
    Meter(bool),
    /// An output's balance, left -100 to right 100; the volume stays.
    Balance(String, i32),
    OutputPort(String, String),
    InputPort(String, String),
    /// A card's profile, by card index and profile name.
    Profile(u32, String),
    /// Moves a playing app to an output, by stream index.
    MoveApp(u32, String),
    /// Moves a recording app to an input.
    MoveRecording(u32, String),
    /// Plays a short tone on each channel of an output in turn.
    TestSound(String),
}

/// The test tone: `seconds` of 440 Hz at `rate`, 16-bit mono, faded in
/// and out so it does not click.
pub fn tone(rate: u32, seconds: f32) -> Vec<u8> {
    let n = (rate as f32 * seconds) as usize;
    let fade = (rate as usize / 50).max(1);
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let edge = i.min(n - 1 - i);
        let gain = if edge < fade {
            edge as f32 / fade as f32
        } else {
            1.0
        };
        let v = (t * 440.0 * std::f32::consts::TAU).sin() * 0.3 * gain;
        out.extend_from_slice(&((v * f32::from(i16::MAX)) as i16).to_ne_bytes());
    }
    out
}

/// The command that restarts the sound services, for the panel's
/// *Restart sound*: what fixes a sound card PipeWire could not open.
pub const RESTART: &[&str] = &[
    "systemctl",
    "--user",
    "restart",
    "wireplumber",
    "pipewire",
    "pipewire-pulse",
];

/// Runs [`RESTART`] and waits for it. Blocks: call it off the UI loop.
pub fn restart() -> Result<(), String> {
    let out = std::process::Command::new(RESTART[0])
        .args(&RESTART[1..])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{}: {e}", RESTART[0]))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    // systemctl says "Failed to restart x.service: why"; the why is enough.
    Err(err
        .lines()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.rsplit_once(": ").map_or(l, |(_, why)| why).trim())
        .map_or_else(|| out.status.to_string(), str::to_owned))
}

/// The highest volume the controls set.
pub const MAX_VOLUME: u32 = 100;

/// The volume one step up or down from `volume`, within 0–100 %. A volume
/// between steps moves to the next one, so steps stay on the grid.
pub fn step_volume(volume: u32, step: u8, up: bool) -> u32 {
    let step = u32::from(step.max(1));
    let volume = volume.min(MAX_VOLUME);
    if up {
        ((volume / step + 1) * step).min(MAX_VOLUME)
    } else if volume % step == 0 {
        volume.saturating_sub(step)
    } else {
        volume / step * step
    }
}

/// Where requests go. Cloned into every message that needs it.
#[derive(Clone, Debug)]
pub struct Control(Sender<pulse::Msg>);

impl Control {
    pub fn send(&self, request: Request) {
        let _ = self.0.send(pulse::Msg::Request(request));
    }
}

/// What the backend sends to the program.
#[derive(Clone, Debug)]
pub enum Update {
    /// The backend runs; requests go here.
    Ready(Control),
    State(State),
    /// The input level, 0 to 1, while the meter runs.
    Level(f32),
}

/// Starts the backend. Its updates come on the receiver, `Ready` first;
/// the backend stops when the receiver is dropped.
pub fn stream() -> UnboundedReceiver<Update> {
    let (tx, rx) = unbounded();
    let (requests, inbox) = std::sync::mpsc::channel();
    let _ = tx.unbounded_send(Update::Ready(Control(requests.clone())));
    std::thread::spawn(move || pulse::run(&requests, &inbox, &tx));
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            connected: true,
            outputs: vec![Device {
                name: "speakers".into(),
                description: "Speakers".into(),
                volume: 62,
                muted: false,
                ..Device::default()
            }],
            inputs: vec![Device {
                name: "mic".into(),
                description: "Mic".into(),
                volume: 45,
                muted: true,
                ..Device::default()
            }],
            default_output: "speakers".into(),
            default_input: "mic".into(),
            apps: vec![App {
                index: 7,
                name: "Firefox".into(),
                volume: 100,
                muted: false,
                ..App::default()
            }],
            ..State::default()
        }
    }

    #[test]
    fn volume_steps_stay_on_the_grid_and_in_range() {
        assert_eq!(step_volume(60, 5, true), 65);
        assert_eq!(step_volume(62, 5, true), 65);
        assert_eq!(step_volume(62, 5, false), 60);
        assert_eq!(step_volume(60, 5, false), 55);
        assert_eq!(step_volume(98, 5, true), 100);
        assert_eq!(step_volume(100, 5, true), 100);
        assert_eq!(step_volume(3, 5, false), 0);
        assert_eq!(step_volume(0, 5, false), 0);
        // Over 100 % (set elsewhere) comes back to 100 %.
        assert_eq!(step_volume(150, 10, true), 100);
        assert_eq!(step_volume(150, 10, false), 90);
    }

    #[test]
    fn commands_become_requests() {
        let s = state();
        assert_eq!(
            s.command(Command::Up, 5),
            Some(Request::OutputVolume("speakers".into(), 65))
        );
        assert_eq!(
            s.command(Command::MuteToggle, 5),
            Some(Request::OutputMute("speakers".into(), true))
        );
        assert_eq!(
            s.command(Command::MicMuteToggle, 5),
            Some(Request::InputMute("mic".into(), false))
        );
        let mut full = s.clone();
        full.outputs[0].volume = 100;
        assert_eq!(full.command(Command::Up, 5), None);
        assert_eq!(State::default().command(Command::Up, 5), None);
    }

    #[test]
    fn requests_apply_at_once() {
        let mut s = state();
        s.apply(&Request::OutputVolume("speakers".into(), 30));
        s.apply(&Request::AppMute(7, true));
        s.apply(&Request::DefaultInput("other".into()));
        assert_eq!(s.output().unwrap().volume, 30);
        assert!(s.apps[0].muted);
        assert_eq!(s.input(), None);
    }

    #[test]
    fn problems() {
        assert_eq!(
            State::default().problem(),
            Some("Sound service not running")
        );
        let mut s = state();
        assert_eq!(s.problem(), None);
        s.outputs.clear();
        assert_eq!(s.problem(), Some("No output device"));
    }

    #[test]
    fn the_test_tone() {
        let t = tone(44_100, 0.5);
        assert_eq!(t.len(), 44_100);
        // Faded in: it starts silent.
        assert_eq!(&t[..2], &0i16.to_ne_bytes());
    }

    #[test]
    fn moves_and_profiles_apply_at_once() {
        let mut s = state();
        s.outputs.push(Device {
            name: "hdmi".into(),
            index: 4,
            ..Device::default()
        });
        s.cards.push(Card {
            index: 1,
            active: "off".into(),
            ..Card::default()
        });
        s.apply(&Request::MoveApp(7, "hdmi".into()));
        s.apply(&Request::Profile(1, "output:hdmi-stereo".into()));
        s.apply(&Request::Balance("speakers".into(), -40));
        assert_eq!(s.apps[0].device, 4);
        assert_eq!(s.cards[0].active, "output:hdmi-stereo");
        assert_eq!(s.outputs[0].balance, -40);
    }
}
