//! The NetworkManager client, over the system D-Bus. A worker thread
//! reads the state and carries out requests; a second thread listens to
//! NetworkManager's signals and tells the worker to read again.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_channel::mpsc::UnboundedSender;
use tracing::{debug, info, warn};
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{
    Adapter, Current, Failure, Join, Link, Metered, Network, Request, Saved, Security, Setting,
    State, Update, Wired, connection_settings, sort_wired, wired_link,
};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
/// `NM_802_11_AP_SEC_KEY_MGMT_802_1X` in the WPA and RSN flags.
const KEY_MGMT_802_1X: u32 = 0x200;
const DEVICE_TYPE_ETHERNET: u32 = 1;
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
    /// The shown Wi-Fi device's state changed: new state and reason.
    DeviceState(u32, u32),
}

/// The message for a signal from `path`. `state` is the new state and
/// reason when the signal is a device's `StateChanged`. Only the shown
/// Wi-Fi device, `wifi`, drives the progress of a Wi-Fi connection;
/// other devices, such as a cable, only make the state be read again.
fn signal_msg(path: &str, state: Option<(u32, u32)>, wifi: &str) -> Msg {
    match state {
        Some((new, reason)) if path == wifi => Msg::DeviceState(new, reason),
        _ => Msg::Changed {
            settings: path.starts_with(SETTINGS_PATH),
        },
    }
}

/// The path of the Wi-Fi device shown, shared by the worker with the
/// listener; empty without one.
type Shown = Arc<Mutex<String>>;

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
            let _ = out.unbounded_send(Update::State(Box::default()));
            return;
        }
    };
    let signals = conn.clone();
    let tx = me.clone();
    let shown = Shown::default();
    let wifi = shown.clone();
    std::thread::spawn(move || listen(&signals, &tx, &wifi));
    let mut worker = Worker {
        conn,
        shown,
        out: out.clone(),
        state: State::default(),
        saved: None,
        saved_list: Vec::new(),
        chosen: None,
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
fn listen(conn: &Connection, tx: &Sender<Msg>, wifi: &Shown) {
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
        let state = if device_state {
            match msg.body().deserialize::<(u32, u32, u32)>() {
                Ok((new, _old, reason)) => Some((new, reason)),
                Err(_) => continue,
            }
        } else {
            None
        };
        // A poisoned lock still holds a path; it is only ever replaced.
        let shown = match wifi.lock() {
            Ok(p) => p.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        if tx.send(signal_msg(&path, state, &shown)).is_err() {
            return;
        }
    }
}

struct Worker {
    conn: Connection,
    /// The shown Wi-Fi device's path, for the listener.
    shown: Shown,
    out: UnboundedSender<Update>,
    state: State,
    /// Saved Wi-Fi connections: name to settings path. Read again when
    /// the settings change.
    saved: Option<HashMap<String, OwnedObjectPath>>,
    saved_list: Vec<Saved>,
    /// The adapter picked on the page, by path; the first one if unset.
    chosen: Option<String>,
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

    /// Every Wi-Fi device, with its interface name.
    fn devices(&self) -> zbus::Result<Vec<(Device, String)>> {
        let devices: Vec<OwnedObjectPath> = self.nm()?.call("GetDevices", &())?;
        let mut out = Vec::new();
        for path in devices {
            let d = self.proxy(&*path, DEVICE)?;
            if d.get_property::<u32>("DeviceType")? == DEVICE_TYPE_WIFI {
                let state = d.get_property::<u32>("State")?;
                let name = d.get_property::<String>("Interface").unwrap_or_default();
                out.push((Device { path, state }, name));
            }
        }
        Ok(out)
    }

    /// The Wi-Fi device shown: the chosen one, else the first.
    fn device(&self) -> zbus::Result<Option<Device>> {
        let mut all = self.devices()?;
        let pick = self
            .chosen
            .as_ref()
            .and_then(|c| all.iter().position(|(d, _)| d.path.as_str() == c))
            .unwrap_or(0);
        Ok((pick < all.len()).then(|| all.swap_remove(pick).0))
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
            error: self.state.error.clone(),
            ..state
        };
        if state.adapter != self.state.adapter {
            match self.shown.lock() {
                Ok(mut p) => p.clone_from(&state.adapter),
                Err(poisoned) => poisoned.into_inner().clone_from(&state.adapter),
            }
        }
        if state != self.state {
            self.state = state;
            let _ = self
                .out
                .unbounded_send(Update::State(Box::new(self.state.clone())));
        }
    }

    fn read(&mut self) -> zbus::Result<State> {
        let nm = self.nm()?;
        let adapters: Vec<Adapter> = self
            .devices()?
            .into_iter()
            .map(|(d, name)| Adapter {
                path: d.path.as_str().to_owned(),
                name,
            })
            .collect();
        let internet = nm.get_property::<u32>("Connectivity")? == CONNECTIVITY_FULL;
        let wired = self.wired().unwrap_or_else(|e| {
            debug!("wifi: wired ports: {e}");
            Vec::new()
        });
        let Some(device) = self.device()? else {
            return Ok(State {
                service: true,
                internet,
                wired,
                ..State::default()
            });
        };
        let enabled = nm.get_property::<bool>("WirelessEnabled")?;
        if self.saved.is_none() {
            let (by_name, list) = self.read_saved()?;
            self.saved = Some(by_name);
            self.saved_list = list;
        }
        let saved = self
            .saved
            .as_ref()
            .map(|s| s.keys().cloned().collect::<Vec<_>>());
        let saved = saved.unwrap_or_default();
        let wireless = self.proxy(&*device.path, WIRELESS)?;
        let active: OwnedObjectPath = wireless.get_property("ActiveAccessPoint")?;
        let bitrate: u32 = wireless.get_property("Bitrate").unwrap_or(0);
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
                    secured: ap.secured,
                    enterprise: ap.enterprise,
                    bitrate,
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
        let link = Link::from_device_state(device.state);
        if let Some(c) = &mut current
            && link == Link::Connected
        {
            c.address = self.address(&device.path).ok().flatten();
        }
        Ok(State {
            available: true,
            service: true,
            adapter: device.path.as_str().to_owned(),
            adapters,
            saved: self.saved_list.clone(),
            error: None,
            enabled,
            link,
            current: current.filter(|_| link != Link::Disconnected),
            internet,
            networks,
            connecting: None,
            failure: None,
            wired,
        })
    }

    /// Every Ethernet port with a cable in, as [`sort_wired`] orders them.
    fn wired(&self) -> zbus::Result<Vec<Wired>> {
        let devices: Vec<OwnedObjectPath> = self.nm()?.call("GetDevices", &())?;
        let mut out = Vec::new();
        for path in devices {
            let d = self.proxy(&*path, DEVICE)?;
            if d.get_property::<u32>("DeviceType")? != DEVICE_TYPE_ETHERNET {
                continue;
            }
            let Some(link) = wired_link(d.get_property("State")?) else {
                continue;
            };
            let active: Option<OwnedObjectPath> = d.get_property("ActiveConnection").ok();
            let name = active.filter(|a| a.as_str() != "/").and_then(|a| {
                self.proxy(&*a, ACTIVE)
                    .ok()?
                    .get_property::<String>("Id")
                    .ok()
            });
            let address = if link == Link::Disconnected {
                None
            } else {
                self.address(&path).ok().flatten()
            };
            let speed = self
                .proxy(&*path, WIRED)
                .and_then(|w| w.get_property::<u32>("Speed"))
                .unwrap_or(0);
            out.push(Wired {
                interface: d.get_property::<String>("Interface").unwrap_or_default(),
                name,
                link,
                address,
                speed,
            });
        }
        sort_wired(&mut out);
        Ok(out)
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
            enterprise: (wpa | rsn) & KEY_MGMT_802_1X != 0,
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

    /// Saved Wi-Fi connections by network name, and as a list, last used
    /// first.
    fn read_saved(&self) -> zbus::Result<(HashMap<String, OwnedObjectPath>, Vec<Saved>)> {
        let settings = self.proxy(
            ObjectPath::from_static_str_unchecked(SETTINGS_PATH),
            "org.freedesktop.NetworkManager.Settings",
        )?;
        let list: Vec<OwnedObjectPath> = settings.call("ListConnections", &())?;
        let mut out = HashMap::new();
        let mut saved = Vec::new();
        for path in list {
            let conn = self.proxy(&*path, CONNECTION)?;
            let Ok(s) =
                conn.call::<_, _, HashMap<String, HashMap<String, OwnedValue>>>("GetSettings", &())
            else {
                continue;
            };
            let ssid = s
                .get("802-11-wireless")
                .and_then(|w| w.get("ssid"))
                .and_then(|v| Vec::<u8>::try_from(v.clone()).ok());
            let Some(ssid) = ssid else {
                continue;
            };
            let ssid = String::from_utf8_lossy(&ssid).into_owned();
            let c = s.get("connection");
            let get = |key: &str| c.and_then(|c| c.get(key)).cloned();
            saved.push(Saved {
                path: path.as_str().to_owned(),
                id: get("id")
                    .and_then(|v| String::try_from(v).ok())
                    .unwrap_or_else(|| ssid.clone()),
                ssid: ssid.clone(),
                timestamp: get("timestamp")
                    .and_then(|v| u64::try_from(v).ok())
                    .unwrap_or(0),
                autoconnect: get("autoconnect")
                    .and_then(|v| bool::try_from(v).ok())
                    .unwrap_or(true),
                priority: get("autoconnect-priority")
                    .and_then(|v| i32::try_from(v).ok())
                    .unwrap_or(0),
                metered: Metered::from_value(
                    get("metered")
                        .and_then(|v| i32::try_from(v).ok())
                        .unwrap_or(-1),
                ),
            });
            out.insert(ssid, path);
        }
        saved.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then(a.id.cmp(&b.id)));
        Ok((out, saved))
    }

    fn request(&mut self, r: Request) {
        if !matches!(r, Request::Scan) {
            self.state.error = None;
        }
        let what = match &r {
            Request::Enable(_) => "turning Wi-Fi on or off",
            Request::Connect { .. } | Request::Join(_) => "connecting",
            Request::Disconnect => "disconnecting",
            Request::Scan => "scanning",
            Request::Adapter(_) => "picking the adapter",
            Request::Autoconnect(..) | Request::Priority(..) | Request::SetMetered(..) => {
                "changing the network"
            }
            Request::Forget(_) => "forgetting the network",
        };
        let result = match r {
            Request::Adapter(path) => {
                self.chosen = Some(path);
                Ok(())
            }
            Request::Autoconnect(path, on) => {
                self.update_saved(&path, "autoconnect", OwnedValue::from(on))
            }
            Request::Priority(path, p) => {
                self.update_saved(&path, "autoconnect-priority", OwnedValue::from(p))
            }
            Request::SetMetered(path, m) => {
                self.update_saved(&path, "metered", OwnedValue::from(m.value()))
            }
            Request::Forget(path) => self.forget(&path),
            Request::Join(join) => {
                self.state.failure = None;
                self.state.connecting = Some(join.ssid.clone());
                self.progress = false;
                let ssid = join.ssid.clone();
                let r = self.add_and_activate(&join);
                if r.is_err() {
                    self.state.connecting = None;
                    self.state.failure = Some((ssid, Failure::Other));
                }
                r
            }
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
            if too_soon(&e) {
                debug!("wifi: {what}: {e}");
            } else {
                warn!("wifi: {what}: {e}");
                self.state.error = Some(if denied(&e) {
                    "Not allowed".to_owned()
                } else {
                    format!("Failed {what}: {}", short(&e))
                });
            }
        }
    }

    /// Sets `connection.<key>` of a saved connection, keeping its other
    /// settings and the secrets NetworkManager stores.
    fn update_saved(&mut self, path: &str, key: &str, value: OwnedValue) -> zbus::Result<()> {
        let conn = self.proxy(ObjectPath::try_from(path)?, CONNECTION)?;
        let mut settings: HashMap<String, HashMap<String, OwnedValue>> =
            conn.call("GetSettings", &())?;
        for group in ["802-11-wireless-security", "802-1x"] {
            if !settings.contains_key(group) {
                continue;
            }
            // Secrets kept by an agent are not NetworkManager's to give;
            // the update leaves them alone.
            if let Ok(secrets) = conn
                .call::<_, _, HashMap<String, HashMap<String, OwnedValue>>>("GetSecrets", &(group,))
            {
                for (g, values) in secrets {
                    settings.entry(g).or_default().extend(values);
                }
            }
        }
        settings
            .entry("connection".to_owned())
            .or_default()
            .insert(key.to_owned(), value);
        conn.call::<_, _, ()>("Update", &(settings,))?;
        self.saved = None;
        Ok(())
    }

    fn forget(&mut self, path: &str) -> zbus::Result<()> {
        self.proxy(ObjectPath::try_from(path)?, CONNECTION)?
            .call::<_, _, ()>("Delete", &())?;
        self.saved = None;
        Ok(())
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
        self.add_and_activate(&Join {
            ssid: ssid.to_owned(),
            hidden: false,
            security: password.map_or(Security::Open, |p| Security::Personal(p.to_owned())),
        })
    }

    /// Adds a connection for a network that is not saved and joins it.
    /// It is removed again if joining fails.
    fn add_and_activate(&mut self, join: &Join) -> zbus::Result<()> {
        let Some(device) = self.device()? else {
            return Ok(());
        };
        let point = if join.hidden {
            None
        } else {
            self.access_point_path(&device.path, &join.ssid)?
        };
        let point = point
            .unwrap_or_else(|| OwnedObjectPath::from(ObjectPath::from_static_str_unchecked("/")));
        info!("wifi: connecting to new network {}", join.ssid);
        let groups = connection_settings(join);
        let settings: HashMap<&str, HashMap<&str, Value<'_>>> = groups
            .iter()
            .map(|(group, values)| (*group, values.iter().map(|(k, v)| (*k, value(v))).collect()))
            .collect();
        let (conn, _active): (OwnedObjectPath, OwnedObjectPath) = self.nm()?.call(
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
                        .proxy(&*conn, CONNECTION)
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

/// A setting as D-Bus sends it.
fn value(s: &Setting) -> Value<'_> {
    match s {
        Setting::Str(v) => Value::from(v.as_str()),
        Setting::Bytes(v) => Value::from(v.clone()),
        Setting::Bool(v) => Value::from(*v),
        Setting::Strs(v) => Value::from(v.clone()),
    }
}

/// The D-Bus error name of a method error.
fn error_name(e: &zbus::Error) -> &str {
    match e {
        zbus::Error::MethodError(name, _, _) => name.as_str(),
        _ => "",
    }
}

/// Polkit or NetworkManager refused: the user may not change this.
fn denied(e: &zbus::Error) -> bool {
    let name = error_name(e);
    name.ends_with("PermissionDenied") || name.ends_with("NotAuthorized")
}

/// A scan NetworkManager refuses as too soon after the last one.
fn too_soon(e: &zbus::Error) -> bool {
    error_name(e).ends_with("Device.NotAllowed")
}

/// The message of an error without its D-Bus name.
fn short(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(m), _) => m.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIFI: &str = "/org/freedesktop/NetworkManager/Devices/3";
    const CABLE: &str = "/org/freedesktop/NetworkManager/Devices/2";

    #[test]
    fn only_the_wifi_device_drives_progress() {
        assert!(matches!(
            signal_msg(WIFI, Some((100, 0)), WIFI),
            Msg::DeviceState(100, 0)
        ));
        assert!(matches!(
            signal_msg(CABLE, Some((120, 7)), WIFI),
            Msg::Changed { settings: false }
        ));
        // Without a Wi-Fi device, no state change is taken for one.
        assert!(matches!(
            signal_msg(CABLE, Some((100, 0)), ""),
            Msg::Changed { settings: false }
        ));
        assert!(matches!(
            signal_msg(WIFI, None, WIFI),
            Msg::Changed { settings: false }
        ));
        assert!(matches!(
            signal_msg("/org/freedesktop/NetworkManager/Settings/4", None, WIFI),
            Msg::Changed { settings: true }
        ));
    }
}
