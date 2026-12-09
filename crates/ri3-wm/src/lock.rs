//! The session lock (RFC 0006): `ext-session-lock-v1`, the `lock`
//! command, and starting the lock screen again when it dies.
//!
//! While a lock is held no window is drawn or gets input: each output
//! shows its lock surface, or the background until it has one. Only the
//! client that holds the lock can end it; if it dies, the session stays
//! locked and the `[lock] command` runs again.

use std::collections::HashMap;
use std::process::{Child, Command as Process, Stdio};
use std::time::{Duration, Instant};

use ri3_core::config::LOCK_PROGRAM;
use ri3_core::ipc::Event;
use ri3_core::restart::Restarts;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::surface::{
    WaylandSurfaceRenderElement, render_elements_from_surface_tree,
};
use smithay::backend::renderer::utils::with_renderer_surface_state;
use smithay::backend::renderer::{ImportAll, ImportMem, Renderer};
use smithay::desktop::utils::send_frames_surface_tree;
use smithay::output::Output;
use smithay::reexports::wayland_protocols::ext::session_lock::v1::server::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_surface_v1::ExtSessionLockSurfaceV1,
    ext_session_lock_v1::{self, ExtSessionLockV1},
};
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, delegate_dispatch,
    delegate_global_dispatch,
};
use smithay::utils::{Logical, Point};
use smithay::wayland::session_lock::{
    ExtLockSurfaceUserData, LockSurface, SessionLockHandler, SessionLockManagerGlobalData,
    SessionLockManagerState, SessionLockState, SessionLocker,
};
use tracing::{info, warn};

use crate::render::OutputElement;
use crate::state::Ri3;

/// How long a new lock waits for every output's lock surface before it
/// reports `locked` anyway.
const LOCK_WAIT: Duration = Duration::from_secs(1);

enum Phase {
    Unlocked,
    /// Hidden, but `locked` not sent yet: waiting for the lock surfaces.
    Locking {
        locker: SessionLocker,
        since: Instant,
    },
    Locked,
}

pub struct SessionLock {
    /// Owns the `ext_session_lock_manager_v1` global.
    pub manager: SessionLockManagerState,
    phase: Phase,
    /// The lock object that holds the lock; dead when its client died.
    holder: Option<ExtSessionLockV1>,
    /// Lock surfaces by output name.
    surfaces: HashMap<String, LockSurface>,
    /// The last `[lock] command` started, while it may still run.
    process: Option<Child>,
    restarts: Restarts,
    /// When to start the lock command again after the lock screen died.
    retry_at: Option<Instant>,
    gave_up: bool,
}

impl SessionLock {
    pub fn new(display: &DisplayHandle) -> Self {
        Self {
            manager: SessionLockManagerState::new::<Ri3, _>(display, |_| true),
            phase: Phase::Unlocked,
            holder: None,
            surfaces: HashMap::new(),
            process: None,
            restarts: Restarts::default(),
            retry_at: None,
            gave_up: false,
        }
    }

    /// Whether the session is hidden: locked, or locking.
    pub fn is_locked(&self) -> bool {
        !matches!(self.phase, Phase::Unlocked)
    }

    /// Whether a live client holds the lock.
    fn held(&self) -> bool {
        self.holder.as_ref().is_some_and(Resource::is_alive)
    }

    fn process_running(&mut self) -> bool {
        match &mut self.process {
            Some(child) => match child.try_wait() {
                Ok(None) => true,
                Ok(Some(_)) | Err(_) => {
                    self.process = None;
                    false
                }
            },
            None => false,
        }
    }

    pub fn surface(&self, output: &str) -> Option<&WlSurface> {
        self.surfaces
            .get(output)
            .filter(|s| s.alive())
            .map(LockSurface::wl_surface)
    }
}

impl SessionLockHandler for Ri3 {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.lock.manager
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        if self.lock.is_locked() && self.lock.held() {
            // Dropping the locker tells the client `finished`.
            info!("lock refused: the session is locked already");
            return;
        }
        self.cancel_screenshot();
        let was_locked = self.lock.is_locked();
        self.lock.holder = Some(confirmation.ext_session_lock().clone());
        self.lock.surfaces.clear();
        self.lock.phase = Phase::Locking {
            locker: confirmation,
            since: Instant::now(),
        };
        self.lock.retry_at = None;
        self.lock.gave_up = false;
        if was_locked {
            info!("a new lock screen took over the lock");
        } else {
            info!("session locked");
            self.emit(&[Event::lock(true)]);
        }
        self.relayout();
        self.check_locked(false);
    }

    fn unlock(&mut self) {
        // Only the holder gets here: see the `Dispatch` below.
        info!("session unlocked");
        self.lock.phase = Phase::Unlocked;
        self.lock.holder = None;
        self.lock.surfaces.clear();
        self.idle.input(Instant::now());
        self.emit(&[Event::lock(false)]);
        self.relayout();
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        // Surfaces of a refused lock are not shown.
        let holder_client = self.lock.holder.as_ref().and_then(Resource::client);
        if holder_client.is_none() || surface.wl_surface().client() != holder_client {
            return;
        }
        let Some(output) = Output::from_resource(&output) else {
            return;
        };
        let size = self
            .space
            .output_geometry(&output)
            .map(|g| g.size)
            .unwrap_or_default();
        surface.with_pending_state(|s| {
            s.size = Some((size.w.max(1) as u32, size.h.max(1) as u32).into());
        });
        surface.send_configure();
        self.lock.surfaces.insert(output.name(), surface);
        self.relayout();
    }
}

// The lock object's requests go through Smithay, except an unlock from
// anything but the lock that holds the session: Smithay would unlock for
// a refused lock too.
impl Dispatch<ExtSessionLockV1, SessionLockState> for Ri3 {
    fn request(
        state: &mut Self,
        client: &Client,
        resource: &ExtSessionLockV1,
        request: ext_session_lock_v1::Request,
        data: &SessionLockState,
        dh: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, ext_session_lock_v1::Request::UnlockAndDestroy)
            && (state.lock.holder.as_ref() != Some(resource)
                || !matches!(state.lock.phase, Phase::Locked))
        {
            warn!("unlock refused: that lock does not hold the session");
            resource.post_error(
                ext_session_lock_v1::Error::InvalidUnlock,
                "this lock does not hold the session",
            );
            return;
        }
        <SessionLockManagerState as Dispatch<ExtSessionLockV1, SessionLockState, Self>>::request(
            state, client, resource, request, data, dh, data_init,
        );
    }
}

delegate_global_dispatch!(Ri3: [ExtSessionLockManagerV1: SessionLockManagerGlobalData] => SessionLockManagerState);
delegate_dispatch!(Ri3: [ExtSessionLockManagerV1: ()] => SessionLockManagerState);
delegate_dispatch!(Ri3: [ExtSessionLockSurfaceV1: ExtLockSurfaceUserData] => SessionLockManagerState);

impl Ri3 {
    /// `lock`: starts the `[lock] command`, unless a live lock holds the
    /// session or a lock command is starting.
    pub fn lock_session(&mut self) -> Result<(), String> {
        if self.lock.is_locked() && self.lock.held() {
            return Ok(());
        }
        if self.lock.process_running() {
            return Ok(());
        }
        self.lock.retry_at = None;
        self.lock.gave_up = false;
        self.start_locker()
    }

    fn start_locker(&mut self) -> Result<(), String> {
        let command = self.config.lock.command.clone();
        let fail = |why: String| format!("`lock`: cannot start {command}: {why}");
        let mut process = if command == LOCK_PROGRAM {
            let path = crate::runner::find(LOCK_PROGRAM).ok_or_else(|| fail("not found".into()))?;
            let mut p = Process::new(path);
            self.session_env(&mut p);
            p
        } else {
            self.process(&command)
        };
        let child = process
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| fail(e.to_string()))?;
        info!("lock: {command}");
        self.lock.process = Some(child);
        self.lock.restarts.started(Instant::now());
        Ok(())
    }

    /// Whether the lock screen is up: `locked` sent, and its client alive.
    pub fn lock_is_up(&self) -> bool {
        matches!(self.lock.phase, Phase::Locked) && self.lock.held()
    }

    /// Handles a commit if `surface` is a lock surface; true if it was.
    pub fn lock_commit(&mut self, surface: &WlSurface) -> bool {
        if !self
            .lock
            .surfaces
            .values()
            .any(|s| s.wl_surface() == surface)
        {
            return false;
        }
        self.check_locked(false);
        self.backend.request_redraw();
        true
    }

    /// Sends `locked` once every output shows its lock surface, or when
    /// `timeout` (the wait is over).
    fn check_locked(&mut self, timeout: bool) {
        let Phase::Locking { since, .. } = &self.lock.phase else {
            return;
        };
        let ready = self.outputs.keys().all(|name| {
            self.lock.surface(name).is_some_and(|s| {
                with_renderer_surface_state(s, |st| st.buffer().is_some()).unwrap_or(false)
            })
        });
        if !ready && !(timeout && since.elapsed() >= LOCK_WAIT) {
            return;
        }
        if let Phase::Locking { locker, .. } =
            std::mem::replace(&mut self.lock.phase, Phase::Locked)
        {
            locker.lock();
            self.on_locked();
        }
    }

    /// Every second: finishes a slow lock, and starts the lock screen
    /// again when it died while the session is locked.
    pub fn lock_tick(&mut self, now: Instant) {
        self.check_locked(true);
        if !self.lock.is_locked() || self.lock.held() || self.lock.process_running() {
            return;
        }
        match self.lock.retry_at {
            Some(at) if now >= at => {
                self.lock.retry_at = None;
                if let Err(e) = self.start_locker() {
                    warn!("{e}");
                }
            }
            Some(_) => {}
            None if self.lock.gave_up => {}
            None => match self.lock.restarts.exited(now) {
                Some(wait) => {
                    warn!(
                        "the lock screen is gone; the session stays locked; \
                         starting it again in {}s",
                        wait.as_secs()
                    );
                    self.lock.retry_at = Some(now + wait);
                }
                None => {
                    warn!(
                        "the lock screen keeps failing; not starting it again. \
                         `ri3msg lock` from another console tries once more"
                    );
                    self.lock.gave_up = true;
                }
            },
        }
    }

    /// The surface that gets the keyboard while locked: the focused
    /// output's lock surface, else any.
    pub fn lock_keyboard_target(&self) -> Option<WlSurface> {
        let focused = self.tree.output_name(self.tree.focused_output());
        self.lock
            .surface(focused)
            .or_else(|| self.lock.surfaces.keys().find_map(|n| self.lock.surface(n)))
            .cloned()
    }

    /// The lock surface under `pos`, with its origin.
    pub fn lock_surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.space.output_under(pos).next()?;
        let origin = self.space.output_geometry(output)?.loc.to_f64();
        self.lock
            .surface(&output.name())
            .map(|s| (s.clone(), origin))
    }

    /// What an output shows while locked: its lock surface, if any.
    pub fn lock_elements<R>(&self, renderer: &mut R, output: &Output) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + 'static,
    {
        let Some(surface) = self.lock.surface(&output.name()) else {
            return Vec::new();
        };
        render_elements_from_surface_tree::<R, WaylandSurfaceRenderElement<R>>(
            renderer,
            surface,
            (0, 0),
            output.current_scale().fractional_scale(),
            1.0,
            Kind::Unspecified,
        )
        .into_iter()
        .map(OutputElement::Surface)
        .collect()
    }

    /// Frame callbacks for an output's lock surface.
    pub fn send_lock_frames(&self, output: &Output) {
        if let Some(surface) = self.lock.surface(&output.name()) {
            send_frames_surface_tree(
                surface,
                output,
                self.start_time.elapsed(),
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
        }
    }

    /// Tells a new output's size to its lock surface, if it has one.
    pub fn lock_output_resized(&mut self, output: &Output) {
        let Some(surface) = self.lock.surfaces.get(&output.name()) else {
            return;
        };
        let size = self
            .space
            .output_geometry(output)
            .map(|g| g.size)
            .unwrap_or_default();
        surface.with_pending_state(|s| {
            s.size = Some((size.w.max(1) as u32, size.h.max(1) as u32).into());
        });
        surface.send_configure();
    }
}
