//! The files outside `$HOME` that `ri3` needs, and making `ri3` the
//! user's session. See `spec/tool.md`, "System files" and "init".

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::ctx::{Ctx, SystemMode};
use crate::error::{Result, ToolError};

/// The PAM service of the lock screen, as in the repository.
pub const PAM: &str = include_str!("../../ri3-lock/pam.d/ri3-lock");
/// The session file, with `Exec=ri3` to be replaced by the full path.
pub const DESKTOP: &str = include_str!("../data/ri3.desktop");
/// The portals for the `ri3` session.
pub const PORTALS: &str = include_str!("../data/ri3-portals.conf");

pub const SESSION_PATH: &str = "/usr/local/share/wayland-sessions/ri3.desktop";
/// Where a distribution package puts it.
pub const PACKAGE_SESSION_PATH: &str = "/usr/share/wayland-sessions/ri3.desktop";
pub const PAM_PATH: &str = "/etc/pam.d/ri3-lock";
/// Where the package and `ci/install.sh` put the portal config, in that
/// order. `xdg-desktop-portal` reads both.
pub const SYSTEM_PORTALS_PATHS: &[&str] = &[
    "/usr/share/xdg-desktop-portal/ri3-portals.conf",
    "/usr/local/share/xdg-desktop-portal/ri3-portals.conf",
];

const PROFILE_BEGIN: &str = "# >>> ri3-tool: start ri3 on TTY 1 >>>";
const PROFILE_END: &str = "# <<< ri3-tool <<<";
pub const PROFILE_LINE: &str =
    "[ \"$(tty)\" = /dev/tty1 ] && [ -z \"$WAYLAND_DISPLAY\" ] && exec ri3";

/// A file to install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemFile {
    pub path: &'static str,
    pub content: String,
}

/// How a system file is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileState {
    Missing,
    Same,
    Different(String),
}

/// The session file with `Exec` set to `ri3`'s full path.
pub fn desktop_file(ri3: &Path) -> String {
    DESKTOP
        .lines()
        .map(|l| {
            if l.starts_with("Exec=") {
                format!("Exec={}", ri3.display())
            } else {
                l.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// Whether a distribution package installed `ri3`: its session file
/// is there.
pub fn packaged(ctx: &Ctx) -> bool {
    ctx.env.sys(PACKAGE_SESSION_PATH).exists()
}

/// The Debian name of this machine's architecture.
pub fn deb_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "i386",
        other => other,
    }
}

/// The portal config a package or `ci/install.sh` installed, if any.
pub fn system_portals(ctx: &Ctx) -> Option<&'static str> {
    SYSTEM_PORTALS_PATHS
        .iter()
        .copied()
        .find(|p| ctx.env.sys(p).exists())
}

/// The session file to install; `None` when a package installed one.
/// Warns when `ri3` is under a home directory.
pub fn session_file(ctx: &Ctx) -> Result<Option<SystemFile>> {
    if ctx.env.sys(PACKAGE_SESSION_PATH).exists() {
        return Ok(None);
    }
    let ri3 = ctx.env.which("ri3").ok_or_else(|| {
        ToolError::new("`ri3` is not on $PATH, so the session file cannot name it")
            .hint("install ri3 first: the Debian package, or `ci/install.sh` from the source")
    })?;
    if ri3.starts_with("/home") || ri3.starts_with(&ctx.env.home) {
        ctx.ui.warn(format!(
            "ri3 is at {}, under a home directory: only this user can start the session. \
             `sudo install -m 0755 {} /usr/local/bin/` makes it work for everyone",
            ri3.display(),
            ri3.display()
        ));
    }
    Ok(Some(SystemFile {
        path: SESSION_PATH,
        content: desktop_file(&ri3),
    }))
}

/// The PAM file to install; `None` when a package installed it, so
/// `dpkg` keeps it as a conffile.
pub fn pam_needed(ctx: &Ctx) -> Option<SystemFile> {
    if packaged(ctx) && ctx.env.sys(PAM_PATH).exists() {
        return None;
    }
    Some(pam_file())
}

pub fn pam_file() -> SystemFile {
    SystemFile {
        path: PAM_PATH,
        content: PAM.to_owned(),
    }
}

pub fn state(ctx: &Ctx, f: &SystemFile) -> FileState {
    match std::fs::read_to_string(ctx.env.sys(f.path)) {
        Ok(old) if old == f.content => FileState::Same,
        Ok(old) => FileState::Different(old),
        Err(_) => FileState::Missing,
    }
}

/// A short diff of two texts: removed lines with `-`, added with `+`.
pub fn line_diff(old: &str, new: &str) -> String {
    let mut out = String::new();
    for l in old.lines().filter(|l| !new.lines().any(|n| n == *l)) {
        out.push_str(&format!("  - {l}\n"));
    }
    for l in new.lines().filter(|l| !old.lines().any(|o| o == *l)) {
        out.push_str(&format!("  + {l}\n"));
    }
    out
}

/// What `install` would do: `(file, replaces)`.
pub fn needed(ctx: &Ctx, files: &[SystemFile]) -> Vec<(SystemFile, bool)> {
    files
        .iter()
        .filter_map(|f| match state(ctx, f) {
            FileState::Same => None,
            FileState::Missing => Some((f.clone(), false)),
            FileState::Different(_) => Some((f.clone(), true)),
        })
        .collect()
}

/// Installs `files` with `sudo install`. A file that exists with other
/// content is shown as a diff and replaced only after its own question,
/// which `--yes` does not answer; the old one is kept as `<path>.bak`.
/// Returns whether all are in place.
pub fn install(ctx: &Ctx, files: &[SystemFile]) -> Result<bool> {
    let mut commands: Vec<Vec<String>> = Vec::new();
    // Staged where they stay when the commands are only printed.
    let stage = ctx.env.state_home.join("ri3/system");
    for (f, replaces) in needed(ctx, files) {
        if replaces {
            let old = std::fs::read_to_string(ctx.env.sys(f.path)).unwrap_or_default();
            ctx.ui.say(format!("{} exists with other content:", f.path));
            ctx.ui.say(line_diff(&old, &f.content).trim_end());
            if !ctx.ui.ask_strict(&format!(
                "Replace {}? The old one is kept as {}.bak.",
                f.path, f.path
            )) {
                ctx.ui.say(format!("Left {} as it is.", f.path));
                continue;
            }
            commands.push(vec![
                "cp".into(),
                "-p".into(),
                f.path.into(),
                format!("{}.bak", f.path),
            ]);
        }
        let name = Path::new(f.path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        std::fs::create_dir_all(&stage).map_err(|e| ToolError::io("create", &stage, &e))?;
        let t = stage.join(name);
        std::fs::write(&t, &f.content).map_err(|e| ToolError::io("write", &t, &e))?;
        commands.push(vec![
            "install".into(),
            "-D".into(),
            "-m".into(),
            "0644".into(),
            t.display().to_string(),
            f.path.into(),
        ]);
    }
    if commands.is_empty() {
        return Ok(true);
    }
    let done = run_as_root(ctx, &commands)?;
    if done {
        let _ = std::fs::remove_dir_all(&stage);
    }
    Ok(done)
}

/// Removes the system file `path` with `sudo rm`. Returns whether it is
/// gone.
pub fn remove(ctx: &Ctx, path: &str) -> Result<bool> {
    if !ctx.env.sys(path).exists() {
        return Ok(true);
    }
    run_as_root(ctx, &[vec!["rm".into(), "-f".into(), path.into()]])
}

/// Runs `commands` as root, through `sudo`, else `pkexec`; with neither,
/// or without a terminal, prints them. Shows them before they run. Their
/// output goes to the terminal.
pub fn run_as_root(ctx: &Ctx, commands: &[Vec<String>]) -> Result<bool> {
    let helper = ["sudo", "pkexec"]
        .into_iter()
        .find(|h| ctx.env.which(h).is_some());
    let shown: Vec<String> = commands
        .iter()
        .map(|c| format!("{} {}", helper.unwrap_or("sudo"), c.join(" ")))
        .collect();
    if ctx.env.system == SystemMode::Record {
        ctx.recorded.borrow_mut().extend(shown);
        return Ok(true);
    }
    if helper.is_none() || !ctx.ui.interactive {
        ctx.ui.say("Run these as root:");
        for s in &shown {
            ctx.ui.say(format!("  {s}"));
        }
        return Ok(false);
    }
    ctx.ui.say("Running:");
    for s in &shown {
        ctx.ui.say(format!("  {s}"));
    }
    for c in commands {
        let status = Command::new(helper.unwrap_or("sudo"))
            .args(c)
            .status()
            .map_err(|e| ToolError::new(format!("cannot run sudo: {e}")))?;
        if !status.success() {
            let code = status
                .code()
                .map_or_else(|| "a signal".to_owned(), |c| format!("exit code {c}"));
            return Err(
                ToolError::new(format!("`{}` failed with {code}", c.join(" ")))
                    .hint("run the commands above by hand"),
            );
        }
    }
    Ok(true)
}

/// The display manager running, by its unit's name; `None` without one.
pub fn display_manager(ctx: &Ctx) -> Option<String> {
    if ctx.env.system == SystemMode::Record {
        return None;
    }
    let mut c = Command::new("systemctl");
    c.args(["is-active", "--quiet", "display-manager.service"]);
    let active = crate::proc::run(&mut c, None, Duration::from_secs(5)).is_ok_and(|o| o.ok());
    if !active {
        return None;
    }
    let link = std::fs::read_link(ctx.env.sys("/etc/systemd/system/display-manager.service")).ok();
    Some(
        link.as_ref()
            .and_then(|l| l.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("display manager")
            .to_owned(),
    )
}

/// The user's session in AccountsService, if it can be read.
pub fn accounts_session() -> Option<String> {
    let user = user_path().ok()?;
    let conn = zbus::blocking::Connection::system().ok()?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.Accounts",
        user.as_str(),
        "org.freedesktop.Accounts.User",
    )
    .ok()?;
    proxy.get_property::<String>("Session").ok()
}

fn user_path() -> Result<zbus::zvariant::OwnedObjectPath> {
    let name = std::env::var("USER").map_err(|_| ToolError::new("$USER is not set"))?;
    let conn = zbus::blocking::Connection::system()
        .map_err(|e| ToolError::new(format!("the system bus: {e}")))?;
    let reply = conn
        .call_method(
            Some("org.freedesktop.Accounts"),
            "/org/freedesktop/Accounts",
            Some("org.freedesktop.Accounts"),
            "FindUserByName",
            &(name.as_str(),),
        )
        .map_err(|e| ToolError::new(format!("AccountsService: {e}")))?;
    reply
        .body()
        .deserialize()
        .map_err(|e| ToolError::new(format!("AccountsService: {e}")))
}

/// Sets `ri3` as the user's session through AccountsService.
fn set_session() -> Result<()> {
    let user = user_path()?;
    let conn = zbus::blocking::Connection::system()
        .map_err(|e| ToolError::new(format!("the system bus: {e}")))?;
    conn.call_method(
        Some("org.freedesktop.Accounts"),
        user.as_str(),
        Some("org.freedesktop.Accounts.User"),
        "SetSession",
        &("ri3",),
    )
    .map_err(|e| ToolError::new(format!("AccountsService SetSession: {e}")))?;
    Ok(())
}

pub fn profile_path(ctx: &Ctx) -> PathBuf {
    ctx.env.home.join(".profile")
}

/// Whether `~/.profile` starts `ri3` on TTY 1.
pub fn profile_has_start(ctx: &Ctx) -> bool {
    std::fs::read_to_string(profile_path(ctx)).is_ok_and(|t| t.contains(PROFILE_BEGIN))
}

/// Whether `ri3` is already the session.
pub fn activated(ctx: &Ctx) -> bool {
    if profile_has_start(ctx) {
        return true;
    }
    ctx.env.system == SystemMode::Real && accounts_session().as_deref() == Some("ri3")
}

/// Makes `ri3` the user's session. Says what it did or what to do.
pub fn activate(ctx: &Ctx) -> Result<()> {
    if activated(ctx) {
        ctx.ui.say("ri3 is already your session.");
        return Ok(());
    }
    if let Some(dm) = display_manager(ctx) {
        if dm.contains("gdm") || dm.contains("lightdm") {
            match set_session() {
                Ok(()) => ctx.ui.say(format!("Set ri3 as your session ({dm}).")),
                Err(e) => ctx.ui.warn(format!(
                    "{e}; pick ri3 once at the login screen, it is remembered"
                )),
            }
        } else {
            ctx.ui.say(format!(
                "{dm} remembers the last session: pick ri3 once at the login screen."
            ));
        }
        return Ok(());
    }
    if !ctx
        .ui
        .ask("No display manager runs. Start ri3 when you log in on TTY 1?")
    {
        ctx.ui.say(format!(
            "To start ri3 on TTY 1, add this line to ~/.profile:\n  {PROFILE_LINE}"
        ));
        return Ok(());
    }
    let path = profile_path(ctx);
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("{PROFILE_BEGIN}\n{PROFILE_LINE}\n{PROFILE_END}\n"));
    crate::files::write_file(&path, text.as_bytes(), false)?;
    ctx.ui.say("Added the start of ri3 on TTY 1 to ~/.profile.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_file_names_ri3() {
        let d = desktop_file(Path::new("/usr/local/bin/ri3"));
        assert!(d.contains("Exec=/usr/local/bin/ri3\n"));
        for key in [
            "Name=ri3",
            "Comment=Tiling Wayland compositor",
            "Type=Application",
            "DesktopNames=ri3",
        ] {
            assert!(d.contains(key), "{key}");
        }
    }

    #[test]
    fn the_pam_file_is_the_repository_s() {
        let repo = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ri3-lock/pam.d/ri3-lock"
        ))
        .unwrap();
        assert_eq!(PAM, repo);
        assert!(PAM.contains("auth include login"));
    }

    #[test]
    fn diffs_name_the_lines() {
        let d = line_diff("a\nb\n", "a\nc\n");
        assert_eq!(d, "  - b\n  + c\n");
    }
}
