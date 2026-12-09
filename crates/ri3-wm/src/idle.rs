//! Idle (RFC 0006): lock and turn the screens off after `[idle]` times
//! without input, unless a visible surface holds an idle inhibitor
//! (`zwp_idle_inhibit_v1`, as video players do). One timer, every second,
//! also looks after the session lock.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use ri3_core::idle::{IdleAction, IdleTimer};
use smithay::delegate_idle_inhibit;
use smithay::desktop::{WindowSurfaceType, layer_map_for_output};
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::wayland_server::Resource;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::wayland::compositor::get_parent;
use smithay::wayland::idle_inhibit::{IdleInhibitHandler, IdleInhibitManagerState};
use smithay::wayland::seat::WaylandFocus;
use tracing::{info, warn};

use crate::state::Ri3;

const TICK: Duration = Duration::from_secs(1);

pub struct Idle {
    pub timer: IdleTimer,
    /// Owns the `zwp_idle_inhibit_manager_v1` global.
    _manager: IdleInhibitManagerState,
    inhibitors: HashSet<WlSurface>,
    /// `[idle]` applies; not in `--nested`, where the input goes to the
    /// session around it.
    pub enabled: bool,
}

impl Idle {
    pub fn new(state_timer: IdleTimer, manager: IdleInhibitManagerState) -> Self {
        Self {
            timer: state_timer,
            _manager: manager,
            inhibitors: HashSet::new(),
            enabled: true,
        }
    }

    /// Input arrived. True if it only woke the screens, so it is dropped.
    pub fn input(&mut self, now: Instant) -> bool {
        self.timer.input(now) == Some(IdleAction::ScreensOn)
    }
}

impl IdleInhibitHandler for Ri3 {
    fn inhibit(&mut self, surface: WlSurface) {
        self.idle.inhibitors.insert(surface);
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.idle.inhibitors.remove(&surface);
    }
}

delegate_idle_inhibit!(Ri3);

pub fn init(handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    handle
        .insert_source(Timer::from_duration(TICK), |_, (), state| {
            let now = Instant::now();
            state.lock_tick(now);
            state.logind_tick(now);
            state.idle_tick(now);
            TimeoutAction::ToDuration(TICK)
        })
        .map_err(|e| format!("idle timer: {e}"))?;
    Ok(())
}

impl Ri3 {
    /// Input arrived: restarts the idle times. True if the input only
    /// turned the screens on and is dropped.
    pub fn idle_input(&mut self) -> bool {
        if self.idle.input(Instant::now()) {
            info!("screens on");
            self.backend.set_screens(true);
            return true;
        }
        false
    }

    fn idle_tick(&mut self, now: Instant) {
        self.idle.inhibitors.retain(|s| s.is_alive());
        let inhibited = self.idle.inhibitors.iter().any(|s| self.is_visible(s));
        self.idle.timer.set_inhibited(inhibited, now);
        if !self.idle.enabled {
            return;
        }
        for action in self.idle.timer.tick(now) {
            match action {
                IdleAction::Lock => {
                    info!("idle: locking");
                    if let Err(e) = self.lock_session() {
                        warn!("{e}");
                    }
                }
                IdleAction::ScreensOff => {
                    info!("idle: screens off");
                    self.cancel_screenshot();
                    self.backend.set_screens(false);
                }
                IdleAction::ScreensOn => self.backend.set_screens(true),
            }
        }
    }

    /// Whether `surface` (or the window or panel it belongs to) is shown.
    fn is_visible(&self, surface: &WlSurface) -> bool {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if self.lock.is_locked() {
            return false;
        }
        self.space
            .elements()
            .any(|w| w.wl_surface().is_some_and(|s| *s == root))
            || self.outputs.values().any(|o| {
                layer_map_for_output(o)
                    .layer_for_surface(&root, WindowSurfaceType::TOPLEVEL)
                    .is_some()
            })
    }
}
