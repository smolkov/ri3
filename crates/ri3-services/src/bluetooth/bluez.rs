//! The BlueZ client, over the system D-Bus. A worker thread reads the
//! adapters and devices and carries out requests; a second thread
//! listens to BlueZ's signals and tells the worker to read again; a third
//! answers the pairing agent's method calls, which wait for the user.
//! Pairing and connecting run on threads of their own, so *Cancel* gets
//! through while they wait.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_channel::mpsc::UnboundedSender;
use tracing::{debug, info, warn};
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Message;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{
    Adapter, Answer, Busy, DISCOVERABLE_SECONDS, Device, Failure, Prompt, Request, State, Update,
    kind,
};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";
const AGENT: &str = "org.bluez.Agent1";
/// Where the pairing agent answers.
const AGENT_PATH: &str = "/org/ri3/agent";
const SETTLE: Duration = Duration::from_millis(150);
/// Without BlueZ, look again this often.
const RETRY: Duration = Duration::from_secs(10);

/// What BlueZ's `GetManagedObjects` gives: per object, per interface, its
/// properties.
pub type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

#[derive(Debug)]
pub enum Msg {
    Request(Request),
    Changed,
    /// A device moved on in a long operation.
    Busy(String, Option<Busy>),
    /// A long operation ended.
    Done(String, Result<(), Failure>),
    Prompt(Prompt),
    /// The agent's question was withdrawn: BlueZ canceled it.
    PromptGone,
}

pub fn run(me: &Sender<Msg>, inbox: &Receiver<Msg>, out: &UnboundedSender<Update>) {
    let conn = match Connection::system() {
        Ok(c) => c,
        Err(e) => {
            info!("bluetooth: no system bus: {e}");
            let _ = out.unbounded_send(Update::State(Box::default()));
            return;
        }
    };
    let pending: Pending = Arc::default();
    let signals = conn.clone();
    let tx = me.clone();
    std::thread::spawn(move || listen(&signals, &tx));
    let agent = conn.clone();
    let tx = me.clone();
    let waiting = pending.clone();
    std::thread::spawn(move || serve_agent(&agent, &tx, &waiting));
    let mut worker = Worker {
        conn,
        me: me.clone(),
        out: out.clone(),
        state: State::default(),
        chosen: None,
        agent: false,
        pending,
    };
    worker.refresh();
    loop {
        let wait = if worker.state.service {
            Duration::MAX
        } else {
            RETRY
        };
        let first = match inbox.recv_timeout(wait) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut next = first;
        while let Some(msg) = next {
            worker.handle(msg);
            next = inbox.recv_timeout(SETTLE).ok();
        }
        worker.refresh();
        if out.is_closed() {
            return;
        }
    }
}

/// Forwards BlueZ's signals to the worker.
fn listen(conn: &Connection, tx: &Sender<Msg>) {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(BLUEZ)
        .map(zbus::match_rule::Builder::build);
    let iter = match rule.and_then(|r| MessageIterator::for_match_rule(r, conn, Some(256))) {
        Ok(i) => i,
        Err(e) => {
            warn!("bluetooth: cannot follow BlueZ: {e}");
            return;
        }
    };
    for _ in iter.flatten() {
        if tx.send(Msg::Changed).is_err() {
            return;
        }
    }
}

/// Agent method calls waiting for the user, by prompt id.
type Pending = Arc<Mutex<HashMap<u32, Message>>>;

/// Answers BlueZ's calls to the pairing agent. Questions wait in
/// `pending` until the user answers on the page.
fn serve_agent(conn: &Connection, tx: &Sender<Msg>, pending: &Pending) {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::MethodCall)
        .interface(AGENT)
        .and_then(|b| b.path(AGENT_PATH))
        .map(zbus::match_rule::Builder::build);
    let iter = match rule.and_then(|r| MessageIterator::for_match_rule(r, conn, Some(64))) {
        Ok(i) => i,
        Err(e) => {
            warn!("bluetooth: no pairing agent: {e}");
            return;
        }
    };
    let ids = AtomicU32::new(1);
    for msg in iter.flatten() {
        let header = msg.header();
        let member = header
            .member()
            .map(|m| m.as_str().to_owned())
            .unwrap_or_default();
        let body = msg.body();
        let id = ids.fetch_add(1, Ordering::Relaxed);
        let device = |path: OwnedObjectPath| path.as_str().to_owned();
        let prompt = match member.as_str() {
            "RequestPinCode" => {
                body.deserialize::<OwnedObjectPath>()
                    .ok()
                    .map(|d| Prompt::EnterPin {
                        id,
                        device: device(d),
                    })
            }
            "RequestPasskey" => {
                body.deserialize::<OwnedObjectPath>()
                    .ok()
                    .map(|d| Prompt::EnterPasskey {
                        id,
                        device: device(d),
                    })
            }
            "RequestConfirmation" => {
                body.deserialize::<(OwnedObjectPath, u32)>()
                    .ok()
                    .map(|(d, passkey)| Prompt::Confirm {
                        id,
                        device: device(d),
                        passkey,
                    })
            }
            "RequestAuthorization" => {
                body.deserialize::<OwnedObjectPath>()
                    .ok()
                    .map(|d| Prompt::Authorize {
                        id,
                        device: device(d),
                        service: None,
                    })
            }
            "AuthorizeService" => {
                body.deserialize::<(OwnedObjectPath, String)>()
                    .ok()
                    .map(|(d, uuid)| Prompt::Authorize {
                        id,
                        device: device(d),
                        service: Some(uuid),
                    })
            }
            // Shown, answered at once.
            "DisplayPinCode" => {
                let shown = body
                    .deserialize::<(OwnedObjectPath, String)>()
                    .ok()
                    .map(|(d, pin)| Prompt::TypePin {
                        device: device(d),
                        pin,
                    });
                let _ = conn.reply(&header, &());
                if let Some(p) = shown {
                    let _ = tx.send(Msg::Prompt(p));
                }
                continue;
            }
            "DisplayPasskey" => {
                let shown = body.deserialize::<(OwnedObjectPath, u32, u16)>().ok().map(
                    |(d, passkey, entered)| Prompt::TypePasskey {
                        device: device(d),
                        passkey,
                        entered,
                    },
                );
                let _ = conn.reply(&header, &());
                if let Some(p) = shown {
                    let _ = tx.send(Msg::Prompt(p));
                }
                continue;
            }
            "Cancel" => {
                if let Ok(mut p) = pending.lock() {
                    p.clear();
                }
                let _ = conn.reply(&header, &());
                let _ = tx.send(Msg::PromptGone);
                continue;
            }
            // "Release" and anything else: nothing to do.
            _ => {
                let _ = conn.reply(&header, &());
                continue;
            }
        };
        let Some(prompt) = prompt else {
            let _ = conn.reply_error(&header, "org.bluez.Error.Rejected", &"bad request");
            continue;
        };
        if let Ok(mut p) = pending.lock() {
            p.insert(id, msg.clone());
        }
        if tx.send(Msg::Prompt(prompt)).is_err() {
            return;
        }
    }
}

struct Worker {
    conn: Connection,
    me: Sender<Msg>,
    out: UnboundedSender<Update>,
    state: State,
    /// The adapter picked on the page, by path; the first one if unset.
    chosen: Option<String>,
    /// The pairing agent is registered with BlueZ.
    agent: bool,
    pending: Pending,
}

impl Worker {
    fn proxy<'a>(&self, path: &'a str, iface: &'a str) -> zbus::Result<Proxy<'a>> {
        proxy(&self.conn, path, iface)
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Request(r) => self.request(r),
            Msg::Changed => {}
            Msg::Busy(path, busy) => self.set_busy(&path, busy),
            Msg::Done(path, result) => {
                self.set_busy(&path, None);
                self.state.failures.retain(|(p, _)| *p != path);
                if let Err(f) = result {
                    info!("bluetooth: {path}: {}", f.message());
                    self.state.failures.push((path, f));
                }
                if self.state.prompt.as_ref().is_some_and(|p| {
                    matches!(p, Prompt::TypePasskey { .. } | Prompt::TypePin { .. })
                }) {
                    self.state.prompt = None;
                }
            }
            Msg::Prompt(p) => self.state.prompt = Some(p),
            Msg::PromptGone => self.state.prompt = None,
        }
    }

    fn set_busy(&mut self, path: &str, busy: Option<Busy>) {
        self.state.busy.retain(|(p, _)| p != path);
        if let Some(b) = busy {
            self.state.busy.push((path.to_owned(), b));
        }
    }

    fn refresh(&mut self) {
        let read = self
            .proxy("/", "org.freedesktop.DBus.ObjectManager")
            .and_then(|p| p.call::<_, _, Objects>("GetManagedObjects", &()));
        let mut state = match read {
            Ok(objects) => {
                let (adapters, devices) = parse(&objects);
                let adapter = self
                    .chosen
                    .clone()
                    .filter(|c| adapters.iter().any(|a| a.path == *c))
                    .or_else(|| adapters.first().map(|a| a.path.clone()))
                    .unwrap_or_default();
                State {
                    service: true,
                    devices: devices
                        .into_iter()
                        .filter(|d| d.adapter == adapter)
                        .collect(),
                    adapters,
                    adapter,
                    ..State::default()
                }
            }
            Err(e) => {
                debug!("bluetooth: {e}");
                self.agent = false;
                State::default()
            }
        };
        if state.service && !self.agent {
            self.agent = self.register_agent();
        }
        state.busy.clone_from(&self.state.busy);
        state.failures.clone_from(&self.state.failures);
        state.prompt.clone_from(&self.state.prompt);
        state.error.clone_from(&self.state.error);
        if state != self.state {
            self.state = state;
            let _ = self
                .out
                .unbounded_send(Update::State(Box::new(self.state.clone())));
        }
    }

    /// Registers the pairing agent, as the default one while the window
    /// is open. BlueZ drops it when the program exits.
    fn register_agent(&self) -> bool {
        let path = ObjectPath::from_static_str_unchecked(AGENT_PATH);
        let result = self
            .proxy("/org/bluez", "org.bluez.AgentManager1")
            .and_then(|m| {
                m.call::<_, _, ()>("RegisterAgent", &(&path, "KeyboardDisplay"))?;
                m.call::<_, _, ()>("RequestDefaultAgent", &(&path,))
            });
        match result {
            Ok(()) => {
                info!("bluetooth: pairing agent registered");
                true
            }
            Err(e) => {
                // Not tried again until BlueZ restarts: pairing still works
                // for devices that need no code.
                warn!("bluetooth: pairing agent: {e}");
                true
            }
        }
    }

    fn request(&mut self, r: Request) {
        self.state.error = None;
        let adapter = self.state.adapter.clone();
        let result: zbus::Result<()> = match r {
            Request::Adapter(path) => {
                self.chosen = Some(path);
                Ok(())
            }
            Request::Power(on) => self.set(&adapter, ADAPTER, "Powered", on),
            Request::Alias(name) => self.set(&adapter, ADAPTER, "Alias", name.as_str()),
            Request::Discoverable(on) => {
                if on {
                    let _ = self.set(
                        &adapter,
                        ADAPTER,
                        "DiscoverableTimeout",
                        DISCOVERABLE_SECONDS,
                    );
                }
                self.set(&adapter, ADAPTER, "Discoverable", on)
            }
            Request::Scan(on) => {
                let method = if on {
                    "StartDiscovery"
                } else {
                    "StopDiscovery"
                };
                match self
                    .proxy(&adapter, ADAPTER)
                    .and_then(|p| p.call::<_, _, ()>(method, &()))
                {
                    // Already scanning.
                    Err(e) if error_name(&e).ends_with("InProgress") => Ok(()),
                    // Already stopped, or the adapter went off.
                    Err(e) if !on => {
                        debug!("bluetooth: {method}: {e}");
                        Ok(())
                    }
                    other => other,
                }
            }
            Request::Pair(path) => {
                self.state.failures.retain(|(p, _)| *p != path);
                self.set_busy(&path, Some(Busy::Pairing));
                self.long(path, pair);
                Ok(())
            }
            Request::Connect(path) => {
                self.state.failures.retain(|(p, _)| *p != path);
                self.set_busy(&path, Some(Busy::Connecting));
                self.long(path, |conn, path, _| call(conn, path, "Connect"));
                Ok(())
            }
            Request::Disconnect(path) => {
                self.set_busy(&path, Some(Busy::Disconnecting));
                self.long(path, |conn, path, _| call(conn, path, "Disconnect"));
                Ok(())
            }
            Request::Cancel(path) => self
                .proxy(&path, DEVICE)
                .and_then(|p| p.call::<_, _, ()>("CancelPairing", &())),
            Request::Trust(path, on) => self.set(&path, DEVICE, "Trusted", on),
            Request::Block(path, on) => self.set(&path, DEVICE, "Blocked", on),
            Request::Rename(path, name) => self.set(&path, DEVICE, "Alias", name.as_str()),
            Request::Remove(path) => {
                self.state.failures.retain(|(p, _)| *p != path);
                let device = ObjectPath::try_from(path.as_str()).map_err(zbus::Error::from);
                device.and_then(|d| {
                    self.proxy(&adapter, ADAPTER)?
                        .call::<_, _, ()>("RemoveDevice", &(d,))
                })
            }
            Request::Answer(id, answer) => {
                self.answer(id, &answer);
                Ok(())
            }
        };
        if let Err(e) = result {
            warn!("bluetooth: {e}");
            self.state.error = Some(if error_name(&e).ends_with("NotAuthorized") {
                "Not allowed".to_owned()
            } else {
                short(&e)
            });
        }
    }

    fn set<'v>(
        &self,
        path: &str,
        iface: &str,
        name: &str,
        value: impl Into<Value<'v>> + 'v,
    ) -> zbus::Result<()> {
        if path.is_empty() {
            return Ok(());
        }
        self.proxy(path, iface)?
            .set_property(name, value)
            .map_err(zbus::Error::from)
    }

    /// Runs a slow call on a thread of its own; its end comes back as
    /// `Done`.
    fn long(
        &self,
        path: String,
        op: impl FnOnce(&Connection, &str, &Sender<Msg>) -> Result<(), Failure> + Send + 'static,
    ) {
        let conn = self.conn.clone();
        let tx = self.me.clone();
        std::thread::spawn(move || {
            let result = op(&conn, &path, &tx);
            let _ = tx.send(Msg::Done(path, result));
        });
    }

    /// Replies to the agent's waiting call.
    fn answer(&mut self, id: u32, answer: &Answer) {
        self.state.prompt = None;
        let Some(msg) = self.pending.lock().ok().and_then(|mut p| p.remove(&id)) else {
            return;
        };
        let header = msg.header();
        let sent = match answer {
            Answer::Yes => self.conn.reply(&header, &()),
            Answer::Pin(pin) => self.conn.reply(&header, pin),
            Answer::Passkey(key) => self.conn.reply(&header, key),
            Answer::No => {
                self.conn
                    .reply_error(&header, "org.bluez.Error.Rejected", &"Rejected by the user")
            }
        };
        if let Err(e) = sent {
            debug!("bluetooth: answering the agent: {e}");
        }
    }
}

fn proxy<'a>(conn: &Connection, path: &'a str, iface: &'a str) -> zbus::Result<Proxy<'a>> {
    zbus::blocking::proxy::Builder::new(conn)
        .destination(BLUEZ)?
        .path(path)?
        .interface(iface)?
        .cache_properties(CacheProperties::No)
        .build()
}

/// Calls a device method that may take seconds.
fn call(conn: &Connection, path: &str, method: &str) -> Result<(), Failure> {
    match proxy(conn, path, DEVICE).and_then(|p| p.call::<_, _, ()>(method, &())) {
        Ok(()) => Ok(()),
        Err(e) if error_name(&e).ends_with("AlreadyConnected") => Ok(()),
        Err(e) => Err(failure(&e)),
    }
}

/// Pairs, trusts and connects a device.
fn pair(conn: &Connection, path: &str, tx: &Sender<Msg>) -> Result<(), Failure> {
    call(conn, path, "Pair")?;
    // Trusted: it connects again by itself, without asking.
    let trusted = proxy(conn, path, DEVICE).and_then(|p| Ok(p.set_property("Trusted", true)?));
    if let Err(e) = trusted {
        debug!("bluetooth: trusting {path}: {e}");
    }
    let _ = tx.send(Msg::Busy(path.to_owned(), Some(Busy::Connecting)));
    call(conn, path, "Connect")
}

fn error_name(e: &zbus::Error) -> &str {
    match e {
        zbus::Error::MethodError(name, _, _) => name.as_str(),
        _ => "",
    }
}

fn short(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(m), _) => m.clone(),
        other => other.to_string(),
    }
}

fn failure(e: &zbus::Error) -> Failure {
    match e {
        zbus::Error::MethodError(name, message, _) => {
            Failure::from_error(name.as_str(), message.as_deref().unwrap_or_default())
        }
        other => Failure::Other(other.to_string()),
    }
}

/// The adapters and devices among BlueZ's objects, sorted by path.
pub fn parse(objects: &Objects) -> (Vec<Adapter>, Vec<Device>) {
    let mut adapters = Vec::new();
    let mut devices = Vec::new();
    for (path, ifaces) in objects {
        let path = path.as_str().to_owned();
        if let Some(a) = ifaces.get(ADAPTER) {
            adapters.push(Adapter {
                path: path.clone(),
                address: string(a, "Address"),
                name: string(a, "Alias"),
                powered: flag(a, "Powered"),
                discoverable: flag(a, "Discoverable"),
                discovering: flag(a, "Discovering"),
            });
        }
        if let Some(d) = ifaces.get(DEVICE) {
            let address = string(d, "Address");
            let alias = string(d, "Alias");
            let uuids: Vec<String> = d
                .get("UUIDs")
                .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
                .unwrap_or_default();
            let class = d.get("Class").and_then(|v| u32::try_from(v.clone()).ok());
            devices.push(Device {
                path,
                adapter: d
                    .get("Adapter")
                    .and_then(|v| OwnedObjectPath::try_from(v.clone()).ok())
                    .map(|p| p.as_str().to_owned())
                    .unwrap_or_default(),
                // BlueZ makes the alias from the address when there is no
                // name.
                named: d.contains_key("Name")
                    || (!alias.is_empty() && alias.replace('-', ":") != address),
                name: if alias.is_empty() {
                    address.clone()
                } else {
                    alias
                },
                address,
                kind: kind(class, &string(d, "Icon"), &uuids),
                paired: flag(d, "Paired"),
                connected: flag(d, "Connected"),
                trusted: flag(d, "Trusted"),
                blocked: flag(d, "Blocked"),
                rssi: d.get("RSSI").and_then(|v| i16::try_from(v.clone()).ok()),
                battery: ifaces
                    .get(BATTERY)
                    .and_then(|b| b.get("Percentage"))
                    .and_then(|v| u8::try_from(v.clone()).ok()),
                uuids,
            });
        }
    }
    adapters.sort_by(|a, b| a.path.cmp(&b.path));
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    (adapters, devices)
}

fn string(props: &HashMap<String, OwnedValue>, key: &str) -> String {
    props
        .get(key)
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default()
}

fn flag(props: &HashMap<String, OwnedValue>, key: &str) -> bool {
    props
        .get(key)
        .and_then(|v| bool::try_from(v.clone()).ok())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned<'a>(v: impl Into<Value<'a>>) -> OwnedValue {
        OwnedValue::try_from(v.into()).unwrap()
    }

    #[test]
    fn adapters_and_devices_from_bluez_objects() {
        let mut objects: Objects = HashMap::new();
        objects.insert(
            OwnedObjectPath::try_from("/org/bluez/hci0").unwrap(),
            HashMap::from([(
                ADAPTER.to_owned(),
                HashMap::from([
                    ("Address".to_owned(), owned("AA:BB:CC:00:11:22")),
                    ("Alias".to_owned(), owned("laptop")),
                    ("Powered".to_owned(), owned(true)),
                ]),
            )]),
        );
        objects.insert(
            OwnedObjectPath::try_from("/org/bluez/hci0/dev_00_11").unwrap(),
            HashMap::from([
                (
                    DEVICE.to_owned(),
                    HashMap::from([
                        ("Address".to_owned(), owned("00:11:22:33:44:55")),
                        ("Name".to_owned(), owned("WH-1000XM4")),
                        ("Alias".to_owned(), owned("My headphones")),
                        (
                            "Adapter".to_owned(),
                            owned(ObjectPath::try_from("/org/bluez/hci0").unwrap()),
                        ),
                        ("Class".to_owned(), owned(0x24_0404u32)),
                        ("Paired".to_owned(), owned(true)),
                        ("Connected".to_owned(), owned(true)),
                        ("RSSI".to_owned(), owned(-60i16)),
                        (
                            "UUIDs".to_owned(),
                            owned(vec!["0000110b-0000-1000-8000-00805f9b34fb".to_owned()]),
                        ),
                    ]),
                ),
                (
                    BATTERY.to_owned(),
                    HashMap::from([("Percentage".to_owned(), owned(80u8))]),
                ),
            ]),
        );
        objects.insert(
            OwnedObjectPath::try_from("/org/bluez/hci0/dev_66_77").unwrap(),
            HashMap::from([(
                DEVICE.to_owned(),
                HashMap::from([
                    ("Address".to_owned(), owned("66:77:88:99:AA:BB")),
                    ("Alias".to_owned(), owned("66-77-88-99-AA-BB")),
                ]),
            )]),
        );
        let (adapters, devices) = parse(&objects);
        assert_eq!(adapters.len(), 1);
        assert_eq!(adapters[0].name, "laptop");
        assert!(adapters[0].powered && !adapters[0].discoverable);
        let h = &devices[0];
        assert_eq!(h.name, "My headphones");
        assert!(h.named && h.paired && h.connected);
        assert_eq!(h.adapter, "/org/bluez/hci0");
        assert_eq!(h.kind, super::super::Kind::Headset);
        assert_eq!(h.rssi, Some(-60));
        assert_eq!(h.battery, Some(80));
        // No name: BlueZ's alias is the address.
        assert!(!devices[1].named);
    }
}
