//! `diff`: the live files against a backup, or two backups.
//! See `spec/tool.md`, "diff and status".

use std::process::Command;
use std::time::Duration;

use super::{TempDir, backup_settings, open_repo, plan, rel_arg, wanted};
use crate::cli::DiffArgs;
use crate::ctx::Ctx;
use crate::error::{EXIT_FOUND, Result, ToolError};
use crate::files;
use crate::repo::{FILES, Repo};

/// Splits `[<rev>] [<path>…]`: the first word is a path when it looks
/// like one and is not a backup.
pub fn split_rev(
    ctx: &Ctx,
    repo: &Repo,
    rev: Option<&str>,
    paths: &[String],
) -> (Option<String>, Vec<String>) {
    let mut paths = paths.to_vec();
    match rev {
        Some(r)
            if (r.starts_with('~') || r.starts_with('/') || r.starts_with("./"))
                || (!r.contains("..")
                    && repo.resolve(r).is_err()
                    && ctx.env.home.join(r).exists()) =>
        {
            paths.insert(0, r.to_owned());
            (None, paths)
        }
        other => (other.map(str::to_owned), paths),
    }
}

pub fn run(ctx: &Ctx, args: &DiffArgs) -> Result<u8> {
    if args.apply_check {
        return Err(ToolError::new("`--apply-check` is not supported yet")
            .hint("ri3 does not report the config it loaded; `ri3msg reload` loads the file"));
    }
    let settings = backup_settings(ctx)?;
    let repo = open_repo(ctx, &settings)?;
    if !repo.has_commits() {
        return Err(ToolError::new("there are no backups yet").hint("`ri3-tool backup` makes one"));
    }
    let (rev, paths) = split_rev(ctx, &repo, args.rev.as_deref(), &args.paths);
    let rels: Vec<String> = paths
        .iter()
        .map(|p| rel_arg(&ctx.env, p))
        .collect::<Result<_>>()?;
    // Two backups.
    if let Some((a, b)) = rev.as_deref().and_then(|r| r.split_once("..")) {
        let (a, b) = (
            repo.resolve(a)?,
            repo.resolve(if b.is_empty() { "HEAD" } else { b })?,
        );
        let mut cmd_args = vec!["diff".to_owned(), "--exit-code".to_owned()];
        cmd_args.push(color_arg(ctx).to_owned());
        if args.stat {
            cmd_args.push("--stat".into());
        }
        cmd_args.extend([format!("--relative={FILES}/"), a, b, "--".into()]);
        if rels.is_empty() {
            cmd_args.push(FILES.into());
        }
        cmd_args.extend(rels.iter().map(|r| format!("{FILES}/{r}")));
        let refs: Vec<&str> = cmd_args.iter().map(String::as_str).collect();
        let out = repo.raw(&refs, false)?;
        return finish(ctx, &out);
    }
    let rev = repo.resolve(rev.as_deref().unwrap_or("HEAD"))?;
    let tmp = TempDir::new("diff")?;
    let backed = tmp.0.join("backup");
    repo.export(&rev, &backed)?;
    let sel = files::select(&ctx.env, &settings, &[]);
    let live: Vec<_> = sel
        .files
        .into_iter()
        .filter(|e| wanted(&e.rel, &rels))
        .collect();
    // Only the backed-up files asked for, so `D` covers just them.
    for rel in super::files_in(&backed) {
        if !wanted(&rel, &rels) {
            let _ = std::fs::remove_file(backed.join(FILES).join(&rel));
        }
    }
    let changes = plan(&ctx.env, &live, &backed);
    if changes.is_empty() {
        if !ctx.ui.json {
            ctx.ui.say("No differences.");
        }
        return Ok(0);
    }
    if ctx.ui.json {
        ctx.ui
            .print(&serde_json::to_string_pretty(&changes).unwrap_or_default());
        return Ok(EXIT_FOUND);
    }
    // Both sides under one directory, so the diff names `a/…` and `b/…`.
    let a = tmp.0.join("a");
    let b = tmp.0.join("b");
    for c in &changes {
        let from = backed.join(FILES).join(&c.rel);
        if let Ok(data) = std::fs::read(&from) {
            files::write_file(&a.join(&c.rel), &data, files::executable(&from))?;
        }
        let live = files::live_of(&ctx.env, &c.rel);
        if c.kind != 'D'
            && let Ok(data) = std::fs::read(&live)
        {
            files::write_file(&b.join(&c.rel), &data, files::executable(&live))?;
        }
    }
    std::fs::create_dir_all(&a).map_err(|e| ToolError::io("create", &a, &e))?;
    std::fs::create_dir_all(&b).map_err(|e| ToolError::io("create", &b, &e))?;
    let mut cmd = Command::new("git");
    cmd.current_dir(&tmp.0)
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["diff", "--no-index", color_arg(ctx)]);
    if args.stat {
        cmd.arg("--stat");
    }
    cmd.args(["a", "b"]);
    let out = crate::proc::run(&mut cmd, None, Duration::from_secs(60))?;
    finish(ctx, &out)
}

fn color_arg(ctx: &Ctx) -> &'static str {
    if ctx.ui.color {
        "--color=always"
    } else {
        "--color=never"
    }
}

fn finish(ctx: &Ctx, out: &crate::proc::Output) -> Result<u8> {
    match out.status.code() {
        Some(0) => {
            ctx.ui.say("No differences.");
            Ok(0)
        }
        Some(1) => {
            ctx.ui.print(out.stdout().trim_end());
            Ok(EXIT_FOUND)
        }
        _ => Err(ToolError::new(format!("git diff failed: {}", out.stderr()))),
    }
}
