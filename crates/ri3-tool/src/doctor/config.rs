//! The checks of the config: `config`, `themes`, `bindings`, `startup`.

use ri3_core::command::Command;
use ri3_core::config::Config;

use super::{Check, Repair};
use crate::commands::{backup_settings, check_config, repo_dir};
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::files;
use crate::repo::Repo;

/// The first word of a shell command, the program.
pub fn program(command: &str) -> Option<&str> {
    let mut words = command.split_whitespace();
    let mut w = words.next()?;
    // `env A=b prog`, `A=b prog`.
    while w == "env" || (w.contains('=') && !w.starts_with('=')) {
        w = words.next()?;
    }
    Some(w)
}

/// Whether a shell command's program is found. Builtins and shell
/// syntax pass.
fn found(ctx: &Ctx, command: &str) -> bool {
    let Some(p) = program(command) else {
        return true;
    };
    if command.contains(['|', ';', '&', '$', '`', '('])
        || ["sh", "bash", "exec", "cd", "["].contains(&p)
    {
        return true;
    }
    ctx.env.which(p).is_some()
}

pub fn config(ctx: &Ctx) -> Check {
    let path = ctx.env.config_path();
    if !path.exists() {
        return Check::warn(
            "config",
            format!(
                "no config at {}; ri3 uses the defaults",
                ctx.env.tilde(&path)
            ),
        )
        .manual("`ri3-tool init` writes one");
    }
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if ri3_core::config::backup::config_has_section(&text) {
        return Check::fail(
            "config",
            format!(
                "[backup] belongs in {} now; ri3-tool does not back up until it is moved",
                ctx.env.tilde(&ctx.env.backup_path())
            ),
        )
        .auto("move it there, with its comments", Repair::MoveBackup);
    }
    if let Some(h) = crate::backup_file::host_file_with_section(&ctx.env) {
        return Check::warn(
            "config",
            format!(
                "{} has a [backup] section, which is not read",
                ctx.env.tilde(&h)
            ),
        )
        .manual(format!(
            "move its entries into {} by hand",
            ctx.env.tilde(&ctx.env.backup_path())
        ));
    }
    match check_config(&ctx.env) {
        Ok(c) if c.warnings.is_empty() => Check::ok("config", "valid"),
        Ok(c) => Check::warn(
            "config",
            format!("valid, with warnings: {}", c.warnings.join("; ")),
        )
        .manual("change the lines named, or leave them: they are ignored"),
        Err(e) => {
            let check = Check::fail("config", e.to_string());
            match newest_valid_backup(ctx) {
                Some((rev, label)) => check.auto(
                    format!("restore the config of the backup {label}, after a backup of the current one"),
                    Repair::RestoreConfig(rev),
                ),
                None => check.manual(format!(
                    "fix the line named in {}; `ri3msg reload` checks it again",
                    ctx.env.tilde(&path)
                )),
            }
        }
    }
}

/// The newest backup whose config, with this machine's host file, is
/// valid: `(commit, "abc1234 (2026-12-01 10:00)")`.
fn newest_valid_backup(ctx: &Ctx) -> Option<(String, String)> {
    let settings = backup_settings(ctx).ok()?;
    let repo = Repo::new(repo_dir(&ctx.env, &settings), &ctx.env, false);
    if !repo.exists() {
        return None;
    }
    let rel = files::rel_of(&ctx.env, &ctx.env.config_path())?;
    let host_rel = ctx
        .env
        .host_path()
        .and_then(|h| files::rel_of(&ctx.env, &h));
    let live_host = ctx
        .env
        .host_path()
        .and_then(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t)));
    for c in repo.log(None, Some(&rel), Some(50)).ok()? {
        let Ok(Some(bytes)) = repo.show(&c.id, &rel) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        // The host file of the same backup, else the live one.
        let host = host_rel
            .as_deref()
            .and_then(|r| repo.show(&c.id, r).ok().flatten())
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .or_else(|| live_host.as_ref().map(|(_, t)| t.clone()));
        let host_path = ctx.env.host_path();
        let parsed = match (&host, &host_path) {
            (Some(h), Some(p)) => Config::parse_with_host(&text, Some((p, h))),
            _ => Config::parse(&text),
        };
        if parsed.is_ok() {
            return Some((c.id, format!("{} ({})", c.short, c.date)));
        }
    }
    None
}

/// Restores the config only, after the safety backup of `restore`.
pub fn restore_config(ctx: &Ctx, rev: &str) -> Result<()> {
    let settings = backup_settings(ctx)?;
    let repo = crate::commands::open_repo(ctx, &settings)?;
    let rel = files::rel_of(&ctx.env, &ctx.env.config_path())
        .ok_or_else(|| ToolError::new("the config is not under $HOME"))?;
    if let Ok(Some(old)) = repo.show(rev, &rel) {
        let live = std::fs::read(ctx.env.config_path()).unwrap_or_default();
        if live != old {
            ctx.ui.say(
                crate::system::line_diff(
                    &String::from_utf8_lossy(&live),
                    &String::from_utf8_lossy(&old),
                )
                .trim_end(),
            );
        }
    }
    crate::commands::restore::restore(ctx, &repo, &settings, rev, &[rel], false, false).map(drop)
}

pub fn themes(ctx: &Ctx) -> Check {
    let dir = ri3_core::theme::dir(&ctx.env.config_path());
    let entries = ri3_core::theme::list(dir.as_deref());
    let mut problems = Vec::new();
    for e in entries.iter().filter(|e| !e.builtin) {
        if let Some(err) = &e.error {
            problems.push(format!("themes/{}.toml: {err}", e.name));
        }
        if ri3_core::theme::BUILTIN.iter().any(|(n, _)| *n == e.name) {
            problems.push(format!(
                "themes/{}.toml has the name of a built-in theme",
                e.name
            ));
        }
    }
    let own = entries.iter().filter(|e| !e.builtin).count();
    if problems.is_empty() {
        Check::ok("themes", format!("{own} own theme(s) load"))
    } else {
        Check::warn("themes", problems.join("; ")).manual("fix or rename the files named")
    }
}

pub fn bindings(ctx: &Ctx) -> Check {
    let Ok(config) = check_config(&ctx.env) else {
        return Check::skip("bindings", "the config has an error (see `config`)");
    };
    let mut missing = Vec::new();
    for (mode, list) in &config.modes {
        for b in list {
            for c in &b.commands {
                if let Command::Exec(cmd) = c
                    && !found(ctx, cmd)
                {
                    missing.push(format!(
                        "{} ({mode}): {}",
                        b.combo,
                        program(cmd).unwrap_or(cmd)
                    ));
                }
            }
        }
    }
    if missing.is_empty() {
        Check::ok("bindings", "every program a key starts is installed")
    } else {
        Check::warn(
            "bindings",
            format!("programs not on $PATH: {}", missing.join(", ")),
        )
        .manual("install them, or change the bindings on the Keys page of the settings")
    }
}

pub fn startup(ctx: &Ctx) -> Check {
    let Ok(config) = check_config(&ctx.env) else {
        return Check::skip("startup", "the config has an error (see `config`)");
    };
    let missing: Vec<&str> = config
        .startup
        .iter()
        .filter(|s| !found(ctx, &s.command))
        .map(|s| s.command.as_str())
        .collect();
    if missing.is_empty() {
        Check::ok(
            "startup",
            format!("{} program(s) to start, all found", config.startup.len()),
        )
    } else {
        Check::warn("startup", format!("not on $PATH: {}", missing.join(", ")))
            .manual("install them, or remove their [[startup]] entries")
    }
}

#[cfg(test)]
mod tests {
    use super::program;

    #[test]
    fn programs_of_commands() {
        assert_eq!(program("foot -e htop"), Some("foot"));
        assert_eq!(program("env GDK_BACKEND=wayland firefox"), Some("firefox"));
        assert_eq!(program("A=1 nm-applet --indicator"), Some("nm-applet"));
        assert_eq!(program(""), None);
    }
}
