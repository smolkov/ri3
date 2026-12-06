//! Sound: what the volume block and the sound panel show, and the
//! requests that change it. The PulseAudio backend (which PipeWire
//! serves) runs on a thread of its own, in [`pulse`]; this module has no
//! I/O, so it is tested with plain values. See `spec/sound.md`.

mod pulse;

use std::sync::mpsc::Sender;

use iced::futures::{SinkExt, Stream, StreamExt};

/// An output or input device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// The server's name for it, used in requests.
    pub name: String,
    /// What people read, such as "Speakers (built-in)".
    pub description: String,
    /// Percent; may be over 100 when set elsewhere.
    pub volume: u32,
    pub muted: bool,
}

/// An app playing sound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    /// The server's index of its stream.
    pub index: u32,
    pub name: String,
    pub volume: u32,
    pub muted: bool,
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
            Request::Meter(_) => {}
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
    DefaultInput(String),
    /// Runs the input level meter, or stops it.
    Meter(bool),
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

/// Starts the backend and delivers its updates, until the stream is
/// dropped.
pub fn stream() -> impl Stream<Item = Update> {
    iced::stream::channel(64, async |mut out| {
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        let (requests, inbox) = std::sync::mpsc::channel();
        let _ = out.send(Update::Ready(Control(requests.clone()))).await;
        std::thread::spawn(move || pulse::run(&requests, &inbox, &tx));
        while let Some(update) = rx.next().await {
            if out.send(update).await.is_err() {
                break;
            }
        }
    })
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
            }],
            inputs: vec![Device {
                name: "mic".into(),
                description: "Mic".into(),
                volume: 45,
                muted: true,
            }],
            default_output: "speakers".into(),
            default_input: "mic".into(),
            apps: vec![App {
                index: 7,
                name: "Firefox".into(),
                volume: 100,
                muted: false,
            }],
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
}
