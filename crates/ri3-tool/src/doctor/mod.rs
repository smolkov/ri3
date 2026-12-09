//! `doctor`: check the installation and the user's setup, say what is
//! wrong in plain words, and repair what can be repaired safely.
//! See `spec/tool.md`, "doctor".

mod backup;
mod config;
mod install;
mod session;

use crate::cli::DoctorArgs;
use crate::ctx::{Color, Ctx};
use crate::error::{EXIT_FOUND, Result, ToolError};

/// The checks, in the order they run.
pub const NAMES: &[&str] = &[
    "config",
    "themes",
    "bindings",
    "programs",
    "startup",
    "session",
    "pam",
    "runtime",
    "socket",
    "session-env",
    "portals",
    "xwayland",
    "gpu",
    "services",
    "backup",
    "packages",
];

/// What a check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Ok,
    Warn,
    Fail,
    /// Its ground is missing, such as `socket` without `runtime`.
    Skip,
}

impl Outcome {
    fn word(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Fail => "fail",
            Self::Skip => "skip",
        }
    }
}

/// A repair `ri3-tool` can make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repair {
    /// Restore the config from this backup.
    RestoreConfig(String),
    InstallSession,
    /// Remove `/usr/local`'s session file next to the package's.
    RemoveLocalSession,
    InstallPam,
    RemoveSocket(std::path::PathBuf),
    ImportEnvironment,
    WritePortals,
    Push,
    InstallPackages,
    /// Move `[backup]` from the config to `backup.toml`.
    MoveBackup,
}

/// How to fix what a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fix {
    None,
    /// For the user to do.
    Manual(String),
    /// What `--fix` does, described.
    Auto(String, Repair),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub name: &'static str,
    pub outcome: Outcome,
    pub message: String,
    pub fix: Fix,
}

impl Check {
    pub fn ok(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            name,
            outcome: Outcome::Ok,
            message: message.into(),
            fix: Fix::None,
        }
    }

    pub fn warn(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            outcome: Outcome::Warn,
            ..Self::ok(name, message)
        }
    }

    pub fn fail(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            outcome: Outcome::Fail,
            ..Self::ok(name, message)
        }
    }

    pub fn skip(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            outcome: Outcome::Skip,
            ..Self::ok(name, message)
        }
    }

    pub fn manual(mut self, text: impl Into<String>) -> Self {
        self.fix = Fix::Manual(text.into());
        self
    }

    pub fn auto(mut self, text: impl Into<String>, repair: Repair) -> Self {
        self.fix = Fix::Auto(text.into(), repair);
        self
    }

    fn fix_text(&self) -> Option<&str> {
        match &self.fix {
            Fix::None => None,
            Fix::Manual(t) | Fix::Auto(t, _) => Some(t),
        }
    }

    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "result": self.outcome,
            "message": self.message,
            "fix": self.fix_text(),
        })
    }
}

/// Runs one check. `earlier` holds the results so far, for checks that
/// need another's ground.
pub fn check(ctx: &Ctx, name: &str, earlier: &[Check]) -> Check {
    let failed = |n: &str| {
        earlier
            .iter()
            .any(|c| c.name == n && c.outcome == Outcome::Fail)
    };
    match name {
        "config" => config::config(ctx),
        "themes" => config::themes(ctx),
        "bindings" => config::bindings(ctx),
        "programs" => install::programs(ctx),
        "startup" => config::startup(ctx),
        "session" => install::session(ctx),
        "pam" => install::pam(ctx),
        "runtime" => session::runtime(ctx),
        "socket" if failed("runtime") => Check::skip("socket", "no runtime directory"),
        "socket" => session::socket(ctx),
        "session-env" => session::session_env(ctx),
        "portals" => install::portals(ctx),
        "xwayland" => install::xwayland(ctx),
        "gpu" => session::gpu(ctx),
        "services" => session::services(ctx),
        "backup" => backup::backup(ctx),
        "packages" => packages(ctx),
        _ => Check::skip("unknown", format!("no check named `{name}`")),
    }
}

/// Every check, quietly; for `init`.
pub fn run_all(ctx: &Ctx) -> Vec<Check> {
    let mut out: Vec<Check> = Vec::new();
    for name in NAMES {
        let c = check(ctx, name, &out);
        out.push(c);
    }
    out
}

/// `14 ok, 1 warn (services: BlueZ not running)`.
pub fn summary(ctx: &Ctx) -> String {
    summarize(&run_all(ctx))
}

pub fn summarize(checks: &[Check]) -> String {
    let count = |o: Outcome| checks.iter().filter(|c| c.outcome == o).count();
    let mut parts = vec![format!("{} ok", count(Outcome::Ok))];
    for o in [Outcome::Warn, Outcome::Fail] {
        let n = count(o);
        if n > 0 {
            let names: Vec<String> = checks
                .iter()
                .filter(|c| c.outcome == o)
                .map(|c| format!("{}: {}", c.name, c.message))
                .collect();
            parts.push(format!("{n} {} ({})", o.word(), names.join("; ")));
        }
    }
    let skipped = count(Outcome::Skip);
    if skipped > 0 {
        parts.push(format!("{skipped} skipped"));
    }
    parts.join(", ")
}

fn print(ctx: &Ctx, c: &Check) {
    let color = match c.outcome {
        Outcome::Ok => Color::Green,
        Outcome::Warn => Color::Yellow,
        Outcome::Fail => Color::Red,
        Outcome::Skip => Color::Cyan,
    };
    let word = ctx.ui.paint(&format!("{:<4}", c.outcome.word()), color);
    ctx.ui.say(format!("{word} {:<12} {}", c.name, c.message));
    if c.outcome != Outcome::Ok
        && let Some(f) = c.fix_text()
    {
        for line in f.lines() {
            ctx.ui.say(format!("                  {line}"));
        }
    }
}

/// Makes a repair. Returns whether a file `ri3` reads changed.
fn repair(ctx: &Ctx, r: &Repair) -> Result<bool> {
    match r {
        Repair::RestoreConfig(rev) => config::restore_config(ctx, rev).map(|()| true),
        Repair::MoveBackup => crate::backup_file::move_section(ctx).map(|m| {
            if m != crate::backup_file::Moved::Nothing {
                ctx.ui.say(format!(
                    "moved [backup] from {} to {}",
                    ctx.env.tilde(&ctx.env.config_path()),
                    ctx.env.tilde(&ctx.env.backup_path())
                ));
            }
            true
        }),
        Repair::InstallSession => {
            let f = crate::system::session_file(ctx)?
                .ok_or_else(|| ToolError::new("a package installed the session file"))?;
            crate::system::install(ctx, &[f]).map(|_| false)
        }
        Repair::RemoveLocalSession => {
            crate::system::remove(ctx, crate::system::SESSION_PATH).map(|_| false)
        }
        Repair::InstallPam => {
            crate::system::install(ctx, &[crate::system::pam_file()]).map(|_| false)
        }
        Repair::RemoveSocket(p) => std::fs::remove_file(p)
            .map(|()| false)
            .map_err(|e| ToolError::io("remove", p, &e)),
        Repair::ImportEnvironment => session::import_environment(ctx).map(|()| false),
        Repair::WritePortals => {
            let p = ctx
                .env
                .config_home
                .join("xdg-desktop-portal/ri3-portals.conf");
            crate::files::write_file(&p, crate::system::PORTALS.as_bytes(), false).map(|()| false)
        }
        Repair::Push => backup::push(ctx).map(|()| false),
        Repair::InstallPackages => {
            let listed = crate::commands::backup_settings(ctx)?.packages.debian;
            crate::packages::install_missing(ctx, &listed, false).map(|_| false)
        }
    }
}

/// The `packages` check: every listed package is installed here.
fn packages(ctx: &Ctx) -> Check {
    let listed = match crate::commands::backup_settings(ctx) {
        Ok(s) => s.packages.debian,
        Err(e) => {
            return Check::fail("packages", e.message.clone())
                .manual(e.hint.clone().unwrap_or_default());
        }
    };
    if listed.is_empty() {
        return Check::ok("packages", "no packages listed");
    }
    let Some(deb) = crate::packages::debian(&ctx.env) else {
        return Check::skip("packages", "only Debian is supported");
    };
    let missing = deb.missing(&listed);
    if missing.is_empty() {
        return Check::ok(
            "packages",
            format!("the {} listed package(s) are installed", listed.len()),
        );
    }
    Check::warn(
        "packages",
        format!("listed, not installed here: {}", missing.join(", ")),
    )
    .auto(
        format!(
            "install them: sudo apt-get install -- {}",
            missing.join(" ")
        ),
        Repair::InstallPackages,
    )
}

pub fn run(ctx: &Ctx, args: &DoctorArgs) -> Result<u8> {
    if args.list {
        for n in NAMES {
            ctx.ui.print(n);
        }
        return Ok(0);
    }
    let wanted: Vec<&str> = if args.checks.is_empty() {
        NAMES.to_vec()
    } else {
        // In the order of the table, whatever the order typed.
        NAMES
            .iter()
            .copied()
            .filter(|n| args.checks.iter().any(|c| c == n))
            .collect()
    };
    let mut results: Vec<Check> = Vec::new();
    let mut reload = false;
    for name in wanted {
        let mut c = check(ctx, name, &results);
        print(ctx, &c);
        if args.fix
            && c.outcome != Outcome::Ok
            && let Fix::Auto(text, r) = &c.fix
        {
            if ctx.ui.dry_run {
                ctx.ui.say(format!("                  would: {text}"));
            } else if ctx.ui.ask(&format!("Repair {}: {text}?", c.name)) {
                match repair(ctx, r) {
                    Ok(changed) => {
                        reload |= changed;
                        c = check(ctx, name, &results);
                        ctx.ui.say("  after the repair:");
                        print(ctx, &c);
                    }
                    Err(e) => ctx.ui.warn(format!("the repair failed: {e}")),
                }
            }
        }
        results.push(c);
    }
    if reload {
        crate::commands::check_and_reload(ctx);
    }
    if ctx.ui.json {
        let list: Vec<serde_json::Value> = results.iter().map(Check::json).collect();
        ctx.ui
            .print(&serde_json::to_string_pretty(&list).unwrap_or_default());
    } else {
        ctx.ui.say(summarize(&results));
    }
    let failed = results.iter().any(|c| c.outcome == Outcome::Fail);
    Ok(if failed { EXIT_FOUND } else { 0 })
}
