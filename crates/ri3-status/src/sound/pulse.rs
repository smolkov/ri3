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

use iced::futures::channel::mpsc::UnboundedSender;
use libpulse_binding as pa;
use pa::callbacks::ListResult;
use pa::context::subscribe::{Facility, InterestMaskSet};
use pa::context::{Context, FlagSet as ContextFlags, State as ContextState};
use pa::def::BufferAttr;
use pa::mainloop::threaded::Mainloop;
use pa::proplist::properties;
use pa::sample::{Format, Spec};
use pa::stream::{FlagSet as StreamFlags, PeekResult, Stream};
use pa::volume::{ChannelVolumes, Volume};
use tracing::{debug, info, warn};

use super::{App, Device, Request, State, Update};

/// What the worker's inbox gets.
#[derive(Debug)]
pub enum Msg {
    Request(Request),
    /// The context's state changed.
    Context,
    /// Something of this kind changed on the server.
    Changed(Facility),
    Outputs(Vec<(Device, ChannelVolumes)>),
    Inputs(Vec<(Device, ChannelVolumes)>),
    Apps(Vec<(App, ChannelVolumes)>),
    Defaults(String, String),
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
    /// Channel volumes of devices and apps, by name and index.
    devices: HashMap<String, ChannelVolumes>,
    apps: HashMap<u32, ChannelVolumes>,
    meter: Option<Rc<RefCell<Stream>>>,
    meter_on: bool,
    /// The input the meter listens to.
    meter_source: String,
}

impl Worker {
    fn connect(me: &Sender<Msg>, out: &UnboundedSender<Update>, meter_on: bool) -> Option<Self> {
        let mut mainloop = Mainloop::new()?;
        let mut context = Context::new(&mainloop, "ri3-status")?;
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

    fn remember(&mut self, list: Vec<(Device, ChannelVolumes)>) -> Vec<Device> {
        for (d, v) in &list {
            self.devices.insert(d.name.clone(), *v);
        }
        list.into_iter().map(|(d, _)| d).collect()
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
                ListResult::Item(i) => list.push((
                    Device {
                        name: i.name.as_deref().unwrap_or_default().to_owned(),
                        description: i.description.as_deref().unwrap_or_default().to_owned(),
                        volume: percent(i.volume.max()),
                        muted: i.mute,
                    },
                    i.volume,
                )),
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
                ListResult::Item(i) if i.monitor_of_sink.is_none() => list.push((
                    Device {
                        name: i.name.as_deref().unwrap_or_default().to_owned(),
                        description: i.description.as_deref().unwrap_or_default().to_owned(),
                        volume: percent(i.volume.max()),
                        muted: i.mute,
                    },
                    i.volume,
                )),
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
        let device = |name: &str, p: u32, devices: &HashMap<String, ChannelVolumes>| {
            devices.get(name).map(|v| scaled(*v, p))
        };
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
            }
            Request::Meter(_) => {}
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

impl Drop for Worker {
    fn drop(&mut self) {
        self.mainloop.lock();
        if let Some(m) = self.meter.take() {
            let _ = m.borrow_mut().disconnect();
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
    defaults: bool,
}

impl Queries {
    fn all() -> Self {
        Self {
            outputs: true,
            inputs: true,
            apps: true,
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
}
