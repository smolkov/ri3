//! The NetworkManager client, over the system D-Bus. A worker thread
//! reads the state and carries out requests; a second thread listens to
//! NetworkManager's signals and tells the worker to read again.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use iced::futures::channel::mpsc::UnboundedSender;
use tracing::{debug, info, warn};
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{Current, Failure, Link, Network, Request, State, Update};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const DEVICE_TYPE_WIFI: u32 = 2;
/// NetworkManager's `Connectivity` when the internet is reachable.
const CONNECTIVITY_FULL: u32 = 4;
/// Signals come in bursts; the state is read again once they calm down.
const SETTLE: Duration = Duration::from_millis(150);
/// Without NetworkManager, look again this often.
const RETRY: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Msg {
    Request(Request),
    /// Something changed; `settings` if the saved connections did.
    Changed {
        settings: bool,
    },
    /// The Wi-Fi device's state changed: new state and reason.
    DeviceState(u32, u32),
}

/// Device states (`NMDeviceState`).
mod device_state {
    pub const DISCONNECTED: u32 = 30;
    pub const PREPARE: u32 = 40;
    pub const SECONDARIES: u32 = 90;
    pub const ACTIVATED: u32 = 100;
    pub const FAILED: u32 = 120;
}

pub fn run(me: &Sender<Msg>, inbox: &Receiver<Msg>, out: &UnboundedSender<Update>) {
    let conn = match Connection::system() {
        Ok(c) => c,
        Err(e) => {
            info!("wifi: no system bus: {e}");
            let _ = out.unbounded_send(Update::State(State::default()));
            return;
        }
    };
    let signals = conn.clone();
    let tx = me.clone();
    std::thread::spawn(move || listen(&signals, &tx));
    let mut worker = Worker {
        conn,
        out: out.clone(),
        state: State::default(),
        saved: None,
        added: None,
        progress: false,
    };
    worker.refresh();
    loop {
        let wait = if worker.state.available {
            Duration::MAX
        } else {
            RETRY
        };
        let first = match inbox.recv_timeout(wait) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut changed = first.is_none();
        let mut next = first;
        while let Some(msg) = next {
            match msg {
                Msg::Request(r) => worker.request(r),
                Msg::Changed { settings } => {
                    if settings {
                        worker.saved = None;
                    }
                }
                Msg::DeviceState(state, reason) => worker.device_state(state, reason),
            }
            changed = true;
            next = inbox.recv_timeout(SETTLE).ok();
        }
        if changed {
            worker.refresh();
        }
        if out.is_closed() {
            return;
        }
    }
}

/// Forwards NetworkManager's signals to the worker.
fn listen(conn: &Connection, tx: &Sender<Msg>) {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(NM)
        .map(zbus::match_rule::Builder::build);
    let iter = match rule.and_then(|r| MessageIterator::for_match_rule(r, conn, Some(256))) {
        Ok(i) => i,
        Err(e) => {
            warn!("wifi: cannot follow NetworkManager: {e}");
            return;
        }
    };
    for msg in iter.flatten() {
        let header = msg.header();
        let path = header
            .path()
            .map(|p| p.as_str().to_owned())
            .unwrap_or_default();
        let device_state = header.interface().is_some_and(|i| i.as_str() == DEVICE)
            && header
                .member()
                .is_some_and(|m| m.as_str() == "StateChanged");
        let sent = if device_state {
            match msg.body().deserialize::<(u32, u32, u32)>() {
                Ok((new, _old, reason)) => tx.send(Msg::DeviceState(new, reason)),
                Err(_) => Ok(()),
            }
        } else {
            tx.send(Msg::Changed {
                settings: path.starts_with(SETTINGS_PATH),
            })
        };
        if sent.is_err() {
            return;
        }
    }
}

struct Worker {
    conn: Connection,
    out: UnboundedSender<Update>,
    state: State,
    /// Saved Wi-Fi connections: name to settings path. Read again when
    /// the settings change.
    saved: Option<HashMap<String, OwnedObjectPath>>,
    /// A connection this program added for a new network; it is removed
    /// again if connecting fails, so a wrong password is not kept.
    added: Option<OwnedObjectPath>,
    /// The device has started on the connection being made, so a
    /// disconnect now is its end and not the old connection going away.
    progress: bool,
}

/// What `refresh` reads.
struct Device {
    path: OwnedObjectPath,
    state: u32,
}

impl Worker {
    fn proxy<'a>(
        &self,
        path: impl Into<ObjectPath<'a>>,
        iface: &'a str,
    ) -> zbus::Result<Proxy<'a>> {
        zbus::blocking::proxy::Builder::new(&self.conn)
            .destination(NM)?
            .path(path.into())?
            .interface(iface)?
            .cache_properties(CacheProperties::No)
            .build()
    }

    fn nm(&self) -> zbus::Result<Proxy<'static>> {
        self.proxy(ObjectPath::from_static_str_unchecked(NM_PATH), NM)
    }

    /// The first Wi-Fi device.
    fn device(&self) -> zbus::Result<Option<Device>> {
        let devices: Vec<OwnedObjectPath> = self.nm()?.call("GetDevices", &())?;
        for path in devices {
            let d = self.proxy(&*path, DEVICE)?;
            if d.get_property::<u32>("DeviceType")? == DEVICE_TYPE_WIFI {
                let state = d.get_property::<u32>("State")?;
                return Ok(Some(Device { path, state }));
            }
        }
        Ok(None)
    }

    fn refresh(&mut self) {
        let state = match self.read() {
            Ok(s) => s,
            Err(e) => {
                debug!("wifi: {e}");
                State::default()
            }
        };
        let state = State {
            connecting: self.state.connecting.clone(),
            failure: self.state.failure.clone(),
            ..state
        };
        if state != self.state {
            self.state = state;
            let _ = self.out.unbounded_send(Update::State(self.state.clone()));
        }
    }

    fn read(&mut self) -> zbus::Result<State> {
        let nm = self.nm()?;
        let Some(device) = self.device()? else {
            return Ok(State::default());
        };
        let enabled = nm.get_property::<bool>("WirelessEnabled")?;
        let internet = nm.get_property::<u32>("Connectivity")? == CONNECTIVITY_FULL;
        if self.saved.is_none() {
            self.saved = Some(self.read_saved()?);
        }
        let saved = self
            .saved
            .as_ref()
            .map(|s| s.keys().cloned().collect::<Vec<_>>());
        let saved = saved.unwrap_or_default();
        let wireless = self.proxy(&*device.path, WIRELESS)?;
        let active: OwnedObjectPath = wireless.get_property("ActiveAccessPoint")?;
        let points: Vec<OwnedObjectPath> = wireless.call("GetAllAccessPoints", &())?;
        let mut networks: Vec<Network> = Vec::new();
        let mut current = None;
        for path in points {
            let Ok(ap) = self.access_point(&path) else {
                continue;
            };
            if path == active {
                current = Some(Current {
                    ssid: ap.ssid.clone(),
                    strength: ap.strength,
                    frequency: ap.frequency,
                    address: None,
                });
            }
            match networks.iter_mut().find(|n| n.ssid == ap.ssid) {
                Some(n) if n.strength >= ap.strength => {}
                Some(n) => *n = ap,
                None => networks.push(ap),
            }
        }
        for n in &mut networks {
            n.saved = saved.contains(&n.ssid);
        }
        let link = match device.state {
            device_state::ACTIVATED => Link::Connected,
            device_state::PREPARE..=device_state::SECONDARIES => Link::Connecting,
            _ => Link::Disconnected,
        };
        if let Some(c) = &mut current
            && link == Link::Connected
        {
            c.address = self.address(&device.path).ok().flatten();
        }
        Ok(State {
            available: true,
            enabled,
            link,
            current: current.filter(|_| link != Link::Disconnected),
            internet,
            networks,
            connecting: None,
            failure: None,
        })
    }

    fn access_point(&self, path: &OwnedObjectPath) -> zbus::Result<Network> {
        let ap = self.proxy(&**path, "org.freedesktop.NetworkManager.AccessPoint")?;
        let ssid: Vec<u8> = ap.get_property("Ssid")?;
        let flags: u32 = ap.get_property("Flags")?;
        let wpa: u32 = ap.get_property("WpaFlags")?;
        let rsn: u32 = ap.get_property("RsnFlags")?;
        Ok(Network {
            ssid: String::from_utf8_lossy(&ssid).into_owned(),
            strength: ap.get_property("Strength")?,
            // PRIVACY, or any WPA or RSN flag.
            secured: flags & 1 != 0 || wpa != 0 || rsn != 0,
            saved: false,
            frequency: ap.get_property("Frequency")?,
        })
    }

    /// The device's first IPv4 address.
    fn address(&self, device: &OwnedObjectPath) -> zbus::Result<Option<String>> {
        let path: OwnedObjectPath = self.proxy(&**device, DEVICE)?.get_property("Ip4Config")?;
        if path.as_str() == "/" {
            return Ok(None);
        }
        let config = self.proxy(&*path, "org.freedesktop.NetworkManager.IP4Config")?;
        let data: Vec<HashMap<String, OwnedValue>> = config.get_property("AddressData")?;
        Ok(data
            .iter()
            .find_map(|a| a.get("address"))
            .and_then(|v| String::try_from(v.clone()).ok()))
    }

    /// Saved Wi-Fi connections by network name.
    fn read_saved(&self) -> zbus::Result<HashMap<String, OwnedObjectPath>> {
        let settings = self.proxy(
            ObjectPath::from_static_str_unchecked(SETTINGS_PATH),
            "org.freedesktop.NetworkManager.Settings",
        )?;
        let list: Vec<OwnedObjectPath> = settings.call("ListConnections", &())?;
        let mut out = HashMap::new();
        for path in list {
            let conn = self.proxy(&*path, "org.freedesktop.NetworkManager.Settings.Connection")?;
            let Ok(s) =
                conn.call::<_, _, HashMap<String, HashMap<String, OwnedValue>>>("GetSettings", &())
            else {
                continue;
            };
            let ssid = s
                .get("802-11-wireless")
                .and_then(|w| w.get("ssid"))
                .and_then(|v| Vec::<u8>::try_from(v.clone()).ok());
            if let Some(ssid) = ssid {
                out.insert(String::from_utf8_lossy(&ssid).into_owned(), path);
            }
        }
        Ok(out)
    }

    fn request(&mut self, r: Request) {
        let result = match r {
            Request::Enable(on) => self
                .nm()
                .and_then(|nm| Ok(nm.set_property("WirelessEnabled", on)?)),
            Request::Scan => self.scan(),
            Request::Disconnect => self.disconnect(),
            Request::Connect { ssid, password } => {
                self.state.failure = None;
                self.state.connecting = Some(ssid.clone());
                self.progress = false;
                let r = self.connect(&ssid, password.as_deref());
                if r.is_err() {
                    self.state.connecting = None;
                    self.state.failure = Some((ssid, Failure::Other));
                }
                r
            }
        };
        if let Err(e) = result {
            warn!("wifi: {e}");
        }
    }

    fn scan(&self) -> zbus::Result<()> {
        let Some(device) = self.device()? else {
            return Ok(());
        };
        let options: HashMap<&str, Value<'_>> = HashMap::new();
        self.proxy(&*device.path, WIRELESS)?
            .call::<_, _, ()>("RequestScan", &(options,))
    }

    fn disconnect(&self) -> zbus::Result<()> {
        let Some(device) = self.device()? else {
            return Ok(());
        };
        let active: OwnedObjectPath = self
            .proxy(&*device.path, DEVICE)?
            .get_property("ActiveConnection")?;
        if active.as_str() == "/" {
            return Ok(());
        }
        self.nm()?
            .call::<_, _, ()>("DeactivateConnection", &(active,))
    }

    fn connect(&mut self, ssid: &str, password: Option<&str>) -> zbus::Result<()> {
        let Some(device) = self.device()? else {
            return Ok(());
        };
        let point = self.access_point_path(&device.path, ssid)?;
        let point = point
            .unwrap_or_else(|| OwnedObjectPath::from(ObjectPath::from_static_str_unchecked("/")));
        let nm = self.nm()?;
        let saved = self.saved.as_ref().and_then(|s| s.get(ssid)).cloned();
        if let (Some(conn), None) = (saved, password) {
            info!("wifi: connecting to {ssid}");
            let _: OwnedObjectPath =
                nm.call("ActivateConnection", &(conn, &device.path, &point))?;
            return Ok(());
        }
        info!("wifi: connecting to new network {ssid}");
        let mut settings: HashMap<&str, HashMap<&str, Value<'_>>> = HashMap::new();
        settings.insert(
            "802-11-wireless",
            HashMap::from([("ssid", Value::from(ssid.as_bytes().to_vec()))]),
        );
        if let Some(psk) = password {
            settings.insert(
                "802-11-wireless-security",
                HashMap::from([
                    ("key-mgmt", Value::from("wpa-psk")),
                    ("psk", Value::from(psk)),
                ]),
            );
        }
        let (conn, _active): (OwnedObjectPath, OwnedObjectPath) = nm.call(
            "AddAndActivateConnection",
            &(settings, &device.path, &point),
        )?;
        self.added = Some(conn);
        Ok(())
    }

    /// The strongest access point named `ssid`.
    fn access_point_path(
        &self,
        device: &OwnedObjectPath,
        ssid: &str,
    ) -> zbus::Result<Option<OwnedObjectPath>> {
        let points: Vec<OwnedObjectPath> = self
            .proxy(&**device, WIRELESS)?
            .call("GetAllAccessPoints", &())?;
        let mut best: Option<(u8, OwnedObjectPath)> = None;
        for path in points {
            if let Ok(ap) = self.access_point(&path)
                && ap.ssid == ssid
                && best.as_ref().is_none_or(|(s, _)| ap.strength > *s)
            {
                best = Some((ap.strength, path));
            }
        }
        Ok(best.map(|(_, p)| p))
    }

    /// Follows a connection being made: success clears it, failure keeps
    /// the reason and removes a connection added for it.
    fn device_state(&mut self, state: u32, reason: u32) {
        let Some(ssid) = self.state.connecting.clone() else {
            return;
        };
        match state {
            device_state::PREPARE..=device_state::SECONDARIES => self.progress = true,
            device_state::ACTIVATED => {
                self.state.connecting = None;
                self.added = None;
            }
            device_state::DISCONNECTED if !self.progress => {}
            device_state::FAILED | device_state::DISCONNECTED => {
                let failure = Failure::from_reason(reason);
                info!("wifi: connecting to {ssid} failed: {}", failure.message());
                self.state.connecting = None;
                self.state.failure = Some((ssid, failure));
                if let Some(conn) = self.added.take() {
                    let deleted = self
                        .proxy(&*conn, "org.freedesktop.NetworkManager.Settings.Connection")
                        .and_then(|c| c.call::<_, _, ()>("Delete", &()));
                    if let Err(e) = deleted {
                        debug!("wifi: removing the failed connection: {e}");
                    }
                    self.saved = None;
                }
            }
            _ => {}
        }
    }
}
