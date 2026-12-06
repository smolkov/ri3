//! `[[startup]]` programs: started once the session is ready, and the
//! first window of each one with a `workspace` placed there.

use ri3_core::startup::{MAX_DEPTH, parent_from_stat};
use smithay::reexports::wayland_server::Resource;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use tracing::info;

use crate::state::Ri3;

impl Ri3 {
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
