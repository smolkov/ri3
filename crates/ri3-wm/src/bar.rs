//! Running the status bar (RFC 0002): `ri3` starts the `[bar] command`
//! and starts it again when it exits. With `[bar] enabled = false` it
//! runs `ri3-status` without bars, for the quick panels and sound
//! commands (RFC 0003).

use std::process::ExitStatus;
use std::time::Instant;

use ri3_core::config::Bar;
use ri3_core::restart::Restarts;
use smithay::reexports::calloop::channel::{self, Channel, Sender};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{LoopHandle, RegistrationToken};
use std::os::unix::process::CommandExt;

use smithay::reexports::rustix::process::{Pid, Signal, kill_process_group};
use tracing::{error, info, warn};

use crate::state::Ri3;

/// A run of the bar ended: which start it was, and how.
type Exit = (u64, ExitStatus);

/// One run of the bar: which start it was, and its process.
#[derive(Clone, Copy, Debug)]
struct Running {
    run: u64,
    pid: u32,
}

#[derive(Default)]
pub struct BarProcess {
    handle: Option<LoopHandle<'static, Ri3>>,
    /// Where the threads waiting for the bar report its exit.
    exits: Option<Sender<Exit>>,
    running: Option<Running>,
    /// Counts starts, so the exit of a bar `ri3` stopped is not
    /// mistaken for a crash.
    runs: u64,
    restarts: Restarts,
    /// The timer that starts the bar again.
    retry: Option<RegistrationToken>,
}

impl BarProcess {
    fn cancel_retry(&mut self) {
        if let (Some(token), Some(handle)) = (self.retry.take(), &self.handle) {
            handle.remove(token);
        }
    }

    /// Stops the bar with SIGTERM; its exit is then ignored.
    fn stop(&mut self) {
        self.cancel_retry();
        if let Some(r) = self.running.take() {
            info!("stopping the bar");
            terminate(r.pid);
        }
    }
}

impl Drop for BarProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

/// SIGTERM to the bar's process group: the `sh -c` and what it started.
fn terminate(pid: u32) {
    let pid = i32::try_from(pid).ok().and_then(Pid::from_raw);
    if let Some(pid) = pid
        && let Err(e) = kill_process_group(pid, Signal::TERM)
    {
        warn!("stop the bar: {e}");
    }
}

/// Sets up the channel that reports the bar's exits.
pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (tx, rx): (Sender<Exit>, Channel<Exit>) = channel::channel();
    handle
        .insert_source(rx, |event, (), state| {
            if let channel::Event::Msg((run, status)) = event {
                state.bar_exited(run, status);
            }
        })
        .map_err(|e| format!("bar exits: {e}"))?;
    state.bar.handle = Some(handle.clone());
    state.bar.exits = Some(tx);
    Ok(())
}

/// The bar command, with a program found next to the `ri3` binary used
/// in place of a `PATH` lookup.
fn resolve(command: &str) -> String {
    let Some(program) = command.split_whitespace().next() else {
        return command.to_owned();
    };
    if program.contains('/') {
        return command.to_owned();
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(program)))
        .filter(|p| p.is_file());
    match beside {
        Some(path) => {
            let quoted = format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"));
            command.replacen(program, &quoted, 1)
        }
        None => command.to_owned(),
    }
}

/// The program `ri3` runs for `bar`: its `command`, or the built-in
/// `ri3-status` when the bar is off, which then shows no bars and serves
/// the quick panels.
fn bar_program(bar: &Bar) -> &str {
    if bar.enabled { &bar.command } else { BUILT_IN }
}

const BUILT_IN: &str = "ri3-status";

impl Ri3 {
    /// Starts the bar program if it is not running.
    pub fn start_bar(&mut self) {
        if self.bar.running.is_some() {
            return;
        }
        self.bar.cancel_retry();
        let command = resolve(bar_program(&self.config.bar));
        info!("bar: {command}");
        // A process group of its own, so stopping it reaches the bar
        // and not only the shell that started it.
        let child = match self.process(&command).process_group(0).spawn() {
            Ok(c) => c,
            Err(e) => {
                error!("bar `{command}`: {e}");
                return;
            }
        };
        self.bar.runs += 1;
        let run = self.bar.runs;
        self.bar.running = Some(Running {
            run,
            pid: child.id(),
        });
        self.bar.restarts.started(Instant::now());
        let tx = self.bar.exits.clone();
        let mut child = child;
        std::thread::spawn(move || {
            if let Ok(status) = child.wait()
                && let Some(tx) = tx
            {
                let _ = tx.send((run, status));
            }
        });
    }

    fn bar_exited(&mut self, run: u64, status: ExitStatus) {
        if self.bar.running.is_none_or(|r| r.run != run) {
            // A bar ri3 stopped itself.
            return;
        }
        self.bar.running = None;
        match self.bar.restarts.exited(Instant::now()) {
            None => error!("the bar exited ({status}) 5 times in a minute; not starting it again"),
            Some(wait) => {
                warn!("the bar exited ({status}); starting it again in {wait:?}");
                let Some(handle) = &self.bar.handle else {
                    return;
                };
                let token = handle.insert_source(Timer::from_duration(wait), |_, (), state| {
                    state.bar.retry = None;
                    state.start_bar();
                    TimeoutAction::Drop
                });
                match token {
                    Ok(t) => self.bar.retry = Some(t),
                    Err(e) => warn!("bar timer: {e}"),
                }
            }
        }
    }

    /// Applies a reloaded `[bar]`: a different program restarts it. Other
    /// changes, `enabled` among them, reach the running `ri3-status` as
    /// the `bar` event.
    pub fn bar_config_changed(&mut self, old: &Bar) {
        if bar_program(old) != bar_program(&self.config.bar) {
            self.bar.stop();
            self.bar.restarts.reset();
            self.start_bar();
        }
    }

    /// Stops the bar, at exit.
    pub fn stop_bar(&mut self) {
        self.bar.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_turned_off_runs_ri3_status_for_the_panels() {
        let mut bar = Bar::default();
        assert_eq!(bar_program(&bar), "ri3-status");
        bar.command = "waybar".into();
        assert_eq!(bar_program(&bar), "waybar");
        bar.enabled = false;
        assert_eq!(bar_program(&bar), "ri3-status");
    }

    #[test]
    fn programs_beside_ri3_win_over_path() {
        // The test binary's directory has no `ri3-status-nowhere`.
        assert_eq!(resolve("ri3-status-nowhere --x"), "ri3-status-nowhere --x");
        assert_eq!(resolve("/opt/bar --x"), "/opt/bar --x");
        assert_eq!(resolve(""), "");
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_str().unwrap();
        let resolved = resolve(&format!("{name} --flag"));
        assert!(resolved.starts_with('\''), "{resolved}");
        assert!(resolved.ends_with("' --flag"), "{resolved}");
    }
}
