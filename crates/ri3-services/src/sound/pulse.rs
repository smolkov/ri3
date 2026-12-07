//! The PulseAudio client: PipeWire serves this interface. One worker
//! thread owns the threaded main loop and the context; it waits on its
//! inbox for requests and for what the server's callbacks report, so all
//! state lives in this thread. Callbacks run on the main loop's thread
//! and only translate what they get into inbox messages.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use futures_channel::mpsc::UnboundedSender;
use libpulse_binding as pa;
use pa::callbacks::ListResult;
use pa::channelmap::{Map, Position};
use pa::context::subscribe::{Facility, InterestMaskSet};
use pa::context::{Context, FlagSet as ContextFlags, State as ContextState};
use pa::def::{BufferAttr, PortAvailable};
use pa::mainloop::threaded::Mainloop;
use pa::proplist::{Proplist, properties};
use pa::sample::{Format, Spec};
use pa::stream::{FlagSet as StreamFlags, PeekResult, SeekMode, State as StreamState, Stream};
use pa::volume::{ChannelVolumes, Volume};
use tracing::{debug, info, warn};

use super::{App, Card, Device, Port, Profile, Request, State, Update, tone};

/// What the worker's inbox gets.
#[derive(Debug)]
pub enum Msg {
    Request(Request),
    /// The context's state changed.
    Context,
    /// Something of this kind changed on the server.
    Changed(Facility),
    Outputs(Vec<(Device, ChannelVolumes, Map)>),
    Inputs(Vec<(Device, ChannelVolumes, Map)>),
    Apps(Vec<(App, ChannelVolumes)>),
    Recordings(Vec<App>),
    Cards(Vec<Card>),
    Defaults(String, String),
    /// The test sound's stream changed state.
    TestState,
    /// The test sound's channel finished playing.
    TestPlayed,
}

/// The name the sound server shows for this program.
fn client_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "ri3".to_owned())
}

/// Ports as the page lists them.
fn port(name: Option<&str>, description: Option<&str>, available: PortAvailable) -> Port {
    Port {
        name: name.unwrap_or_default().to_owned(),
        description: description.or(name).unwrap_or_default().to_owned(),
        plugged: match available {
            PortAvailable::Yes => Some(true),
            PortAvailable::No => Some(false),
            PortAvailable::Unknown => None,
        },
    }
}

fn is_bluetooth(props: &Proplist, name: &str) -> bool {
    props.get_str(properties::DEVICE_BUS).as_deref() == Some("bluetooth")
        || name.starts_with("bluez")
}

/// The balance of `volumes`, left -100 to right 100.
pub(super) fn balance_of(volumes: &ChannelVolumes, map: &Map) -> i32 {
    (volumes.get_balance(map) * 100.0).round() as i32
}

/// `volumes` with the balance set; the loudest channel stays as it is.
pub(super) fn with_balance(mut volumes: ChannelVolumes, map: &Map, balance: i32) -> ChannelVolumes {
    let b = balance.clamp(-100, 100) as f32 / 100.0;
    let _ = volumes.set_balance(map, b);
    volumes
}

/// Runs the backend: connects, follows the server, and connects again
/// when the server goes away.
pub fn run(me: &Sender<Msg>, inbox: &Receiver<Msg>, out: &UnboundedSender<Update>) {
    // Whether the panel wants the level meter, kept across connections.
    let mut meter_on = false;
    let mut warned = false;
    loop {
        let Some(mut worker) = Worker::connect(me, out, meter_on) else {
            // No server to connect to yet: try again, as after a restart.
            if !warned {
                warn!("sound: cannot connect to the sound server; trying again every 2 s");
                warned = true;
            }
            if out.is_closed() {
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        warned = false;
        if !worker.serve(inbox) {
            return;
        }
        meter_on = worker.meter_on;
        drop(worker);
        let _ = out.unbounded_send(Update::State(State::default()));
        std::thread::sleep(Duration::from_secs(2));
        // Requests made while there was no server are void, but the
        // meter is still wanted or not.
        while let Ok(msg) = inbox.try_recv() {
            if let Msg::Request(Request::Meter(on)) = msg {
                meter_on = on;
            }
        }
    }
}

/// A volume in percent.
fn percent(v: Volume) -> u32 {
    let normal = u64::from(Volume::NORMAL.0);
    u32::try_from((u64::from(v.0) * 100 + normal / 2) / normal).unwrap_or(u32::MAX)
}

fn volume(percent: u32) -> Volume {
    let normal = u64::from(Volume::NORMAL.0);
    Volume(u32::try_from(u64::from(percent) * normal / 100).unwrap_or(Volume::NORMAL.0))
}

/// `volumes` set so their loudest channel is at `percent`, keeping the
/// balance.
fn scaled(mut volumes: ChannelVolumes, percent: u32) -> ChannelVolumes {
    volumes.scale(volume(percent));
    volumes
}

struct Worker {
    mainloop: Mainloop,
    context: Context,
    me: Sender<Msg>,
    out: UnboundedSender<Update>,
    state: State,
    /// Channel volumes and maps of devices and apps, by name and index.
    devices: HashMap<String, (ChannelVolumes, Map)>,
    apps: HashMap<u32, ChannelVolumes>,
    meter: Option<Rc<RefCell<Stream>>>,
    meter_on: bool,
    /// The input the meter listens to.
    meter_source: String,
    test: Option<Test>,
}

/// The test sound: the channels still to play, and the stream playing.
struct Test {
    sink: String,
    left: Vec<Position>,
    stream: Option<Rc<RefCell<Stream>>>,
}

impl Worker {
    fn connect(me: &Sender<Msg>, out: &UnboundedSender<Update>, meter_on: bool) -> Option<Self> {
        let mut mainloop = Mainloop::new()?;
        let mut context = Context::new(&mainloop, &client_name())?;
        let tx = me.clone();
        context.set_state_callback(Some(Box::new(move || {
            let _ = tx.send(Msg::Context);
        })));
        // NOFAIL: with no server yet, wait for one.
        if let Err(e) = context.connect(None, ContextFlags::NOFAIL, None) {
            debug!("sound: {e}");
            return None;
        }
        mainloop.lock();
        let started = mainloop.start();
        mainloop.unlock();
        if let Err(e) = started {
            warn!("sound: {e}");
            return None;
        }
        Some(Self {
            mainloop,
            context,
            me: me.clone(),
            out: out.clone(),
            state: State::default(),
            devices: HashMap::new(),
            apps: HashMap::new(),
            meter: None,
            meter_on,
            meter_source: String::new(),
            test: None,
        })
    }

    /// Handles messages until the connection ends (true) or the program
    /// stops listening (false).
    fn serve(&mut self, inbox: &Receiver<Msg>) -> bool {
        while let Ok(first) = inbox.recv() {
            let before = self.state.clone();
            let mut queries = Queries::default();
            let mut next = Some(first);
            while let Some(msg) = next {
                if !self.handle(msg, &mut queries) {
                    return true;
                }
                next = inbox.try_recv().ok();
            }
            self.query(queries);
            self.update_meter();
            if self.state != before
                && self
                    .out
                    .unbounded_send(Update::State(self.state.clone()))
                    .is_err()
            {
                return false;
            }
            if self.out.is_closed() {
                return false;
            }
        }
        false
    }

    /// Handles one message; false means the connection is gone.
    fn handle(&mut self, msg: Msg, queries: &mut Queries) -> bool {
        match msg {
            Msg::Context => {
                self.mainloop.lock();
                let state = self.context.get_state();
                self.mainloop.unlock();
                match state {
                    ContextState::Ready => {
                        info!("sound: connected");
                        self.state.connected = true;
                        self.subscribe();
                        *queries = Queries::all();
                    }
                    ContextState::Failed | ContextState::Terminated => {
                        info!("sound: the server went away");
                        return false;
                    }
                    _ => {}
                }
            }
            Msg::Changed(facility) => match facility {
                Facility::Sink => queries.outputs = true,
                Facility::Source => queries.inputs = true,
                Facility::SinkInput => queries.apps = true,
                Facility::SourceOutput => queries.recordings = true,
                Facility::Card => queries.cards = true,
                Facility::Server => queries.defaults = true,
                _ => {}
            },
            Msg::Outputs(list) => {
                self.state.outputs = self.remember(list);
            }
            Msg::Inputs(list) => {
                self.state.inputs = self.remember(list);
            }
            Msg::Apps(list) => {
                self.apps = list.iter().map(|(a, v)| (a.index, *v)).collect();
                self.state.apps = list.into_iter().map(|(a, _)| a).collect();
            }
            Msg::Recordings(list) => self.state.recordings = list,
            Msg::Cards(list) => self.state.cards = list,
            Msg::TestState => self.test_state(),
            Msg::TestPlayed => self.next_test_channel(),
            Msg::Defaults(output, input) => {
                self.state.default_output = output;
                self.state.default_input = input;
            }
            Msg::Request(r) => {
                if self.state.connected {
                    self.request(&r);
                }
                if let Request::Meter(on) = r {
                    self.meter_on = on;
                }
            }
        }
        true
    }

    fn remember(&mut self, list: Vec<(Device, ChannelVolumes, Map)>) -> Vec<Device> {
        for (d, v, m) in &list {
            self.devices.insert(d.name.clone(), (*v, *m));
        }
        list.into_iter().map(|(d, _, _)| d).collect()
    }

    fn subscribe(&mut self) {
        let tx = self.me.clone();
        self.mainloop.lock();
        self.context
            .set_subscribe_callback(Some(Box::new(move |facility, _, _| {
                if let Some(f) = facility {
                    let _ = tx.send(Msg::Changed(f));
                }
            })));
        let mask = InterestMaskSet::SINK
            | InterestMaskSet::SOURCE
            | InterestMaskSet::SINK_INPUT
            | InterestMaskSet::SOURCE_OUTPUT
            | InterestMaskSet::CARD
            | InterestMaskSet::SERVER;
        self.context.subscribe(mask, |_| {});
        self.mainloop.unlock();
    }

    /// Asks the server for what changed; the answers come as messages.
    fn query(&mut self, q: Queries) {
        if !self.state.connected || q == Queries::default() {
            return;
        }
        self.mainloop.lock();
        let introspect = self.context.introspect();
        if q.outputs {
            let tx = self.me.clone();
            let mut list = Vec::new();
            introspect.get_sink_info_list(move |r| match r {
                ListResult::Item(i) => {
                    let name = i.name.as_deref().unwrap_or_default().to_owned();
                    list.push((
                        Device {
                            index: i.index,
                            description: i.description.as_deref().unwrap_or_default().to_owned(),
                            volume: percent(i.volume.max()),
                            muted: i.mute,
                            ports: i
                                .ports
                                .iter()
                                .map(|p| {
                                    port(p.name.as_deref(), p.description.as_deref(), p.available)
                                })
                                .collect(),
                            active_port: i
                                .active_port
                                .as_ref()
                                .and_then(|p| p.name.as_deref())
                                .unwrap_or_default()
                                .to_owned(),
                            balance: balance_of(&i.volume, &i.channel_map),
                            can_balance: i.channel_map.can_balance(),
                            card: i.card,
                            bluetooth: is_bluetooth(&i.proplist, &name),
                            codec: i.proplist.get_str("api.bluez5.codec").unwrap_or_default(),
                            name,
                        },
                        i.volume,
                        i.channel_map,
                    ));
                }
                ListResult::End => {
                    let _ = tx.send(Msg::Outputs(std::mem::take(&mut list)));
                }
                ListResult::Error => {}
            });
        }
        if q.inputs {
            let tx = self.me.clone();
            let mut list = Vec::new();
            introspect.get_source_info_list(move |r| match r {
                // Monitors of outputs are not microphones.
                ListResult::Item(i) if i.monitor_of_sink.is_none() => {
                    let name = i.name.as_deref().unwrap_or_default().to_owned();
                    list.push((
                        Device {
                            index: i.index,
                            description: i.description.as_deref().unwrap_or_default().to_owned(),
                            volume: percent(i.volume.max()),
                            muted: i.mute,
                            ports: i
                                .ports
                                .iter()
                                .map(|p| {
                                    port(p.name.as_deref(), p.description.as_deref(), p.available)
                                })
                                .collect(),
                            active_port: i
                                .active_port
                                .as_ref()
                                .and_then(|p| p.name.as_deref())
                                .unwrap_or_default()
                                .to_owned(),
                            balance: 0,
                            can_balance: false,
                            card: i.card,
                            bluetooth: is_bluetooth(&i.proplist, &name),
                            codec: i.proplist.get_str("api.bluez5.codec").unwrap_or_default(),
                            name,
                        },
                        i.volume,
                        i.channel_map,
                    ));
                }
                ListResult::Item(_) => {}
                ListResult::End => {
                    let _ = tx.send(Msg::Inputs(std::mem::take(&mut list)));
                }
                ListResult::Error => {}
            });
        }
        if q.apps {
            let tx = self.me.clone();
            let mut list = Vec::new();
            introspect.get_sink_input_info_list(move |r| match r {
                ListResult::Item(i) if !i.corked && i.has_volume => {
                    let name = i
                        .proplist
                        .get_str(properties::APPLICATION_NAME)
                        .or_else(|| i.name.as_deref().map(str::to_owned))
                        .unwrap_or_default();
                    list.push((
                        App {
                            index: i.index,
                            name,
                            volume: percent(i.volume.max()),
                            muted: i.mute,
                            device: i.sink,
                            icon: i
                                .proplist
                                .get_str(properties::APPLICATION_ICON_NAME)
                                .unwrap_or_default(),
                        },
                        i.volume,
                    ));
                }
                ListResult::Item(_) => {}
                ListResult::End => {
                    let _ = tx.send(Msg::Apps(std::mem::take(&mut list)));
                }
                ListResult::Error => {}
            });
        }
        if q.recordings {
            let tx = self.me.clone();
            let mut list = Vec::new();
            introspect.get_source_output_info_list(move |r| match r {
                // Level meters, such as ours, record peaks only.
                ListResult::Item(i)
                    if !i.corked && i.resample_method.as_deref() != Some("peaks") =>
                {
                    let name = i
                        .proplist
                        .get_str(properties::APPLICATION_NAME)
                        .or_else(|| i.name.as_deref().map(str::to_owned))
                        .unwrap_or_default();
                    list.push(App {
                        index: i.index,
                        name,
                        volume: percent(i.volume.max()),
                        muted: i.mute,
                        device: i.source,
                        icon: i
                            .proplist
                            .get_str(properties::APPLICATION_ICON_NAME)
                            .unwrap_or_default(),
                    });
                }
                ListResult::Item(_) => {}
                ListResult::End => {
                    let _ = tx.send(Msg::Recordings(std::mem::take(&mut list)));
                }
                ListResult::Error => {}
            });
        }
        if q.cards {
            let tx = self.me.clone();
            let mut list = Vec::new();
            introspect.get_card_info_list(move |r| match r {
                ListResult::Item(i) => {
                    let name = i.name.as_deref().unwrap_or_default().to_owned();
                    list.push(Card {
                        index: i.index,
                        description: i
                            .proplist
                            .get_str(properties::DEVICE_DESCRIPTION)
                            .unwrap_or_else(|| name.clone()),
                        profiles: i
                            .profiles
                            .iter()
                            .map(|p| Profile {
                                name: p.name.as_deref().unwrap_or_default().to_owned(),
                                description: p
                                    .description
                                    .as_deref()
                                    .or(p.name.as_deref())
                                    .unwrap_or_default()
                                    .to_owned(),
                                available: p.available,
                            })
                            .collect(),
                        active: i
                            .active_profile
                            .as_ref()
                            .and_then(|p| p.name.as_deref())
                            .unwrap_or_default()
                            .to_owned(),
                        bluetooth: is_bluetooth(&i.proplist, &name),
                        name,
                    });
                }
                ListResult::End => {
                    let _ = tx.send(Msg::Cards(std::mem::take(&mut list)));
                }
                ListResult::Error => {}
            });
        }
        if q.defaults {
            let tx = self.me.clone();
            introspect.get_server_info(move |i| {
                let _ = tx.send(Msg::Defaults(
                    i.default_sink_name
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned(),
                    i.default_source_name
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned(),
                ));
            });
        }
        self.mainloop.unlock();
    }

    fn request(&mut self, r: &Request) {
        self.state.apply(r);
        let device = |name: &str, p: u32, devices: &HashMap<String, (ChannelVolumes, Map)>| {
            devices.get(name).map(|(v, _)| scaled(*v, p))
        };
        if let Request::TestSound(sink) = r {
            self.start_test(sink);
            return;
        }
        self.mainloop.lock();
        let mut introspect = self.context.introspect();
        match r {
            Request::OutputVolume(name, p) => {
                if let Some(v) = device(name, *p, &self.devices) {
                    introspect.set_sink_volume_by_name(name, &v, None);
                }
            }
            Request::OutputMute(name, m) => {
                introspect.set_sink_mute_by_name(name, *m, None);
            }
            Request::InputVolume(name, p) => {
                if let Some(v) = device(name, *p, &self.devices) {
                    introspect.set_source_volume_by_name(name, &v, None);
                }
            }
            Request::InputMute(name, m) => {
                introspect.set_source_mute_by_name(name, *m, None);
            }
            Request::AppVolume(index, p) => {
                if let Some(v) = self.apps.get(index) {
                    introspect.set_sink_input_volume(*index, &scaled(*v, *p), None);
                }
            }
            Request::AppMute(index, m) => {
                introspect.set_sink_input_mute(*index, *m, None);
            }
            Request::DefaultOutput(name) => {
                self.context.set_default_sink(name, |_| {});
                for app in &self.state.apps {
                    introspect.move_sink_input_by_name(app.index, name, None);
                }
            }
            Request::DefaultInput(name) => {
                self.context.set_default_source(name, |_| {});
                for app in &self.state.recordings {
                    introspect.move_source_output_by_name(app.index, name, None);
                }
            }
            Request::Balance(name, b) => {
                if let Some((v, map)) = self.devices.get(name) {
                    let v = with_balance(*v, map, *b);
                    introspect.set_sink_volume_by_name(name, &v, None);
                }
            }
            Request::OutputPort(name, port) => {
                introspect.set_sink_port_by_name(name, port, None);
            }
            Request::InputPort(name, port) => {
                introspect.set_source_port_by_name(name, port, None);
            }
            Request::Profile(card, profile) => {
                introspect.set_card_profile_by_index(*card, profile, None);
            }
            Request::MoveApp(index, name) => {
                introspect.move_sink_input_by_name(*index, name, None);
            }
            Request::MoveRecording(index, name) => {
                introspect.move_source_output_by_name(*index, name, None);
            }
            Request::Meter(_) | Request::TestSound(_) => {}
        }
        self.mainloop.unlock();
    }

    /// Starts, moves or stops the level meter to match what is wanted.
    fn update_meter(&mut self) {
        let source = self
            .state
            .input()
            .filter(|_| self.meter_on && self.state.connected)
            .map(|d| d.name.clone());
        if source.as_deref() == Some(self.meter_source.as_str()) && self.meter.is_some() {
            return;
        }
        self.mainloop.lock();
        if let Some(old) = self.meter.take() {
            let _ = old.borrow_mut().disconnect();
        }
        self.meter_source.clear();
        if let Some(source) = source {
            match self.meter_stream(&source) {
                Some(s) => {
                    self.meter = Some(s);
                    self.meter_source = source;
                }
                None => warn!("sound: no level meter for {source}"),
            }
        }
        self.mainloop.unlock();
    }

    /// A record stream on `source` that reports peaks only, 25 times a
    /// second. Call with the main loop locked.
    fn meter_stream(&mut self, source: &str) -> Option<Rc<RefCell<Stream>>> {
        let spec = Spec {
            format: Format::FLOAT32NE,
            channels: 1,
            rate: 25,
        };
        let stream = Rc::new(RefCell::new(Stream::new(
            &mut self.context,
            "ri3 level meter",
            &spec,
            None,
        )?));
        let weak = Rc::downgrade(&stream);
        let out = self.out.clone();
        stream
            .borrow_mut()
            .set_read_callback(Some(Box::new(move |_| {
                let Some(stream) = weak.upgrade() else {
                    return;
                };
                let mut stream = stream.borrow_mut();
                let level = match stream.peek() {
                    Ok(PeekResult::Data(data)) => data
                        .rchunks_exact(4)
                        .next()
                        .map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]])),
                    Ok(PeekResult::Hole(_)) => None,
                    _ => return,
                };
                let _ = stream.discard();
                if let Some(level) = level {
                    let _ = out.unbounded_send(Update::Level(level.clamp(0.0, 1.0)));
                }
            })));
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: 4,
        };
        let flags = StreamFlags::PEAK_DETECT | StreamFlags::ADJUST_LATENCY | StreamFlags::DONT_MOVE;
        if let Err(e) = stream
            .borrow_mut()
            .connect_record(Some(source), Some(&attr), flags)
        {
            warn!("sound: level meter: {e}");
            return None;
        }
        Some(stream)
    }
}

impl Worker {
    /// Starts the test sound on `sink`: each of its channels in turn.
    fn start_test(&mut self, sink: &str) {
        let Some((_, map)) = self.devices.get(sink) else {
            return;
        };
        let left = map.get().to_vec();
        self.stop_test();
        self.test = Some(Test {
            sink: sink.to_owned(),
            left,
            stream: None,
        });
        self.next_test_channel();
    }

    fn stop_test(&mut self) {
        if let Some(stream) = self.test.take().and_then(|t| t.stream) {
            self.mainloop.lock();
            let _ = stream.borrow_mut().disconnect();
            self.mainloop.unlock();
        }
        self.state.testing = None;
    }

    /// Plays the next channel of the test, or ends it.
    fn next_test_channel(&mut self) {
        let Some(test) = &mut self.test else {
            return;
        };
        self.mainloop.lock();
        if let Some(old) = test.stream.take() {
            let _ = old.borrow_mut().disconnect();
        }
        self.mainloop.unlock();
        if test.left.is_empty() {
            self.stop_test();
            return;
        }
        let position = test.left.remove(0);
        let sink = test.sink.clone();
        let spec = Spec {
            format: Format::S16NE,
            channels: 1,
            rate: 44_100,
        };
        let mut map = Map::default();
        map.set_len(1);
        if let Some(p) = map.get_mut().first_mut() {
            *p = position;
        }
        self.mainloop.lock();
        let stream = Stream::new(&mut self.context, "ri3 test sound", &spec, Some(&map));
        let started = stream.map(|s| {
            let s = Rc::new(RefCell::new(s));
            let tx = self.me.clone();
            s.borrow_mut().set_state_callback(Some(Box::new(move || {
                let _ = tx.send(Msg::TestState);
            })));
            let connected = s.borrow_mut().connect_playback(
                Some(&sink),
                None,
                StreamFlags::DONT_MOVE,
                None,
                None,
            );
            (s, connected)
        });
        self.mainloop.unlock();
        match started {
            Some((s, Ok(()))) => {
                if let Some(t) = &mut self.test {
                    t.stream = Some(s);
                }
                self.state.testing = Some(
                    Position::to_pretty_string(position).unwrap_or_else(|| format!("{position:?}")),
                );
            }
            Some((_, Err(e))) => {
                warn!("sound: test sound: {e}");
                self.stop_test();
            }
            None => self.stop_test(),
        }
    }

    /// The test stream is ready: write the tone and let it play out.
    fn test_state(&mut self) {
        let Some(stream) = self.test.as_ref().and_then(|t| t.stream.clone()) else {
            return;
        };
        self.mainloop.lock();
        let state = stream.borrow().get_state();
        let mut failed = matches!(state, StreamState::Failed | StreamState::Terminated);
        if state == StreamState::Ready {
            let mut s = stream.borrow_mut();
            if s.write(&tone(44_100, 0.5), None, 0, SeekMode::Relative)
                .is_err()
            {
                failed = true;
            } else {
                let tx = self.me.clone();
                let _ = s.drain(Some(Box::new(move |_| {
                    let _ = tx.send(Msg::TestPlayed);
                })));
            }
        }
        self.mainloop.unlock();
        if failed {
            warn!("sound: the test sound could not play");
            self.stop_test();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.mainloop.lock();
        if let Some(m) = self.meter.take() {
            let _ = m.borrow_mut().disconnect();
        }
        if let Some(t) = self.test.take().and_then(|t| t.stream) {
            let _ = t.borrow_mut().disconnect();
        }
        self.context.disconnect();
        self.mainloop.unlock();
        self.mainloop.stop();
    }
}

/// Which lists to ask the server for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Queries {
    outputs: bool,
    inputs: bool,
    apps: bool,
    recordings: bool,
    cards: bool,
    defaults: bool,
}

impl Queries {
    fn all() -> Self {
        Self {
            outputs: true,
            inputs: true,
            apps: true,
            recordings: true,
            cards: true,
            defaults: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_and_back() {
        assert_eq!(percent(Volume::NORMAL), 100);
        assert_eq!(percent(Volume::MUTED), 0);
        for p in [0, 1, 5, 62, 99, 100] {
            assert_eq!(percent(volume(p)), p);
        }
    }

    #[test]
    fn scaling_keeps_the_balance() {
        let mut v = ChannelVolumes::default();
        v.set(2, volume(50));
        v.get_mut()[1] = volume(25);
        let s = scaled(v, 100);
        assert_eq!(percent(s.get()[0]), 100);
        assert_eq!(percent(s.get()[1]), 50);
        // All channels at zero are all set.
        let mut z = ChannelVolumes::default();
        z.set(2, Volume::MUTED);
        assert_eq!(percent(scaled(z, 40).max()), 40);
    }

    #[test]
    fn balance_keeps_the_volume() {
        let mut map = Map::default();
        map.init_stereo();
        let mut v = ChannelVolumes::default();
        v.set(2, volume(80));
        assert_eq!(balance_of(&v, &map), 0);
        // Left: the right side is lowered, the left stays at 80 %.
        let left = with_balance(v, &map, -50);
        assert_eq!(balance_of(&left, &map), -50);
        assert_eq!(percent(left.max()), 80);
        assert_eq!(percent(left.get()[0]), 80);
        assert_eq!(percent(left.get()[1]), 40);
        // And the volume keeps the balance.
        assert_eq!(balance_of(&scaled(left, 40), &map), -50);
        // Without sides there is no balance to set.
        let mut mono = Map::default();
        mono.init_mono();
        let mut m = ChannelVolumes::default();
        m.set(1, volume(70));
        assert!(!mono.can_balance());
        assert_eq!(percent(with_balance(m, &mono, 100).max()), 70);
    }
}
