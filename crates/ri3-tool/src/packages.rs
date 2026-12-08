//! Packages in the backup: the names in `[backup.packages]`, what this
//! machine has installed, and installing the missing ones with `apt`.
//! Debian and its derivatives only. See `spec/tool.md`, "Packages".

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use ri3_core::config::Backup;

use crate::ctx::{Ctx, Env};
use crate::error::Result;

/// The package system of this RFC, as written in the config.
pub const SYSTEM: &str = "debian";

/// Said once where a package step is skipped.
pub const UNSUPPORTED: &str = "packages: only Debian is supported, skipped";

const QUERY_TIMEOUT: Duration = Duration::from_secs(20);

/// A Debian machine: its package tools.
#[derive(Clone, Debug)]
pub struct Debian {
    dpkg_query: PathBuf,
    apt_cache: Option<PathBuf>,
}

/// Whether `/etc/os-release` names Debian, or a system based on it
/// (`debian` in `ID_LIKE`, as Ubuntu has).
pub fn is_debian_like(os_release: &str) -> bool {
    let value = |key: &str| {
        os_release.lines().find_map(|l| {
            let v = l.trim().strip_prefix(key)?.strip_prefix('=')?;
            Some(v.trim().trim_matches(['"', '\'']).to_owned())
        })
    };
    value("ID").as_deref() == Some("debian")
        || value("ID_LIKE").is_some_and(|v| v.split_whitespace().any(|w| w == "debian"))
}

/// This machine, when it is Debian-like with `dpkg-query` and `apt-get`
/// on `$PATH`.
pub fn debian(env: &Env) -> Option<Debian> {
    let text = std::fs::read_to_string(env.sys("/etc/os-release")).ok()?;
    if !is_debian_like(&text) {
        return None;
    }
    env.which("apt-get")?;
    Some(Debian {
        dpkg_query: env.which("dpkg-query")?,
        apt_cache: env.which("apt-cache"),
    })
}

/// `name` and its `:<arch>`, if it has one.
fn split_arch(name: &str) -> (&str, Option<&str>) {
    match name.split_once(':') {
        Some((n, a)) => (n, Some(a)),
        None => (name, None),
    }
}

impl Debian {
    /// Those of `names` installed here.
    pub fn installed(&self, names: &[String]) -> BTreeSet<String> {
        if names.is_empty() {
            return BTreeSet::new();
        }
        let mut c = Command::new(&self.dpkg_query);
        c.arg("-W")
            .arg("-f")
            .arg("${Package}\\t${Architecture}\\t${db:Status-Status}\\n")
            .args(names);
        // Exit code 1 only says some are unknown; the others are listed.
        let out = crate::proc::run(&mut c, None, QUERY_TIMEOUT)
            .map(|o| o.stdout())
            .unwrap_or_default();
        let rows: Vec<Vec<&str>> = out.lines().map(|l| l.split('\t').collect()).collect();
        names
            .iter()
            .filter(|n| {
                let (name, arch) = split_arch(n);
                rows.iter().any(|r| match r.as_slice() {
                    [p, a, status] => {
                        *p == name
                            && *status == "installed"
                            && arch.is_none_or(|want| want == *a || *a == "all")
                    }
                    _ => false,
                })
            })
            .cloned()
            .collect()
    }

    pub fn is_installed(&self, name: &str) -> bool {
        !self.installed(&[name.to_owned()]).is_empty()
    }

    /// Whether `apt` could install `name`: `apt-cache policy` has a
    /// candidate for it.
    pub fn has_candidate(&self, name: &str) -> bool {
        let Some(apt_cache) = &self.apt_cache else {
            return false;
        };
        let mut c = Command::new(apt_cache);
        c.args(["policy", name]);
        let Ok(out) = crate::proc::run(&mut c, None, QUERY_TIMEOUT) else {
            return false;
        };
        out.stdout().lines().any(|l| {
            l.trim()
                .strip_prefix("Candidate:")
                .is_some_and(|v| !v.trim().is_empty() && v.trim() != "(none)")
        })
    }

    /// Whether `apt` knows `name` here: installed, or it can install it.
    pub fn knows(&self, name: &str) -> bool {
        self.is_installed(name) || self.has_candidate(name)
    }

    /// The installed packages whose name starts with `prefix`, for
    /// completion.
    pub fn installed_names(&self, prefix: &str, timeout: Duration) -> Vec<String> {
        let mut c = Command::new(&self.dpkg_query);
        c.args(["-W", "-f", "${Package}\\t${db:Status-Status}\\n"]);
        let Ok(out) = crate::proc::run(&mut c, None, timeout) else {
            return Vec::new();
        };
        let mut names: Vec<String> = out
            .stdout()
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .filter(|(n, s)| *s == "installed" && n.starts_with(prefix))
            .map(|(n, _)| n.to_owned())
            .collect();
        names.dedup();
        names
    }

    /// The listed packages not installed here.
    pub fn missing(&self, listed: &[String]) -> Vec<String> {
        let have = self.installed(listed);
        listed
            .iter()
            .filter(|n| !have.contains(*n))
            .cloned()
            .collect()
    }
}

/// The `[backup]` settings with their warnings shown, for the commands
/// that use the package list.
pub fn settings(ctx: &Ctx) -> Backup {
    let path = ctx.env.config_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    match ri3_core::config::backup::parse_section_warnings(&text) {
        Ok((b, warnings)) => {
            for w in warnings {
                ctx.ui.warn(format!("{}: {w}", ctx.env.tilde(&path)));
            }
            b
        }
        Err(_) => crate::commands::backup_settings(ctx),
    }
}

/// The `apt-get` command that installs `names`.
pub fn install_command(names: &[String]) -> Vec<String> {
    let mut cmd = vec!["apt-get".to_owned(), "install".to_owned(), "--".to_owned()];
    cmd.extend(names.iter().cloned());
    cmd
}

/// Installs the listed packages missing here, as `restore --packages`
/// does: names apt does not know here are left out, then the exact
/// command is shown and, when `ask`, asked once. Returns whether nothing
/// is left to install.
pub fn install_missing(ctx: &Ctx, listed: &[String], ask: bool) -> Result<bool> {
    if listed.is_empty() {
        ctx.ui.say("packages: none listed.");
        return Ok(true);
    }
    let Some(deb) = debian(&ctx.env) else {
        ctx.ui.say(UNSUPPORTED);
        return Ok(true);
    };
    let missing = deb.missing(listed);
    if missing.is_empty() {
        ctx.ui.say(format!(
            "packages: the {} listed are installed.",
            listed.len()
        ));
        return Ok(true);
    }
    let (known, unknown): (Vec<String>, Vec<String>) =
        missing.into_iter().partition(|n| deb.has_candidate(n));
    if !unknown.is_empty() {
        ctx.ui.warn(format!(
            "not in this machine's apt sources, left out: {}\n  \
             add the source they come from, then `ri3-tool restore --packages`",
            unknown.join(" ")
        ));
    }
    if known.is_empty() {
        return Ok(false);
    }
    let cmd = install_command(&known);
    let s = if known.len() == 1 { "" } else { "s" };
    ctx.ui.say(format!(
        "Install {} package{s} with apt? {}",
        known.len(),
        known.join(" ")
    ));
    ctx.ui.say(format!("  sudo {}", cmd.join(" ")));
    if ctx.ui.dry_run {
        return Ok(false);
    }
    if ask && !ctx.ui.ask("Install them?") {
        ctx.ui
            .say("Installed nothing; `ri3-tool restore --packages` asks again.");
        return Ok(false);
    }
    let done = crate::system::run_as_root(ctx, &[cmd])?;
    if done {
        crate::commands::log_action(&ctx.env, &format!("packages: {}", known.join(" ")));
    }
    Ok(done && unknown.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debian_and_its_derivatives() {
        assert!(is_debian_like(
            "PRETTY_NAME=\"Debian GNU/Linux 13\"\nID=debian\n"
        ));
        assert!(is_debian_like("ID=ubuntu\nID_LIKE=debian\n"));
        assert!(is_debian_like("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"));
        assert!(!is_debian_like("ID=fedora\nID_LIKE=\"rhel centos\"\n"));
        assert!(!is_debian_like("ID=arch\n"));
        assert!(!is_debian_like("ID=debianish\n"));
    }

    #[test]
    fn the_install_command_ends_options() {
        assert_eq!(
            install_command(&["a".into(), "b".into()]),
            ["apt-get", "install", "--", "a", "b"]
        );
    }
}
