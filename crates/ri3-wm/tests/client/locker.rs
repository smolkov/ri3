//! A test lock screen: `ext-session-lock-v1` spoken directly, so a test
//! can also send what a real locker would not, such as an unlock from a
//! lock that was refused. Each output gets a lock surface in one colour.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{wl_output, wl_shm, wl_surface};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, QueueHandle};
use smithay_client_toolkit::reexports::protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
    ext_session_lock_v1::{self, ExtSessionLockV1},
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_output, delegate_registry, delegate_shm, registry_handlers};

/// What the compositor told the lock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub locked: bool,
    pub finished: bool,
    /// The compositor ended the connection with a protocol error.
    pub error: bool,
}

enum Cmd {
    Unlock,
    Die,
}

pub struct Locker {
    tx: Sender<Cmd>,
    status: Arc<Mutex<Status>>,
}

impl Locker {
    pub fn status(&self) -> Status {
        *self.status.lock().unwrap()
    }

    /// Sends `unlock_and_destroy`, whether or not the lock was granted.
    pub fn unlock(&self) {
        let _ = self.tx.send(Cmd::Unlock);
    }

    /// Closes the connection without unlocking, as a crash would.
    pub fn die(&self) {
        let _ = self.tx.send(Cmd::Die);
    }
}

struct State {
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    status: Arc<Mutex<Status>>,
}

/// Connects to the compositor at `path`, asks for a lock and puts a lock
/// surface on every output, in a thread.
pub fn spawn(path: &Path) -> Locker {
    let stream = UnixStream::connect(path).expect("wayland socket");
    let (tx, rx) = channel();
    let status = Arc::new(Mutex::new(Status::default()));
    let shared = status.clone();
    std::thread::spawn(move || run(stream, &rx, shared));
    Locker { tx, status }
}

fn run(stream: UnixStream, rx: &Receiver<Cmd>, status: Arc<Mutex<Status>>) {
    let conn = Connection::from_socket(stream).expect("connection");
    let (globals, mut queue) = registry_queue_init::<State>(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let manager: ExtSessionLockManagerV1 = globals.bind(&qh, 1..=1, ()).expect("lock manager");
    let mut state = State {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        pool: SlotPool::new(4096, &shm).expect("shm pool"),
        shm,
        status: status.clone(),
    };
    // Learn the outputs first.
    if queue.roundtrip(&mut state).is_err() {
        return;
    }
    let lock = manager.lock(&qh, ());
    let mut surfaces = Vec::new();
    for output in state.outputs.outputs() {
        let surface = compositor.create_surface(&qh);
        let lock_surface = lock.get_lock_surface(&surface, &output, &qh, surface.clone());
        surfaces.push((surface, lock_surface));
    }
    loop {
        if queue.roundtrip(&mut state).is_err() {
            status.lock().unwrap().error = true;
            return;
        }
        match rx.try_recv() {
            Ok(Cmd::Unlock) => lock.unlock_and_destroy(),
            Ok(Cmd::Die) | Err(TryRecvError::Disconnected) => return,
            Err(TryRecvError::Empty) => {}
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl Dispatch<ExtSessionLockManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ExtSessionLockManagerV1,
        _: <ExtSessionLockManagerV1 as smithay_client_toolkit::reexports::client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtSessionLockV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut s = state.status.lock().unwrap();
        match event {
            ext_session_lock_v1::Event::Locked => s.locked = true,
            ext_session_lock_v1::Event::Finished => s.finished = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, wl_surface::WlSurface> for State {
    fn event(
        state: &mut Self,
        lock_surface: &ExtSessionLockSurfaceV1,
        event: ext_session_lock_surface_v1::Event,
        surface: &wl_surface::WlSurface,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_session_lock_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            lock_surface.ack_configure(serial);
            let (w, h) = (width.max(1) as i32, height.max(1) as i32);
            let (buffer, canvas) = state
                .pool
                .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
                .expect("buffer");
            for px in canvas.chunks_exact_mut(4) {
                px.copy_from_slice(&0xff_10_10_10u32.to_le_bytes());
            }
            buffer.attach_to(surface).expect("attach");
            surface.damage_buffer(0, 0, w, h);
            surface.commit();
        }
    }
}

impl smithay_client_toolkit::compositor::CompositorHandler for State {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

smithay_client_toolkit::delegate_compositor!(State);
delegate_output!(State);
delegate_shm!(State);
delegate_registry!(State);
