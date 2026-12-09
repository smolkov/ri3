//! The settings window (RFC 0008): `settings [<page>]` starts
//! `ri3-settings`, or, while it runs, sends it the page and focuses it.

use std::os::unix::process::CommandExt;
use std::process::Command as Process;
use std::time::{Duration, Instant};

use ri3_core::command::{LayoutSwitch, SettingsPage};
use ri3_core::ipc::{Event, EventKind};
use smithay::input::keyboard::Layout;
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::channel::{self, Channel, Sender};
use smithay::reexports::wayland_server::Resource;
use tracing::{info, warn};

use crate::runner::find;
use crate::state::Ri3;

const PROGRAM: &str = "ri3-settings";

/// Which start of `ri3-settings` runs. No I/O, so it is tested on its own.
#[derive(Debug, Default)]
pub struct Instance {
    /// The start that runs and its process id.
    running: Option<(u64, u32)>,
    starts: u64,
}

impl Instance {
    pub const fn pid(&self) -> Option<u32> {
        match self.running {
            Some((_, pid)) => Some(pid),
            None => None,
        }
    }

    /// A start went well; returns its number, for [`Instance::exited`].
    pub fn started(&mut self, pid: u32) -> u64 {
        self.starts += 1;
        self.running = Some((self.starts, pid));
        self.starts
    }

    /// Start `run` ended; an older one is ignored.
    pub fn exited(&mut self, run: u64) {
        if self.running.is_some_and(|(r, _)| r == run) {
            self.running = None;
        }
    }
}

#[derive(Default)]
pub struct SettingsProcess {
    instance: Instance,
    exits: Option<Sender<u64>>,
    /// The device of the last `input` event and when it was sent.
    last_input: Option<(String, Instant)>,
}

/// The least time between two `input` events of the same device.
const INPUT_EVENT_GAP: Duration = Duration::from_millis(200);

/// Whether to send an `input` event for `name` now, given the last one.
fn input_event_due(last: Option<&(String, Instant)>, name: &str, now: Instant) -> bool {
    match last {
        Some((n, at)) => n != name || now.saturating_duration_since(*at) >= INPUT_EVENT_GAP,
        None => true,
    }
}

/// Sets up the channel that reports the window's exits.
pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (tx, rx): (Sender<u64>, Channel<u64>) = channel::channel();
    handle
        .insert_source(rx, |event, (), state| {
            if let channel::Event::Msg(run) = event {
                let current = state.settings.instance.pid().is_some();
                state.settings.instance.exited(run);
                if state.settings.instance.pid().is_none() {
                    state.recording_keys = false;
                }
                // A display change the window did not keep (it died, or
                // closed while asking): `reload` brings back the file.
                if current
                    && state.settings.instance.pid().is_none()
                    && !state.displays.overrides.is_empty()
                {
                    info!("settings closed with display changes not kept; reloading");
                    if let Err(e) = state.run_commands(&[ri3_core::command::Command::Reload]) {
                        warn!("settings: {e}");
                    }
                }
            }
        })
        .map_err(|e| format!("settings exits: {e}"))?;
    state.settings.exits = Some(tx);
    Ok(())
}

impl Ri3 {
    /// `settings [<page>]`.
    pub fn open_settings(&mut self, page: Option<SettingsPage>) -> Result<(), String> {
        if let Some(pid) = self.settings.instance.pid() {
            self.emit(&[Event::Settings {
                page: page.map(SettingsPage::name),
            }]);
            self.focus_client_window(pid);
            return Ok(());
        }
        let fail = |why: String| format!("`settings`: cannot start {PROGRAM}: {why}");
        let path = find(PROGRAM).ok_or_else(|| fail("not found".into()))?;
        let mut process = Process::new(&path);
        if let Some(p) = page {
            process.arg("--page").arg(p.name());
        }
        self.session_env(&mut process);
        let mut child = process
            .process_group(0)
            .spawn()
            .map_err(|e| fail(e.to_string()))?;
        info!("settings: {}", path.display());
        let run = self.settings.instance.started(child.id());
        let tx = self.settings.exits.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            if let Some(tx) = tx {
                let _ = tx.send(run);
            }
        });
        Ok(())
    }

    /// Reports that device `name` was used, for *Find a device*.
    pub fn input_used(&mut self, name: &str) {
        if !self.ipc.has_subscriber(EventKind::Input) {
            return;
        }
        let now = Instant::now();
        if input_event_due(self.settings.last_input.as_ref(), name, now) {
            self.settings.last_input = Some((name.to_owned(), now));
            self.emit(&[Event::Input {
                name: name.to_owned(),
            }]);
        }
    }

    /// `keyboard-layout <switch>`.
    pub fn switch_keyboard_layout(&mut self, switch: LayoutSwitch) -> Result<(), String> {
        let keyboard = self.seat.get_keyboard().ok_or("no keyboard")?;
        keyboard.with_xkb_state(self, |mut ctx| {
            let (count, active) = {
                let xkb = ctx
                    .xkb()
                    .lock()
                    .map_err(|_| "the keyboard state is not usable".to_owned())?;
                (xkb.layouts().count(), xkb.active_layout().0)
            };
            let count = u32::try_from(count).unwrap_or(1);
            if count == 0 {
                return Ok(());
            }
            let target = match switch {
                LayoutSwitch::Next => (active + 1) % count,
                LayoutSwitch::Prev => (active + count - 1) % count,
                LayoutSwitch::Index(n) if n < count => n,
                LayoutSwitch::Index(n) => {
                    return Err(format!(
                        "no keyboard layout {n}; `[keyboard] layout` has {count}, counted from 0"
                    ));
                }
            };
            ctx.set_layout(Layout(target));
            Ok(())
        })
    }

    /// Focuses the first window of the client with process id `pid`.
    fn focus_client_window(&mut self, pid: u32) {
        let found = self.windows.iter().find_map(|(id, w)| {
            if let Some(x) = w.x11_surface() {
                return (x.pid() == Some(pid)).then_some(*id);
            }
            let surface = w.toplevel()?.wl_surface().clone();
            let client = self.display_handle.get_client(surface.id()).ok()?;
            let creds = client.get_credentials(&self.display_handle).ok()?;
            (u32::try_from(creds.pid).ok() == Some(pid)).then_some(*id)
        });
        match found {
            Some(id) => {
                if let Err(e) = self.tree.focus_window(id) {
                    warn!("settings: focus: {e}");
                }
            }
            None => info!("settings: no window yet"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_instance_and_late_exits() {
        let mut i = Instance::default();
        assert_eq!(i.pid(), None);
        let first = i.started(10);
        assert_eq!(i.pid(), Some(10));
        i.exited(first);
        assert_eq!(i.pid(), None);
        let second = i.started(11);
        // An exit of an older start changes nothing.
        i.exited(first);
        assert_eq!(i.pid(), Some(11));
        i.exited(second);
        assert_eq!(i.pid(), None);
    }

    #[test]
    fn input_events_at_most_every_200_ms_per_device() {
        let t0 = Instant::now();
        let last = ("mouse".to_owned(), t0);
        assert!(input_event_due(None, "mouse", t0));
        assert!(!input_event_due(
            Some(&last),
            "mouse",
            t0 + Duration::from_millis(100)
        ));
        assert!(input_event_due(
            Some(&last),
            "keyboard",
            t0 + Duration::from_millis(100)
        ));
        assert!(input_event_due(Some(&last), "mouse", t0 + INPUT_EVENT_GAP));
    }
}
