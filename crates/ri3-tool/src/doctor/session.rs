//! The checks of the running session: `runtime`, `socket`,
//! `session-env`, `gpu`, `services`.

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::time::Duration;

use super::{Check, Repair};
use crate::ctx::{Ctx, SystemMode};
use crate::error::{Result, ToolError};

pub fn runtime(ctx: &Ctx) -> Check {
    let Some(dir) = &ctx.env.runtime_dir else {
        return Check::fail("runtime", "$XDG_RUNTIME_DIR is not set")
            .manual("log in through a display manager or a TTY login, which start a logind session and set it");
    };
    let Ok(meta) = std::fs::metadata(dir) else {
        return Check::fail("runtime", format!("{} does not exist", dir.display()))
            .manual("the login creates it (pam_systemd); log out and in again");
    };
    if ctx.env.uid.is_some_and(|u| u != meta.uid()) {
        return Check::fail(
            "runtime",
            format!("{} belongs to another user", dir.display()),
        )
        .manual("log in as yourself; it must be your own runtime directory");
    }
    let mode = meta.permissions().mode() & 0o777;
    if mode != 0o700 {
        return Check::fail(
            "runtime",
            format!("{} has mode {mode:o}, not 700", dir.display()),
        )
        .manual(format!("chmod 700 {}", dir.display()));
    }
    Check::ok("runtime", format!("{} is yours, mode 700", dir.display()))
}

/// Whether a process named `ri3` runs.
fn ri3_running() -> bool {
    let Ok(rd) = std::fs::read_dir("/proc") else {
        return false;
    };
    rd.flatten()
        .any(|e| std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| c.trim() == "ri3"))
}

pub fn socket(ctx: &Ctx) -> Check {
    let path = ctx.env.socket.clone().or_else(|| {
        ctx.env
            .runtime_dir
            .as_ref()
            .map(|d| d.join("ri3").join(ri3_core::ipc::SOCKET_NAME))
    });
    let Some(path) = path else {
        return Check::skip("socket", "no runtime directory");
    };
    if !path.exists() {
        return Check::ok("socket", "no ri3 session runs");
    }
    if crate::ipc::answers(&path) {
        return Check::ok("socket", format!("ri3 answers on {}", path.display()));
    }
    if ctx.env.system == SystemMode::Real && ri3_running() {
        return Check::warn(
            "socket",
            format!("ri3 runs but does not answer on {}", path.display()),
        )
        .manual("it may be busy; if it hangs, end it from a TTY: `pkill -x ri3`");
    }
    Check::fail(
        "socket",
        format!("{} is left from a ri3 that ended", path.display()),
    )
    .auto("remove the stale socket", Repair::RemoveSocket(path))
}

/// The variables the session gives to systemd and D-Bus.
const SESSION_VARS: &[&str] = &[
    "WAYLAND_DISPLAY",
    "XDG_CURRENT_DESKTOP",
    ri3_core::ipc::SOCKET_ENV,
];

fn in_session() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|x| x == "ri3"))
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn session_env(ctx: &Ctx) -> Check {
    if ctx.env.system == SystemMode::Record || !in_session() {
        return Check::skip("session-env", "not inside a ri3 session");
    }
    let mut c = std::process::Command::new("systemctl");
    c.args(["--user", "show-environment"]);
    let Ok(out) = crate::proc::run(&mut c, None, Duration::from_secs(5)) else {
        return Check::skip("session-env", "no systemd user session");
    };
    if !out.ok() {
        return Check::skip("session-env", "no systemd user session");
    }
    let text = out.stdout();
    let missing: Vec<&str> = SESSION_VARS
        .iter()
        .copied()
        .filter(|v| {
            let mine = std::env::var(v).unwrap_or_default();
            !text.lines().any(|l| l == format!("{v}={mine}"))
        })
        .collect();
    if missing.is_empty() {
        Check::ok("session-env", "systemd and D-Bus services see the session")
    } else {
        Check::warn(
            "session-env",
            format!("the systemd user session lacks {}", missing.join(", ")),
        )
        .auto(
            "import them again into systemd and D-Bus",
            Repair::ImportEnvironment,
        )
    }
}

pub fn import_environment(ctx: &Ctx) -> Result<()> {
    if ctx.env.system == SystemMode::Record {
        ctx.recorded.borrow_mut().push(format!(
            "systemctl --user import-environment {}",
            SESSION_VARS.join(" ")
        ));
        return Ok(());
    }
    for prog in ["systemctl", "dbus-update-activation-environment"] {
        let mut c = std::process::Command::new(prog);
        if prog == "systemctl" {
            c.args(["--user", "import-environment"]);
        } else {
            c.arg("--systemd");
        }
        c.args(SESSION_VARS);
        let out = crate::proc::run(&mut c, None, Duration::from_secs(10))?;
        if !out.ok() {
            return Err(ToolError::new(format!("{prog} failed: {}", out.stderr())));
        }
    }
    Ok(())
}

pub fn gpu(ctx: &Ctx) -> Check {
    let dri = ctx.env.sys("/dev/dri");
    let Ok(rd) = std::fs::read_dir(&dri) else {
        return Check::fail("gpu", "no /dev/dri: no graphics driver is loaded")
            .manual("install the driver of the GPU (mesa); ri3 needs a DRM device");
    };
    let cards: Vec<_> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("card"))
        })
        .collect();
    if cards.is_empty() {
        return Check::fail("gpu", "no DRM card in /dev/dri")
            .manual("install the driver of the GPU (mesa)");
    }
    let opens = cards.iter().any(|c| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(c)
            .is_ok()
    });
    let seat =
        std::env::var_os("XDG_SEAT").is_some() || std::env::var_os("XDG_SESSION_ID").is_some();
    if opens || seat {
        Check::ok(
            "gpu",
            format!(
                "{} DRM device(s), opened {}; a UI drawing in software logs \"the GPU renderer failed\"",
                cards.len(),
                if opens {
                    "directly"
                } else {
                    "through the logind seat"
                }
            ),
        )
    } else {
        Check::warn("gpu", "no DRM device may be opened, and no logind seat")
            .manual("log in on a TTY (a logind session), or join the group video: `sudo usermod -aG video $USER`")
    }
}

fn has_owner(conn: &zbus::blocking::Connection, name: &str) -> bool {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "NameHasOwner",
        &(name,),
    )
    .ok()
    .and_then(|r| r.body().deserialize::<bool>().ok())
    .unwrap_or(false)
}

pub fn services(ctx: &Ctx) -> Check {
    if ctx.env.system == SystemMode::Record {
        return Check::skip("services", "not checked in tests");
    }
    let mut missing = Vec::new();
    match zbus::blocking::Connection::system() {
        Ok(conn) => {
            if !has_owner(&conn, "org.freedesktop.NetworkManager") {
                missing.push("NetworkManager not running (Wi-Fi page)");
            }
            if !has_owner(&conn, "org.bluez") {
                missing.push("BlueZ not running (Bluetooth page)");
            }
        }
        Err(_) => missing.push("no system D-Bus"),
    }
    let sound = ctx
        .env
        .runtime_dir
        .as_ref()
        .is_some_and(|d| d.join("pulse/native").exists() || d.join("pipewire-0").exists());
    if !sound {
        missing.push("no sound server (Sound page)");
    }
    if missing.is_empty() {
        Check::ok(
            "services",
            "NetworkManager, BlueZ and the sound server answer",
        )
    } else {
        Check::warn("services", missing.join(", "))
            .manual("start them (`systemctl enable --now bluetooth`), or ignore it if you do not need those pages")
    }
}
