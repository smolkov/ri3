//! The `backup` check: git, the repository, the remote, the token, the
//! age of the last backup, and backups waiting for `sync`.

use super::{Check, Repair};
use crate::commands::{backup_settings, repo_dir};
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::repo::{PushResult, Repo};

/// A backup older than this is a warning.
const MAX_AGE_DAYS: u64 = 30;

pub fn backup(ctx: &Ctx) -> Check {
    if !crate::repo::git_installed(&ctx.env) {
        return Check::fail("backup", "git is not installed")
            .manual("install git with the package manager");
    }
    let settings = match backup_settings(ctx) {
        Ok(s) => s,
        Err(e) => {
            return Check::fail("backup", e.message.clone())
                .manual(e.hint.clone().unwrap_or_default());
        }
    };
    let dir = repo_dir(&ctx.env, &settings);
    let mut repo = Repo::new(dir.clone(), &ctx.env, false);
    if !repo.exists() {
        return Check::warn(
            "backup",
            format!("no backup repository at {}", ctx.env.tilde(&dir)),
        )
        .manual("`ri3-tool init` creates it, `ri3-tool setup <remote>` clones one");
    }
    match repo.raw(&["fsck", "--no-progress", "--connectivity-only"], false) {
        Ok(o) if o.ok() => {}
        Ok(o) => {
            return Check::fail(
                "backup",
                format!("`git fsck` finds problems: {}", o.stderr()),
            )
            .manual(format!("look at it with git in {}", ctx.env.tilde(&dir)));
        }
        Err(e) => return Check::fail("backup", e.to_string()),
    }
    let mut notes = Vec::new();
    let mut outcome_warn = false;
    // Age of the last backup.
    match repo.git(&["log", "-1", "--format=%ct"]) {
        Ok(t) => {
            let then: u64 = t.trim().parse().unwrap_or(0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let days = now.saturating_sub(then) / 86_400;
            if days > MAX_AGE_DAYS {
                outcome_warn = true;
                notes.push(format!("the last backup is {days} days old"));
            } else {
                notes.push(format!("last backup {days} day(s) ago"));
            }
        }
        Err(_) => {
            outcome_warn = true;
            notes.push("no backup yet".into());
        }
    }
    let Some(remote) = settings.remote.clone() else {
        notes.push("no remote".into());
        let text = notes.join(", ");
        return if outcome_warn {
            Check::warn("backup", text).manual("`ri3-tool backup`")
        } else {
            Check::ok("backup", text)
        };
    };
    let _ = repo.set_origin(Some(&remote));
    crate::commands::credentials(ctx, &settings, &mut repo, &remote);
    match repo.raw(&["fetch", "-q", "origin"], true) {
        Ok(o) if o.ok() => {}
        Ok(o) => {
            return Check::warn(
                "backup",
                format!("the remote {remote} does not answer: {}", o.stderr()),
            )
            .manual("check the network, the URL (`ri3-tool remote set`) and the key or token");
        }
        Err(e) => return Check::warn("backup", format!("the remote {remote}: {e}")),
    }
    if let Some(waiting) = repo.waiting()
        && !waiting.is_empty()
    {
        notes.push(format!(
            "{} backup(s) of other machines wait",
            waiting.len()
        ));
        let text = notes.join(", ");
        return Check::warn("backup", text).manual("`ri3-tool sync` takes them");
    }
    if let Some(n) = repo.unpushed().filter(|n| *n > 0) {
        notes.push(format!("{n} backup(s) not pushed"));
        return Check::warn("backup", notes.join(", ")).auto("push them", Repair::Push);
    }
    notes.push(format!("pushed to {remote}"));
    let text = notes.join(", ");
    if outcome_warn {
        Check::warn("backup", text).manual("`ri3-tool backup`")
    } else {
        Check::ok("backup", text)
    }
}

pub fn push(ctx: &Ctx) -> Result<()> {
    let settings = backup_settings(ctx)?;
    let mut repo = crate::commands::open_repo(ctx, &settings)?;
    let remote = settings
        .remote
        .clone()
        .ok_or_else(|| ToolError::new("no remote is set"))?;
    crate::commands::credentials(ctx, &settings, &mut repo, &remote);
    match repo.push()? {
        PushResult::Pushed => Ok(()),
        PushResult::Behind => {
            Err(ToolError::new("another machine pushed first").hint("`ri3-tool sync`"))
        }
        PushResult::Failed(e) => Err(ToolError::new(e)),
    }
}
