//! `[[startup]]` programs: started once the session is ready, and the
//! first window of each one with a `workspace` placed there.

use ri3_core::startup::{MAX_DEPTH, parent_from_stat};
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
            if let (Some(pid), Some(ws)) = (self.spawn(&entry.command), entry.workspace) {
                self.placements.add(pid, ws);
            }
        }
    }

    /// The workspace for a new window from `surface`'s client, if it
    /// belongs to a startup program waiting for its first window.
    pub fn startup_workspace(&mut self, surface: &WlSurface) -> Option<u8> {
        if self.placements.is_empty() {
            return None;
        }
        let client = self.display_handle.get_client(surface.id()).ok()?;
        let pid = client.get_credentials(&self.display_handle).ok()?.pid;
        let pid = u32::try_from(pid).ok()?;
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
