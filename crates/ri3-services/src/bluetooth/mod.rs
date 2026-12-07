//! Bluetooth: what the Bluetooth page of the settings window shows, and
//! the requests that change it. The BlueZ client runs on threads of its
//! own, in [`bluez`]; this module has no I/O, so it is tested with plain
//! values. See `spec/bluetooth.md` and RFC 0009.

mod bluez;

use std::sync::mpsc::Sender;

use futures_channel::mpsc::{UnboundedReceiver, unbounded};

/// What a device is, from its class, icon and services.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    Headphones,
    Speaker,
    Headset,
    Keyboard,
    Mouse,
    GameController,
    /// Some other input device, known only by its HID service.
    Input,
    Phone,
    Computer,
    #[default]
    Other,
}

impl Kind {
    /// Plays sound: headphones, speakers and headsets.
    pub const fn is_audio(self) -> bool {
        matches!(self, Self::Headphones | Self::Speaker | Self::Headset)
    }

    pub const fn is_input(self) -> bool {
        matches!(
            self,
            Self::Keyboard | Self::Mouse | Self::GameController | Self::Input
        )
    }

    /// A small picture for the device lists.
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Headphones | Self::Headset => "🎧",
            Self::Speaker => "🔊",
            Self::Keyboard => "⌨",
            Self::Mouse => "🖱",
            Self::GameController => "🎮",
            Self::Input => "🕹",
            Self::Phone => "📱",
            Self::Computer => "💻",
            Self::Other => "ᛒ",
        }
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Headphones => "Headphones",
            Self::Speaker => "Speaker",
            Self::Headset => "Headset",
            Self::Keyboard => "Keyboard",
            Self::Mouse => "Mouse",
            Self::GameController => "Game controller",
            Self::Input => "Input device",
            Self::Phone => "Phone",
            Self::Computer => "Computer",
            Self::Other => "Other",
        })
    }
}

/// Service UUIDs (their 16-bit part) the page names.
mod uuid {
    pub const HEADSET: u16 = 0x1108;
    pub const AUDIO_SOURCE: u16 = 0x110a;
    pub const AUDIO_SINK: u16 = 0x110b;
    pub const HANDSFREE: u16 = 0x111e;
    pub const HID: u16 = 0x1124;
    pub const HOGP: u16 = 0x1812;
    pub const OBEX_PUSH: u16 = 0x1105;
    pub const OBEX_FTP: u16 = 0x1106;
    pub const PANU: u16 = 0x1115;
    pub const NAP: u16 = 0x1116;
    pub const HANDSFREE_GATEWAY: u16 = 0x111f;
}

/// The 16-bit part of a Bluetooth base UUID, such as `0000110b-0000-…`.
fn short_uuid(uuid: &str) -> Option<u16> {
    let u = uuid.to_ascii_lowercase();
    if !u.ends_with("-0000-1000-8000-00805f9b34fb") {
        return None;
    }
    u.get(..8)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .and_then(|v| u16::try_from(v).ok())
}

fn has(uuids: &[String], id: u16) -> bool {
    uuids.iter().any(|u| short_uuid(u) == Some(id))
}

/// What a device is: from its class of device, else its icon name, else
/// the services it offers.
pub fn kind(class: Option<u32>, icon: &str, uuids: &[String]) -> Kind {
    if let Some(class) = class {
        let major = (class >> 8) & 0x1f;
        let minor = (class >> 2) & 0x3f;
        let k = match major {
            1 => Some(Kind::Computer),
            2 => Some(Kind::Phone),
            4 => Some(match minor {
                1 | 2 => Kind::Headset,
                6 => Kind::Headphones,
                _ => Kind::Speaker,
            }),
            5 => Some(match ((minor >> 4) & 3, minor & 0xf) {
                (1 | 3, _) => Kind::Keyboard,
                (2, _) => Kind::Mouse,
                (_, 1 | 2) => Kind::GameController,
                _ => Kind::Input,
            }),
            _ => None,
        };
        if let Some(k) = k {
            return k;
        }
    }
    let by_icon = match icon {
        "audio-headset" => Some(Kind::Headset),
        "audio-headphones" => Some(Kind::Headphones),
        "audio-card" | "audio-speakers" => Some(Kind::Speaker),
        "input-keyboard" => Some(Kind::Keyboard),
        "input-mouse" | "input-tablet" => Some(Kind::Mouse),
        "input-gaming" => Some(Kind::GameController),
        "phone" => Some(Kind::Phone),
        "computer" => Some(Kind::Computer),
        _ => None,
    };
    if let Some(k) = by_icon {
        return k;
    }
    if has(uuids, uuid::HANDSFREE) || has(uuids, uuid::HEADSET) {
        Kind::Headset
    } else if has(uuids, uuid::AUDIO_SINK) {
        Kind::Speaker
    } else if has(uuids, uuid::HID) || has(uuids, uuid::HOGP) {
        Kind::Input
    } else {
        Kind::Other
    }
}

/// The profiles a device offers, in words: *Audio*, *Microphone*,
/// *Input*, *File transfer*, *Network*, *Audio from the phone*.
pub fn profiles(uuids: &[String]) -> Vec<&'static str> {
    let mut out = Vec::new();
    if has(uuids, uuid::AUDIO_SINK) {
        out.push("Audio");
    }
    if has(uuids, uuid::HANDSFREE) || has(uuids, uuid::HEADSET) {
        out.push("Microphone");
    }
    if has(uuids, uuid::AUDIO_SOURCE) || has(uuids, uuid::HANDSFREE_GATEWAY) {
        out.push("Audio from the device");
    }
    if has(uuids, uuid::HID) || has(uuids, uuid::HOGP) {
        out.push("Input");
    }
    if has(uuids, uuid::OBEX_PUSH) || has(uuids, uuid::OBEX_FTP) {
        out.push("File transfer");
    }
    if has(uuids, uuid::NAP) || has(uuids, uuid::PANU) {
        out.push("Network");
    }
    out
}

/// Has a microphone: a headset, or anything with the hands-free service.
pub fn has_microphone(device: &Device) -> bool {
    device.kind == Kind::Headset
        || has(&device.uuids, uuid::HANDSFREE)
        || has(&device.uuids, uuid::HEADSET)
}

/// A Bluetooth adapter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adapter {
    pub path: String,
    pub address: String,
    /// The name other devices see.
    pub name: String,
    pub powered: bool,
    pub discoverable: bool,
    pub discovering: bool,
}

/// A device BlueZ knows: paired, or seen by a scan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub path: String,
    /// The adapter's path.
    pub adapter: String,
    pub address: String,
    /// Its alias: a name of the user's own, else the device's name.
    pub name: String,
    /// The device gave a name; unnamed ones show their address.
    pub named: bool,
    pub kind: Kind,
    pub paired: bool,
    pub connected: bool,
    pub trusted: bool,
    pub blocked: bool,
    /// Signal strength in dBm, while a scan sees it.
    pub rssi: Option<i16>,
    /// Battery percent, where the device reports it.
    pub battery: Option<u8>,
    pub uuids: Vec<String>,
}

/// Signal bars, 0 to 4, from dBm.
pub fn bars(rssi: Option<i16>) -> u8 {
    match rssi {
        None => 0,
        Some(r) if r >= -55 => 4,
        Some(r) if r >= -67 => 3,
        Some(r) if r >= -80 => 2,
        Some(_) => 1,
    }
}

/// What a device is busy with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    Pairing,
    Connecting,
    Disconnecting,
}

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Pairing => "Pairing…",
            Self::Connecting => "Connecting…",
            Self::Disconnecting => "Disconnecting…",
        })
    }
}

/// Why pairing or connecting failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    WrongPin,
    NoAnswer,
    Refused,
    AlreadyPaired,
    Canceled,
    Other(String),
}

impl Failure {
    /// The failure for a BlueZ error name and message.
    pub fn from_error(name: &str, message: &str) -> Self {
        let name = name.rsplit('.').next().unwrap_or(name);
        match name {
            "AuthenticationFailed" => Self::WrongPin,
            "AuthenticationTimeout" | "ConnectionAttemptFailed" => Self::NoAnswer,
            "AuthenticationRejected" => Self::Refused,
            "AuthenticationCanceled" => Self::Canceled,
            "AlreadyExists" => Self::AlreadyPaired,
            _ if message.contains("Page Timeout") || message.contains("Host is down") => {
                Self::NoAnswer
            }
            _ => Self::Other(if message.is_empty() {
                name.to_owned()
            } else {
                message.to_owned()
            }),
        }
    }

    /// The reason and what to try, as the page shows it.
    pub fn message(&self) -> String {
        match self {
            Self::WrongPin => "Wrong PIN".to_owned(),
            Self::NoAnswer => {
                "The device did not answer — check that it is in pairing mode and close by"
                    .to_owned()
            }
            Self::Refused => {
                "The device refused — it may be paired with another computer; reset it or remove it there"
                    .to_owned()
            }
            Self::AlreadyPaired => "Already paired".to_owned(),
            Self::Canceled => "Canceled".to_owned(),
            Self::Other(m) => format!("Failed: {m}"),
        }
    }
}

/// A question from the pairing agent: a device that pairs, or connects
/// without being trusted, asks the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// "Does the device show 123456?"
    Confirm {
        id: u32,
        device: String,
        passkey: u32,
    },
    /// Type this on the device; `entered` digits are typed so far.
    TypePasskey {
        device: String,
        passkey: u32,
        entered: u16,
    },
    /// Type this PIN on the device.
    TypePin { device: String, pin: String },
    /// Enter the device's PIN here.
    EnterPin { id: u32, device: String },
    /// Enter the device's passkey here.
    EnterPasskey { id: u32, device: String },
    /// May the device connect (to this service)?
    Authorize {
        id: u32,
        device: String,
        service: Option<String>,
    },
}

impl Prompt {
    /// The device path it is about.
    pub fn device(&self) -> &str {
        match self {
            Self::Confirm { device, .. }
            | Self::TypePasskey { device, .. }
            | Self::TypePin { device, .. }
            | Self::EnterPin { device, .. }
            | Self::EnterPasskey { device, .. }
            | Self::Authorize { device, .. } => device,
        }
    }
}

/// The user's answer to a prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    Pin(String),
    Passkey(u32),
}

/// Everything the page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// BlueZ answers on the system bus.
    pub service: bool,
    pub adapters: Vec<Adapter>,
    /// The path of the adapter shown.
    pub adapter: String,
    /// The devices of the adapter shown.
    pub devices: Vec<Device>,
    pub busy: Vec<(String, Busy)>,
    /// The last failure per device path.
    pub failures: Vec<(String, Failure)>,
    pub prompt: Option<Prompt>,
    /// The last request BlueZ refused otherwise.
    pub error: Option<String>,
}

impl State {
    pub fn adapter(&self) -> Option<&Adapter> {
        self.adapters.iter().find(|a| a.path == self.adapter)
    }

    pub fn device(&self, path: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.path == path)
    }

    pub fn busy(&self, path: &str) -> Option<Busy> {
        self.busy.iter().find(|(p, _)| p == path).map(|(_, b)| *b)
    }

    pub fn failure(&self, path: &str) -> Option<&Failure> {
        self.failures
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, f)| f)
    }

    /// Paired devices: connected first, then by name.
    pub fn paired(&self) -> Vec<&Device> {
        let mut list: Vec<&Device> = self.devices.iter().filter(|d| d.paired).collect();
        list.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        list
    }
}

/// A change for BlueZ. Devices and adapters are named by path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Power(bool),
    /// Shows another adapter.
    Adapter(String),
    /// The name other devices see.
    Alias(String),
    /// Visible to other devices for 3 minutes; sent again to keep it.
    Discoverable(bool),
    Scan(bool),
    /// Pairs, trusts and connects.
    Pair(String),
    Cancel(String),
    Connect(String),
    Disconnect(String),
    Trust(String, bool),
    Block(String, bool),
    Rename(String, String),
    Remove(String),
    /// Answers the agent's prompt `id`.
    Answer(u32, Answer),
}

/// How long the adapter stays visible after `Discoverable(true)`.
pub const DISCOVERABLE_SECONDS: u32 = 180;

/// Where requests go. Cloned into every message that needs it.
#[derive(Clone, Debug)]
pub struct Control(Sender<bluez::Msg>);

impl Control {
    pub fn send(&self, request: Request) {
        let _ = self.0.send(bluez::Msg::Request(request));
    }
}

/// What the backend sends to the program.
#[derive(Clone, Debug)]
pub enum Update {
    Ready(Control),
    State(Box<State>),
}

/// Starts the backend, with the pairing agent. Its updates come on the
/// receiver, `Ready` first; the backend stops when the receiver is
/// dropped, and BlueZ forgets the agent when the program exits.
pub fn stream() -> UnboundedReceiver<Update> {
    let (tx, rx) = unbounded();
    let (requests, inbox) = std::sync::mpsc::channel();
    let _ = tx.unbounded_send(Update::Ready(Control(requests.clone())));
    std::thread::spawn(move || bluez::run(&requests, &inbox, &tx));
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uuids(ids: &[u16]) -> Vec<String> {
        ids.iter()
            .map(|i| format!("0000{i:04x}-0000-1000-8000-00805f9b34fb"))
            .collect()
    }

    #[test]
    fn kinds_from_class_icon_and_services() {
        // Audio/video, headphones; wearable headset; loudspeaker.
        assert_eq!(kind(Some(0x24_0418), "", &[]), Kind::Headphones);
        assert_eq!(kind(Some(0x20_0404), "", &[]), Kind::Headset);
        assert_eq!(kind(Some(0x24_0414), "", &[]), Kind::Speaker);
        // Peripheral: keyboard, mouse, gamepad.
        assert_eq!(kind(Some(0x00_0540), "", &[]), Kind::Keyboard);
        assert_eq!(kind(Some(0x00_0580), "", &[]), Kind::Mouse);
        assert_eq!(kind(Some(0x00_0508), "", &[]), Kind::GameController);
        assert_eq!(kind(Some(0x5a_020c), "", &[]), Kind::Phone);
        assert_eq!(kind(Some(0x10_010c), "", &[]), Kind::Computer);
        // No class: the icon, then the services.
        assert_eq!(kind(None, "input-mouse", &[]), Kind::Mouse);
        assert_eq!(kind(None, "", &uuids(&[0x110b])), Kind::Speaker);
        assert_eq!(kind(None, "", &uuids(&[0x110b, 0x111e])), Kind::Headset);
        assert_eq!(kind(None, "", &uuids(&[0x1812])), Kind::Input);
        assert_eq!(kind(None, "", &[]), Kind::Other);
        assert!(Kind::Headset.is_audio() && Kind::Mouse.is_input());
    }

    #[test]
    fn profiles_in_words() {
        assert_eq!(
            profiles(&uuids(&[0x110b, 0x111e, 0x1105])),
            vec!["Audio", "Microphone", "File transfer"]
        );
        assert!(profiles(&["not-a-uuid".to_owned()]).is_empty());
    }

    #[test]
    fn failures_from_bluez_errors() {
        assert_eq!(
            Failure::from_error("org.bluez.Error.AuthenticationFailed", ""),
            Failure::WrongPin
        );
        assert_eq!(
            Failure::from_error("org.bluez.Error.ConnectionAttemptFailed", "Page Timeout"),
            Failure::NoAnswer
        );
        assert_eq!(
            Failure::from_error("org.bluez.Error.AuthenticationRejected", ""),
            Failure::Refused
        );
        assert_eq!(
            Failure::from_error("org.bluez.Error.AlreadyExists", "Already Exists"),
            Failure::AlreadyPaired
        );
        assert_eq!(
            Failure::from_error(
                "org.bluez.Error.Failed",
                "br-connection-profile-unavailable"
            ),
            Failure::Other("br-connection-profile-unavailable".into())
        );
        assert!(Failure::NoAnswer.message().contains("pairing mode"));
    }

    #[test]
    fn paired_devices_connected_first() {
        let d = |name: &str, connected, paired| Device {
            path: name.into(),
            name: name.into(),
            connected,
            paired,
            ..Device::default()
        };
        let s = State {
            devices: vec![
                d("Zebra", false, true),
                d("mouse", true, true),
                d("Alpha", false, true),
                d("near", false, false),
            ],
            ..State::default()
        };
        let names: Vec<&str> = s.paired().iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["mouse", "Alpha", "Zebra"]);
        assert_eq!(bars(Some(-50)), 4);
        assert_eq!(bars(Some(-90)), 1);
        assert_eq!(bars(None), 0);
    }
}
