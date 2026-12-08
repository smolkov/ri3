//! The checks of what is installed: `programs`, `session`, `pam`,
//! `portals`, `xwayland`.

use std::time::Duration;

use super::{Check, Repair};
use crate::ctx::Ctx;
use crate::system;

/// `ri3`'s programs.
pub const PROGRAMS: &[&str] = &[
    "ri3",
    "ri3msg",
    "ri3-status",
    "ri3-run",
    "ri3-lock",
    "ri3-settings",
];

/// The version a program prints with `--version`.
fn version(path: &std::path::Path) -> Option<String> {
    let mut c = std::process::Command::new(path);
    c.arg("--version");
    let out = crate::proc::run(&mut c, None, Duration::from_secs(3)).ok()?;
    out.stdout().split_whitespace().last().map(str::to_owned)
}

/// How to install all programs at one version: the `.deb` when a
/// package installed `ri3`, else `ci/install.sh`.
fn install_hint(ctx: &Ctx, version: &str) -> String {
    if system::packaged(ctx) {
        format!(
            "install the package of the release: `sudo apt install ./ri3_{version}-1_{}.deb`",
            system::deb_arch()
        )
    } else {
        "install them together from the ri3 source: `ci/install.sh`".to_owned()
    }
}

pub fn programs(ctx: &Ctx) -> Check {
    let ours = env!("CARGO_PKG_VERSION");
    let mut missing = Vec::new();
    let mut other = Vec::new();
    for p in PROGRAMS {
        match ctx.env.which(p) {
            None => missing.push(*p),
            Some(path) => match version(&path) {
                Some(v) if v == ours => {}
                Some(v) => other.push(format!("{p} {v}")),
                None => other.push(format!("{p} (no version)")),
            },
        }
    }
    let install = install_hint(ctx, ours);
    if !missing.is_empty() {
        Check::fail("programs", format!("not on $PATH: {}", missing.join(", "))).manual(install)
    } else if !other.is_empty() {
        Check::warn(
            "programs",
            format!("not version {ours} like ri3-tool: {}", other.join(", ")),
        )
        .manual(install)
    } else {
        Check::ok("programs", format!("all installed, version {ours}"))
    }
}

pub fn session(ctx: &Ctx) -> Check {
    let package = ctx.env.sys(system::PACKAGE_SESSION_PATH).exists();
    let local = ctx.env.sys(system::SESSION_PATH).exists();
    if package && local {
        return Check::warn(
            "session",
            format!(
                "both {} and {}: the login screen lists ri3 twice",
                system::PACKAGE_SESSION_PATH,
                system::SESSION_PATH
            ),
        )
        .auto(
            format!("remove {} (sudo)", system::SESSION_PATH),
            Repair::RemoveLocalSession,
        );
    }
    for (p, there) in [
        (system::PACKAGE_SESSION_PATH, package),
        (system::SESSION_PATH, local),
    ] {
        if there {
            return Check::ok("session", format!("{p} lets display managers offer ri3"));
        }
    }
    Check::fail(
        "session",
        "no ri3.desktop, so display managers do not offer ri3",
    )
    .auto(
        format!("install {} (sudo)", system::SESSION_PATH),
        Repair::InstallSession,
    )
}

pub fn pam(ctx: &Ctx) -> Check {
    if ctx.env.sys(system::PAM_PATH).exists() {
        return Check::ok("pam", "the lock screen has its PAM service ri3-lock");
    }
    let fix = format!("install {} (sudo)", system::PAM_PATH);
    if ctx.env.sys("/etc/pam.d/login").exists() {
        return Check::ok("pam", "the lock screen uses the PAM service login")
            .auto(fix, Repair::InstallPam);
    }
    Check::fail(
        "pam",
        "neither the PAM service ri3-lock nor login: the lock screen cannot check passwords",
    )
    .auto(fix, Repair::InstallPam)
}

/// Portal backends that can share the screen under `ri3`, and the
/// others for file dialogs.
const SCREEN: &[&str] = &["wlr.portal"];
const DIALOGS: &[&str] = &["gtk.portal", "gnome.portal", "kde.portal"];

pub fn portals(ctx: &Ctx) -> Check {
    let dir = ctx.env.sys("/usr/share/xdg-desktop-portal/portals");
    let has = |names: &[&str]| names.iter().any(|n| dir.join(n).exists());
    let conf = ctx
        .env
        .config_home
        .join("xdg-desktop-portal/ri3-portals.conf");
    let mut missing = Vec::new();
    if !has(SCREEN) {
        missing.push("xdg-desktop-portal-wlr (screen sharing)");
    }
    if !has(DIALOGS) {
        missing.push("xdg-desktop-portal-gtk (file dialogs)");
    }
    if !conf.exists() && system::system_portals(ctx).is_none() {
        return Check::warn("portals", "no ri3-portals.conf picks the portals for ri3").auto(
            format!("write {}", ctx.env.tilde(&conf)),
            Repair::WritePortals,
        );
    }
    if missing.is_empty() {
        Check::ok("portals", "backends installed and picked")
    } else {
        Check::warn("portals", format!("not installed: {}", missing.join(", ")))
            .manual("install them with the package manager")
    }
}

pub fn xwayland(ctx: &Ctx) -> Check {
    if ctx.env.which("Xwayland").is_some() {
        Check::ok("xwayland", "installed, X11 programs run")
    } else {
        Check::warn(
            "xwayland",
            "Xwayland is not installed: X11 programs do not start",
        )
        .manual("install the package xwayland (Debian, Arch) or xorg-x11-server-Xwayland (Fedora)")
    }
}
