//! `restore`: put files back as they were in a backup.
//! See `spec/tool.md`, "restore".

use ri3_core::config::Backup;

use super::backup::{self, Options};
use super::{Change, TempDir, backup_settings, open_repo, rel_arg, wanted};
use crate::cli::RestoreArgs;
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::files;
use crate::repo::{FILES, Repo};

pub fn run(ctx: &Ctx, args: &RestoreArgs) -> Result<u8> {
    if args.packages {
        let settings = crate::packages::settings(ctx)?;
        crate::packages::install_missing(ctx, &settings.packages.debian, true)?;
        return Ok(0);
    }
    let settings = backup_settings(ctx)?;
    let repo = open_repo(ctx, &settings)?;
    if !repo.has_commits() {
        return Err(ToolError::new("there are no backups yet").hint("`ri3-tool backup` makes one"));
    }
    let (rev, paths) = super::diff::split_rev(ctx, &repo, args.rev.as_deref(), &args.paths);
    let rels: Vec<String> = paths
        .iter()
        .map(|p| rel_arg(&ctx.env, p))
        .collect::<Result<_>>()?;
    let rev = rev.unwrap_or_else(|| "HEAD".into());
    restore(ctx, &repo, &settings, &rev, &rels, args.delete, true)?;
    Ok(0)
}

/// Restores `rels` (all when empty) from `rev`. `ask` asks first. Returns
/// the files changed.
pub fn restore(
    ctx: &Ctx,
    repo: &Repo,
    settings: &Backup,
    rev: &str,
    rels: &[String],
    delete: bool,
    ask: bool,
) -> Result<Vec<Change>> {
    // Before the safety backup moves HEAD.
    let commit = repo.resolve(rev)?;
    let short: String = commit.chars().take(7).collect();
    let tmp = TempDir::new("restore")?;
    repo.export(&commit, &tmp.0)?;
    let mut changes = Vec::new();
    for rel in super::files_in(&tmp.0) {
        if !wanted(&rel, rels) || files::is_other_host_file(&ctx.env, &rel) {
            continue;
        }
        let live = files::live_of(&ctx.env, &rel);
        let from = tmp.0.join(FILES).join(&rel);
        if !live.exists() {
            changes.push(Change { kind: 'A', rel });
        } else if super::differs(&live, &from) {
            changes.push(Change { kind: 'M', rel });
        }
    }
    if delete {
        let sel = files::select(&ctx.env, settings, &[]);
        for e in sel.files {
            if wanted(&e.rel, rels) && !tmp.0.join(FILES).join(&e.rel).exists() {
                changes.push(Change {
                    kind: 'D',
                    rel: e.rel,
                });
            }
        }
    }
    changes.sort_by(|a, b| a.rel.cmp(&b.rel));
    if changes.is_empty() {
        ctx.ui.say(format!("The files are already as in {rev}."));
        return Ok(changes);
    }
    ctx.ui.say(format!("Restoring {rev} ({short}) changes:"));
    super::print_changes(ctx, &changes);
    if ctx.ui.dry_run {
        return Ok(changes);
    }
    if ask && !ctx.ui.ask("Restore these files?") {
        return Err(ToolError::new("nothing restored").hint("`--yes` answers the question"));
    }
    // The current state first, so it is never lost.
    backup::backup(
        ctx,
        repo,
        settings,
        &Options {
            message: Some(format!("before restore of {rev}")),
            ..Options::default()
        },
    )?;
    for c in &changes {
        let live = files::live_of(&ctx.env, &c.rel);
        if c.kind == 'D' {
            std::fs::remove_file(&live).map_err(|e| ToolError::io("remove", &live, &e))?;
            continue;
        }
        let from = tmp.0.join(FILES).join(&c.rel);
        let data = std::fs::read(&from).map_err(|e| ToolError::io("read", &from, &e))?;
        files::write_file(&live, &data, files::executable(&from))?;
    }
    super::log_action(&ctx.env, &format!("restore of {rev} ({short})"));
    // A backup made before `backup.toml` has `[backup]` in the config.
    if crate::backup_file::move_section(ctx)? != crate::backup_file::Moved::Nothing {
        ctx.ui.say(format!(
            "The restored config had [backup]: moved it to {}.",
            ctx.env.tilde(&ctx.env.backup_path())
        ));
    }
    // The restored state as the newest backup, so `restore HEAD~1`
    // undoes this restore.
    let settings = backup_settings(ctx)?;
    backup::backup(
        ctx,
        repo,
        &settings,
        &Options {
            message: Some(format!("restore of {rev} ({short})")),
            push: true,
            ..Options::default()
        },
    )?;
    ctx.ui.say(format!(
        "Restored {} file(s). `ri3-tool restore HEAD~1` undoes it.",
        changes.len()
    ));
    super::check_and_reload(ctx);
    Ok(changes)
}
