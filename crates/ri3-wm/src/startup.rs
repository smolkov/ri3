//! `[[startup]]` programs: started once the session is ready, and the
//! first window of each one with a `workspace` or `floating` placed so.

use ri3_core::notice::Notice;
use ri3_core::startup::{Launch, MAX_DEPTH, parent_from_stat};
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::channel;
use smithay::reexports::wayland_server::Resource;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use tracing::{info, warn};

use crate::state::Ri3;

/// The variables passed to the systemd user session and D-Bus activation.
const SESSION_VARS: [&str; 4] = [
    "WAYLAND_DISPLAY",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    ri3_core::ipc::SOCKET_ENV,
];

/// Startup programs that cannot start reach the event loop as
/// `(command, reason)`, from the threads that wait for them.
pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (tx, rx) = channel::channel::<(String, String)>();
    handle
        .insert_source(rx, |event, (), state| {
            if let channel::Event::Msg((command, reason)) = event {
                state.notice(&Notice::startup_failed(&command, &reason));
            }
        })
        .map_err(|e| format!("startup channel: {e}"))?;
    state.startup_failures = Some(tx);
    Ok(())
}

/// Why `sh -c` could not start a program, from its exit status: 127 is
/// "not found", 126 "not executable".
pub fn failure_reason(code: Option<i32>) -> Option<&'static str> {
    match code {
        Some(127) => Some("command not found"),
        Some(126) => Some("not executable"),
        _ => None,
    }
}

impl Ri3 {
    /// Passes the session's environment to the systemd user session and
    /// D-Bus activation, so services started later (`gpg-agent`'s
    /// `pinentry`, the `gcr` password prompt, portals) find the display.
    /// Runs in a thread: a missing or hanging tool never blocks the
    /// session.
    pub fn export_session_env(&self) {
        let mut commands = Vec::new();
        for (prog, args) in [
            ("systemctl", &["--user", "import-environment"][..]),
            ("dbus-update-activation-environment", &["--systemd"][..]),
        ] {
            let mut c = std::process::Command::new(prog);
            c.args(args).args(SESSION_VARS);
            if self.xwayland.display.is_some() {
                c.arg("DISPLAY");
            }
            self.session_env(&mut c);
            commands.push((prog, c));
        }
        std::thread::spawn(move || {
            for (prog, mut c) in commands {
                match c.output() {
                    Ok(out) if out.status.success() => {
                        info!("session environment passed on with {prog}");
                    }
                    Ok(out) => warn!("{prog}: {}", String::from_utf8_lossy(&out.stderr).trim()),
                    Err(e) => warn!("{prog}: {e}"),
                }
            }
        });
    }

    /// Starts every enabled `[[startup]]` program.
    pub fn run_startup(&mut self) {
        let entries = self.config.startup.clone();
        for entry in entries {
            info!("startup: {}", entry.command);
            let launch = Launch {
                workspace: entry.workspace,
                floating: entry.floating,
            };
            if let Some(pid) = self.spawn_startup(&entry.command)
                && (launch.workspace.is_some() || launch.floating)
            {
                self.placements.add(pid, launch);
            }
        }
    }

    /// Starts a startup program; one that cannot start is reported as a
    /// notice. Returns its process id.
    fn spawn_startup(&mut self, cmd: &str) -> Option<u32> {
        match self.process(cmd).spawn() {
            Ok(mut child) => {
                let pid = child.id();
                let tx = self.startup_failures.clone();
                let command = cmd.to_owned();
                // The thread also reaps the child.
                std::thread::spawn(move || {
                    let code = child.wait().ok().and_then(|s| s.code());
                    if let (Some(reason), Some(tx)) = (failure_reason(code), tx) {
                        let _ = tx.send((command, reason.to_owned()));
                    }
                });
                Some(pid)
            }
            Err(e) => {
                self.notice(&Notice::startup_failed(cmd, &e.to_string()));
                None
            }
        }
    }

    /// Where a new window from `surface`'s client opens, if it belongs to
    /// a startup program waiting for its first window.
    pub fn startup_launch(&mut self, surface: &WlSurface) -> Option<Launch> {
        if self.placements.is_empty() {
            return None;
        }
        let client = self.display_handle.get_client(surface.id()).ok()?;
        let pid = client.get_credentials(&self.display_handle).ok()?.pid;
        let pid = u32::try_from(pid).ok()?;
        self.launch_for_pid(pid)
    }

    /// Where a new window of process `pid` opens, if it or a parent is a
    /// startup program waiting for its first window.
    pub fn launch_for_pid(&mut self, pid: u32) -> Option<Launch> {
        if self.placements.is_empty() {
            return None;
        }
        self.placements.take(lineage(pid))
    }
}

/// `pid`, its parent, its grandparent, … up to init, from `/proc`.
fn lineage(pid: u32) -> Vec<u32> {
    let mut out = vec![pid];
    let mut cur = pid;
    while out.len() < MAX_DEPTH {
        let Some(parent) = std::fs::read_to_string(format!("/proc/{cur}/stat"))
            .ok()
            .and_then(|s| parent_from_stat(&s))
        else {
            break;
        };
        if parent <= 1 {
            break;
        }
        out.push(parent);
        cur = parent;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn sh_exit_codes_that_mean_it_cannot_start() {
        use super::failure_reason;
        assert_eq!(failure_reason(Some(127)), Some("command not found"));
        assert_eq!(failure_reason(Some(126)), Some("not executable"));
        assert_eq!(failure_reason(Some(1)), None);
        assert_eq!(failure_reason(None), None);
    }

    #[test]
    fn lineage_reaches_this_test_process_parent() {
        let me = std::process::id();
        let l = super::lineage(me);
        assert_eq!(l[0], me);
        assert_eq!(
            l.get(1).copied(),
            Some(std::os::unix::process::parent_id()).filter(|&p| p > 1)
        );
    }
}
