//! The application runner (RFC 0004): `runner` starts `ri3-run`, and
//! stops it while it runs, so the same key opens and closes it.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::channel::{self, Channel, Sender};
use smithay::reexports::rustix::process::{Pid, Signal, kill_process_group};
use tracing::{info, warn};

use crate::state::Ri3;

const PROGRAM: &str = "ri3-run";

/// Whether `ri3-run` runs, and which start it is. No I/O, so the toggle
/// is tested on its own.
#[derive(Debug, Default)]
pub struct Toggle {
    /// The start that runs and its process id.
    running: Option<(u64, u32)>,
    starts: u64,
}

/// What `runner` does now.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    /// Stop the process with this id.
    Stop(u32),
}

impl Toggle {
    pub fn toggle(&mut self) -> Action {
        match self.running.take() {
            Some((_, pid)) => Action::Stop(pid),
            None => Action::Start,
        }
    }

    /// A start went well; returns its number, for [`Toggle::exited`].
    pub fn started(&mut self, pid: u32) -> u64 {
        self.starts += 1;
        self.running = Some((self.starts, pid));
        self.starts
    }

    /// Start `run` ended. An earlier start that was stopped is ignored.
    pub fn exited(&mut self, run: u64) {
        if self.running.is_some_and(|(r, _)| r == run) {
            self.running = None;
        }
    }

    pub fn stop(&mut self) -> Option<u32> {
        self.running.take().map(|(_, pid)| pid)
    }
}

#[derive(Default)]
pub struct RunnerProcess {
    toggle: Toggle,
    /// Where the threads waiting for `ri3-run` report its exit.
    exits: Option<Sender<u64>>,
}

impl Drop for RunnerProcess {
    fn drop(&mut self) {
        if let Some(pid) = self.toggle.stop() {
            terminate(pid);
        }
    }
}

/// SIGTERM to the runner's process group.
fn terminate(pid: u32) {
    let pid = i32::try_from(pid).ok().and_then(Pid::from_raw);
    if let Some(pid) = pid
        && let Err(e) = kill_process_group(pid, Signal::TERM)
    {
        warn!("stop {PROGRAM}: {e}");
    }
}

/// Sets up the channel that reports the runner's exits.
pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (tx, rx): (Sender<u64>, Channel<u64>) = channel::channel();
    handle
        .insert_source(rx, |event, (), state| {
            if let channel::Event::Msg(run) = event {
                state.runner.toggle.exited(run);
            }
        })
        .map_err(|e| format!("runner exits: {e}"))?;
    state.runner.exits = Some(tx);
    Ok(())
}

/// `ri3-run` next to the `ri3` binary, else in `PATH`.
pub(crate) fn find(program: &str) -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(program)));
    let path = std::env::var_os("PATH").unwrap_or_default();
    beside
        .into_iter()
        .chain(std::env::split_paths(&path).map(|d| d.join(program)))
        .find(|p| is_executable(p))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

impl Ri3 {
    /// `runner`: starts `ri3-run`, or stops it.
    pub fn toggle_runner(&mut self) -> Result<(), String> {
        match self.runner.toggle.toggle() {
            Action::Stop(pid) => {
                info!("stopping {PROGRAM}");
                terminate(pid);
                Ok(())
            }
            Action::Start => {
                let fail = |why: String| format!("`runner`: cannot start {PROGRAM}: {why}");
                let path = find(PROGRAM).ok_or_else(|| fail("not found".into()))?;
                let mut process = Process::new(&path);
                self.session_env(&mut process);
                // A process group of its own, like the bar.
                let mut child = process
                    .process_group(0)
                    .spawn()
                    .map_err(|e| fail(e.to_string()))?;
                info!("runner: {}", path.display());
                let run = self.runner.toggle.started(child.id());
                let tx = self.runner.exits.clone();
                std::thread::spawn(move || {
                    let _ = child.wait();
                    if let Some(tx) = tx {
                        let _ = tx.send(run);
                    }
                });
                Ok(())
            }
        }
    }

    /// Stops the runner, at exit.
    pub fn stop_runner(&mut self) {
        if let Some(pid) = self.runner.toggle.stop() {
            terminate(pid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_command_opens_and_closes() {
        let mut t = Toggle::default();
        assert_eq!(t.toggle(), Action::Start);
        let first = t.started(10);
        assert_eq!(t.toggle(), Action::Stop(10));
        // Stopped: the next `runner` starts it again.
        assert_eq!(t.toggle(), Action::Start);
        let second = t.started(11);
        // The first one's exit comes late and changes nothing.
        t.exited(first);
        assert_eq!(t.toggle(), Action::Stop(11));
        // A runner that exits by itself (Escape, a start) is gone.
        t.exited(second);
        assert_eq!(t.toggle(), Action::Start);
        let third = t.started(12);
        t.exited(third);
        assert_eq!(t.toggle(), Action::Start);
        assert_eq!(t.stop(), None);
    }

    #[test]
    fn found_beside_ri3_or_in_path() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_str().unwrap();
        assert_eq!(find(name), Some(exe.clone()));
        assert_eq!(find("ri3-run-nowhere-4b7e"), None);
        assert!(find("sh").is_some());
    }
}
