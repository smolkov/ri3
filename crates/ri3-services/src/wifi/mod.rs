//! Wi-Fi: what the network block, the Wi-Fi panel and the Wi-Fi page of
//! the settings window show, and the requests that change it. The NetworkManager backend runs on threads of
//! its own, in [`nm`]; this module has no I/O, so it is tested with plain
//! values. See `spec/wifi.md`.

mod nm;

use std::sync::mpsc::Sender;

use futures_channel::mpsc::{UnboundedReceiver, unbounded};

/// A network seen by the last scan: the strongest access point of a name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// 0 to 100.
    pub strength: u8,
    pub secured: bool,
    /// WPA/WPA2/WPA3 Enterprise (802.1X): asks for a user name.
    pub enterprise: bool,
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
    pub secured: bool,
    pub enterprise: bool,
    /// Link speed in kbit/s; 0 when unknown.
    pub bitrate: u32,
}

/// A Wi-Fi adapter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adapter {
    /// NetworkManager's object path, used in requests.
    pub path: String,
    /// The interface, such as `wlp2s0`.
    pub name: String,
}

/// Whether a connection counts its traffic: `connection.metered`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Metered {
    #[default]
    Automatic,
    Yes,
    No,
}

impl Metered {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Yes, Self::No];

    /// NetworkManager's value: -1 default, 1 yes, 0 no.
    pub const fn value(self) -> i32 {
        match self {
            Self::Automatic => -1,
            Self::Yes => 1,
            Self::No => 0,
        }
    }

    pub const fn from_value(v: i32) -> Self {
        match v {
            1 => Self::Yes,
            0 => Self::No,
            _ => Self::Automatic,
        }
    }
}

impl std::fmt::Display for Metered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Automatic => "Automatic",
            Self::Yes => "Yes",
            Self::No => "No",
        })
    }
}

/// A saved Wi-Fi connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// The settings object path, used in requests.
    pub path: String,
    /// The connection's name (`connection.id`).
    pub id: String,
    pub ssid: String,
    /// When it was last used, seconds since 1970; 0 never.
    pub timestamp: u64,
    pub autoconnect: bool,
    pub priority: i32,
    pub metered: Metered,
}

/// The EAP method of an enterprise network.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Eap {
    #[default]
    Peap,
    Ttls,
}

impl Eap {
    pub const ALL: [Self; 2] = [Self::Peap, Self::Ttls];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Peap => "peap",
            Self::Ttls => "ttls",
        }
    }
}

impl std::fmt::Display for Eap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Peap => "PEAP",
            Self::Ttls => "TTLS",
        })
    }
}

/// How a new network is secured.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Security {
    #[default]
    Open,
    /// WPA/WPA2/WPA3 Personal, with its password.
    Personal(String),
    Enterprise {
        method: Eap,
        identity: String,
        password: String,
        /// A CA certificate file.
        ca_cert: Option<String>,
    },
}

/// A network to join that is not saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Join {
    pub ssid: String,
    /// Does not announce its name; joined without a scan result.
    pub hidden: bool,
    pub security: Security,
}

/// One value of a NetworkManager connection setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Str(String),
    Bytes(Vec<u8>),
    Bool(bool),
    Strs(Vec<String>),
}

/// The settings `AddAndActivateConnection` gets for `join`: groups of
/// keys and values.
pub fn connection_settings(join: &Join) -> Vec<(&'static str, Vec<(&'static str, Setting)>)> {
    let mut wireless = vec![("ssid", Setting::Bytes(join.ssid.as_bytes().to_vec()))];
    if join.hidden {
        wireless.push(("hidden", Setting::Bool(true)));
    }
    let mut out = vec![("802-11-wireless", wireless)];
    match &join.security {
        Security::Open => {}
        Security::Personal(psk) => out.push((
            "802-11-wireless-security",
            vec![
                ("key-mgmt", Setting::Str("wpa-psk".into())),
                ("psk", Setting::Str(psk.clone())),
            ],
        )),
        Security::Enterprise {
            method,
            identity,
            password,
            ca_cert,
        } => {
            out.push((
                "802-11-wireless-security",
                vec![("key-mgmt", Setting::Str("wpa-eap".into()))],
            ));
            let mut eap = vec![
                ("eap", Setting::Strs(vec![method.name().into()])),
                ("phase2-auth", Setting::Str("mschapv2".into())),
                ("identity", Setting::Str(identity.clone())),
                ("password", Setting::Str(password.clone())),
            ];
            if let Some(path) = ca_cert.as_deref().filter(|p| !p.trim().is_empty()) {
                // A path is given as a `file://` URI ending in NUL.
                let mut uri = format!("file://{}", path.trim()).into_bytes();
                uri.push(0);
                eap.push(("ca-cert", Setting::Bytes(uri)));
            }
            out.push(("802-1x", eap));
        }
    }
    out
}

/// What a device does: the Wi-Fi device, or a wired port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

impl Link {
    /// The link for NetworkManager's device state (`NMDeviceState`):
    /// 100 connected, 40 to 90 connecting, else disconnected.
    pub const fn from_device_state(state: u32) -> Self {
        match state {
            100 => Self::Connected,
            40..=90 => Self::Connecting,
            _ => Self::Disconnected,
        }
    }
}

/// A wired (Ethernet) port with a cable in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wired {
    /// The interface, such as `enp0s31f6`.
    pub interface: String,
    /// The active connection's name, if any.
    pub name: Option<String>,
    pub link: Link,
    /// The first IPv4 address.
    pub address: Option<String>,
    /// Link speed in Mb/s; 0 when unknown.
    pub speed: u32,
}

impl Wired {
    /// What the panel names the port: the connection, else the interface.
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.interface)
    }
}

/// The link of a wired port in a NetworkManager device state, or `None`
/// for 20 and below (unknown, unmanaged, unavailable: no cable), which
/// are left out.
pub const fn wired_link(state: u32) -> Option<Link> {
    if state <= 20 {
        None
    } else {
        Some(Link::from_device_state(state))
    }
}

/// Wired ports as shown: connected first, then by interface name.
pub fn sort_wired(list: &mut [Wired]) {
    list.sort_by(|a, b| {
        (b.link == Link::Connected)
            .cmp(&(a.link == Link::Connected))
            .then_with(|| a.interface.cmp(&b.interface))
    });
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
    /// NetworkManager answers, with or without an adapter.
    pub service: bool,
    pub adapters: Vec<Adapter>,
    /// The path of the adapter shown.
    pub adapter: String,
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
    /// Saved Wi-Fi connections, last used first.
    pub saved: Vec<Saved>,
    /// The last request NetworkManager refused, such as "Not allowed".
    pub error: Option<String>,
    /// Wired ports with a cable in, as [`sort_wired`] orders them.
    pub wired: Vec<Wired>,
}

impl State {
    /// A wired port with this link, if any.
    pub fn wired_with(&self, link: Link) -> Option<&Wired> {
        self.wired.iter().find(|w| w.link == link)
    }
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
    /// Joins a network that is not saved: hidden or enterprise.
    Join(Join),
    /// Shows another adapter, by path.
    Adapter(String),
    /// Changes a saved connection, by path.
    Autoconnect(String, bool),
    Priority(String, i32),
    SetMetered(String, Metered),
    /// Deletes a saved connection.
    Forget(String),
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

/// Every named network: strongest first, saved before unsaved of the
/// same strength (in signal bars).
pub fn sorted(state: &State) -> Vec<&Network> {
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
    list
}

/// The networks the panel lists: as [`sorted`], at most [`MAX_ROWS`]. The
/// current network is always among them.
pub fn rows(state: &State) -> Vec<&Network> {
    let mut list = sorted(state);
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
    State(Box<State>),
}

/// Starts the backend. Its updates come on the receiver, `Ready` first;
/// the backend stops when the receiver is dropped.
pub fn stream() -> UnboundedReceiver<Update> {
    let (tx, rx) = unbounded();
    let (requests, inbox) = std::sync::mpsc::channel();
    let _ = tx.unbounded_send(Update::Ready(Control(requests.clone())));
    std::thread::spawn(move || nm::run(&requests, &inbox, &tx));
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ssid: &str, strength: u8, saved: bool) -> Network {
        Network {
            ssid: ssid.into(),
            strength,
            secured: true,
            enterprise: false,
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

    #[test]
    fn settings_for_new_networks() {
        let open = connection_settings(&Join {
            ssid: "cafe".into(),
            ..Join::default()
        });
        assert_eq!(
            open,
            vec![(
                "802-11-wireless",
                vec![("ssid", Setting::Bytes(b"cafe".to_vec()))]
            )]
        );
        let hidden = connection_settings(&Join {
            ssid: "home".into(),
            hidden: true,
            security: Security::Personal("secret".into()),
        });
        assert_eq!(hidden[0].1[1], ("hidden", Setting::Bool(true)));
        assert_eq!(
            hidden[1],
            (
                "802-11-wireless-security",
                vec![
                    ("key-mgmt", Setting::Str("wpa-psk".into())),
                    ("psk", Setting::Str("secret".into())),
                ]
            )
        );
        let work = connection_settings(&Join {
            ssid: "corp".into(),
            hidden: false,
            security: Security::Enterprise {
                method: Eap::Ttls,
                identity: "ann".into(),
                password: "pw".into(),
                ca_cert: Some("/etc/ca.pem".into()),
            },
        });
        assert_eq!(
            work[1].1,
            vec![("key-mgmt", Setting::Str("wpa-eap".into()))]
        );
        let eap = &work[2];
        assert_eq!(eap.0, "802-1x");
        assert!(eap.1.contains(&("eap", Setting::Strs(vec!["ttls".into()]))));
        assert!(
            eap.1
                .contains(&("phase2-auth", Setting::Str("mschapv2".into())))
        );
        assert!(
            eap.1
                .contains(&("ca-cert", Setting::Bytes(b"file:///etc/ca.pem\0".to_vec())))
        );
    }

    #[test]
    fn wired_states_and_order() {
        assert_eq!(wired_link(0), None);
        assert_eq!(wired_link(10), None);
        assert_eq!(wired_link(20), None);
        assert_eq!(wired_link(30), Some(Link::Disconnected));
        assert_eq!(wired_link(40), Some(Link::Connecting));
        assert_eq!(wired_link(90), Some(Link::Connecting));
        assert_eq!(wired_link(100), Some(Link::Connected));
        assert_eq!(wired_link(110), Some(Link::Disconnected));
        assert_eq!(wired_link(120), Some(Link::Disconnected));
        let port = |interface: &str, link| Wired {
            interface: interface.into(),
            link,
            ..Wired::default()
        };
        let mut list = vec![
            port("enp2", Link::Disconnected),
            port("enp3", Link::Connected),
            port("enp1", Link::Connecting),
        ];
        sort_wired(&mut list);
        let names: Vec<&str> = list.iter().map(|w| w.interface.as_str()).collect();
        assert_eq!(names, ["enp3", "enp1", "enp2"]);
        assert_eq!(list[0].label(), "enp3");
        list[0].name = Some("Wired connection 1".into());
        assert_eq!(list[0].label(), "Wired connection 1");
    }

    #[test]
    fn metered_values() {
        for m in Metered::ALL {
            assert_eq!(Metered::from_value(m.value()), m);
        }
        assert_eq!(Metered::from_value(-1), Metered::Automatic);
    }
}
