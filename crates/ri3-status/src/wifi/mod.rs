//! Wi-Fi: what the network block and the Wi-Fi panel show, and the
//! requests that change it. The NetworkManager backend runs on threads of
//! its own, in [`nm`]; this module has no I/O, so it is tested with plain
//! values. See `spec/wifi.md`.

mod nm;

use std::sync::mpsc::Sender;

use iced::futures::{SinkExt, Stream, StreamExt};

/// A network seen by the last scan: the strongest access point of a name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// 0 to 100.
    pub strength: u8,
    pub secured: bool,
    /// A saved connection has this name.
    pub saved: bool,
    /// MHz.
    pub frequency: u32,
}

/// The connection in use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Current {
    pub ssid: String,
    pub strength: u8,
    pub frequency: u32,
    /// The IPv4 address, once there is one.
    pub address: Option<String>,
}

/// What the Wi-Fi device does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

/// Why a connection failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    WrongPassword,
    NoReply,
    Other,
}

impl Failure {
    /// The failure for a NetworkManager device state reason.
    pub fn from_reason(reason: u32) -> Self {
        match reason {
            // NO_SECRETS, SUPPLICANT_DISCONNECT: the key did not work.
            7 | 8 => Self::WrongPassword,
            // IP_CONFIG_UNAVAILABLE, SUPPLICANT_TIMEOUT, DHCP_START_FAILED,
            // DHCP_ERROR, DHCP_FAILED, SSID_NOT_FOUND.
            5 | 11 | 15 | 16 | 17 | 53 => Self::NoReply,
            _ => Self::Other,
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::WrongPassword => "Wrong password",
            Self::NoReply => "No reply from the network",
            Self::Other => "Could not connect",
        }
    }
}

/// Everything the block and the panel show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// NetworkManager runs and there is a Wi-Fi adapter.
    pub available: bool,
    pub enabled: bool,
    pub link: Link,
    pub current: Option<Current>,
    /// NetworkManager sees full connectivity.
    pub internet: bool,
    /// All networks of the last scan, in no order.
    pub networks: Vec<Network>,
    /// The network a connection is being made to.
    pub connecting: Option<String>,
    /// The last failed connection: the network and why.
    pub failure: Option<(String, Failure)>,
}

/// A change for NetworkManager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Enable(bool),
    /// Connects to a network; `password` for a secured one not saved.
    Connect {
        ssid: String,
        password: Option<String>,
    },
    Disconnect,
    Scan,
}

/// How many networks the panel lists.
pub const MAX_ROWS: usize = 8;

/// Signal bars, 0 to 4, for a strength of 0 to 100.
pub fn bars(strength: u8) -> u8 {
    match strength {
        0 => 0,
        1..=24 => 1,
        25..=49 => 2,
        50..=74 => 3,
        _ => 4,
    }
}

/// Signal bars as text: `▂▄▆█`, with `_` for missing bars.
pub fn bars_text(strength: u8) -> String {
    let n = usize::from(bars(strength));
    ['▂', '▄', '▆', '█']
        .iter()
        .enumerate()
        .map(|(i, &c)| if i < n { c } else { '_' })
        .collect()
}

/// The band of a frequency in MHz, as shown: "2.4 GHz", "5 GHz", "6 GHz".
pub fn band(frequency: u32) -> Option<&'static str> {
    match frequency {
        2400..=2500 => Some("2.4 GHz"),
        4900..=5899 => Some("5 GHz"),
        5925..=7125 => Some("6 GHz"),
        _ => None,
    }
}

/// The networks the panel lists: strongest first, saved before unsaved
/// of the same strength (in signal bars), at most [`MAX_ROWS`]. The
/// current network is always among them.
pub fn rows(state: &State) -> Vec<&Network> {
    let mut list: Vec<&Network> = state
        .networks
        .iter()
        .filter(|n| !n.ssid.is_empty())
        .collect();
    list.sort_by(|a, b| {
        bars(b.strength)
            .cmp(&bars(a.strength))
            .then(b.saved.cmp(&a.saved))
            .then(b.strength.cmp(&a.strength))
            .then(a.ssid.cmp(&b.ssid))
    });
    let current = state.current.as_ref().map(|c| c.ssid.as_str());
    if let Some(pos) = list.iter().position(|n| Some(n.ssid.as_str()) == current)
        && pos >= MAX_ROWS
    {
        let n = list.remove(pos);
        list.insert(MAX_ROWS - 1, n);
    }
    list.truncate(MAX_ROWS);
    list
}

/// The state line under the current network's name.
pub fn link_text(state: &State) -> &'static str {
    match state.link {
        Link::Connected if !state.internet => "No internet",
        Link::Connected => "Connected",
        Link::Connecting => "Connecting…",
        Link::Disconnected => "Disconnected",
    }
}

/// Where requests go. Cloned into every message that needs it.
#[derive(Clone, Debug)]
pub struct Control(Sender<nm::Msg>);

impl Control {
    pub fn send(&self, request: Request) {
        let _ = self.0.send(nm::Msg::Request(request));
    }
}

/// What the backend sends to the program.
#[derive(Clone, Debug)]
pub enum Update {
    Ready(Control),
    State(State),
}

/// Starts the backend and delivers its updates, until the stream is
/// dropped.
pub fn stream() -> impl Stream<Item = Update> {
    iced::stream::channel(16, async |mut out| {
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        let (requests, inbox) = std::sync::mpsc::channel();
        let _ = out.send(Update::Ready(Control(requests.clone()))).await;
        std::thread::spawn(move || nm::run(&requests, &inbox, &tx));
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

    fn net(ssid: &str, strength: u8, saved: bool) -> Network {
        Network {
            ssid: ssid.into(),
            strength,
            secured: true,
            saved,
            frequency: 2412,
        }
    }

    #[test]
    fn bars_from_strength() {
        assert_eq!(bars_text(0), "____");
        assert_eq!(bars_text(10), "▂___");
        assert_eq!(bars_text(60), "▂▄▆_");
        assert_eq!(bars_text(100), "▂▄▆█");
    }

    #[test]
    fn rows_strongest_first_saved_first_at_most_eight() {
        let mut s = State {
            networks: vec![
                net("weak", 10, false),
                net("open", 80, false),
                net("home", 76, true),
                net("", 99, false),
            ],
            ..State::default()
        };
        let names: Vec<&str> = rows(&s).iter().map(|n| n.ssid.as_str()).collect();
        // Same bars: saved first. Hidden networks are not listed.
        assert_eq!(names, ["home", "open", "weak"]);

        s.networks = (0..12)
            .map(|i| net(&format!("n{i:02}"), 90, false))
            .collect();
        s.networks.push(net("mine", 5, true));
        s.current = Some(Current {
            ssid: "mine".into(),
            ..Current::default()
        });
        let list = rows(&s);
        assert_eq!(list.len(), MAX_ROWS);
        assert_eq!(list[MAX_ROWS - 1].ssid, "mine");
    }

    #[test]
    fn bands_and_reasons() {
        assert_eq!(band(2437), Some("2.4 GHz"));
        assert_eq!(band(5180), Some("5 GHz"));
        assert_eq!(band(5955), Some("6 GHz"));
        assert_eq!(band(0), None);
        assert_eq!(Failure::from_reason(7), Failure::WrongPassword);
        assert_eq!(Failure::from_reason(8), Failure::WrongPassword);
        assert_eq!(Failure::from_reason(11), Failure::NoReply);
        assert_eq!(Failure::from_reason(53), Failure::NoReply);
        assert_eq!(Failure::from_reason(1).message(), "Could not connect");
    }

    #[test]
    fn link_texts() {
        let mut s = State {
            link: Link::Connected,
            ..State::default()
        };
        assert_eq!(link_text(&s), "No internet");
        s.internet = true;
        assert_eq!(link_text(&s), "Connected");
        s.link = Link::Connecting;
        assert_eq!(link_text(&s), "Connecting…");
    }
}
