//! `backup`: copy the listed files into the repository and commit.
//! See `spec/tool.md`, "backup".

use ri3_core::config::Backup;

use super::{Change, backup_settings, check_config, now, open_repo, plan};
use crate::cli::BackupArgs;
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::files::{self, Selection, Skipped};
use crate::repo::{FILES, MANIFEST, PushResult, Repo};

/// How a backup runs.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub message: Option<String>,
    pub allow: Vec<String>,
    /// Push when the config says so; `sync` and `restore` push themselves.
    pub push: bool,
}

/// What a backup did.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Report {
    pub committed: bool,
    pub changes: Vec<Change>,
    pub skipped: Vec<Skipped>,
    /// `pushed`, `behind`, `failed: …`; `None` without a push.
    pub push: Option<String>,
}

pub fn run(ctx: &Ctx, args: &BackupArgs) -> Result<u8> {
    let settings = backup_settings(ctx)?;
    let repo = open_repo(ctx, &settings)?;
    let report = backup(
        ctx,
        &repo,
        &settings,
        &Options {
            message: args.message.clone(),
            allow: args.allow.clone(),
            push: true,
        },
    )?;
    if ctx.ui.json {
        ctx.ui
            .print(&serde_json::to_string_pretty(&report).unwrap_or_default());
    }
    Ok(0)
}

/// The allowed paths kept in the manifest.
fn manifest_allow(repo: &Repo) -> Vec<String> {
    let text = std::fs::read_to_string(repo.dir.join(MANIFEST)).unwrap_or_default();
    let Ok(v) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    v.get("allow")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// `ri3-backup.toml`: what the backup holds.
fn manifest(ctx: &Ctx, settings: &Backup, allow: &[String]) -> String {
    let list = |items: &[String]| {
        let quoted: Vec<String> = items
            .iter()
            .map(|p| toml::Value::String(p.clone()).to_string())
            .collect();
        format!("[{}]", quoted.join(", "))
    };
    let system = if crate::packages::debian(&ctx.env).is_some() {
        format!(
            "packages-system = {}\n",
            toml::Value::String(crate::packages::SYSTEM.into())
        )
    } else {
        String::new()
    };
    format!(
        "# What this backup holds. Written by ri3-tool; see `ri3-tool --help`.\n\
         ri3-version = {}\n\
         host = {}\n\
         {system}\
         paths = {}\n\
         allow = {}\n",
        toml::Value::String(env!("CARGO_PKG_VERSION").into()),
        toml::Value::String(ctx.env.host.clone().unwrap_or_default()),
        list(&files::listed(settings)),
        list(allow),
    )
}

/// Runs a backup into `repo`.
pub fn backup(ctx: &Ctx, repo: &Repo, settings: &Backup, opts: &Options) -> Result<Report> {
    if let Err(e) = check_config(&ctx.env) {
        ctx.ui.warn(format!(
            "the ri3 config has an error; backing it up anyway, so it can be found later: {e}"
        ));
    }
    let mut allow = manifest_allow(repo);
    for a in &opts.allow {
        let rel = super::rel_arg(&ctx.env, a)?;
        let tilde = format!("~/{rel}");
        if !allow.contains(&tilde) {
            allow.push(tilde);
        }
    }
    let Selection {
        files: selected,
        skipped,
    } = files::select(&ctx.env, settings, &allow);
    for s in &skipped {
        let how = if s.allowable {
            format!("; `--allow {}` backs it up once you looked", s.path)
        } else {
            String::new()
        };
        ctx.ui
            .warn(format!("skipped {}: {}{how}", s.path, s.reason));
    }
    let changes = plan(&ctx.env, &selected, &repo.dir);
    let mut report = Report {
        changes,
        skipped,
        ..Report::default()
    };
    if ctx.ui.dry_run {
        if report.changes.is_empty() {
            ctx.ui.say("Nothing to back up.");
        } else {
            ctx.ui.say("Would back up:");
            super::print_changes(ctx, &report.changes);
        }
        return Ok(report);
    }
    // Copy what changed, remove what is gone.
    for c in &report.changes {
        let in_repo = repo.dir.join(FILES).join(&c.rel);
        match c.kind {
            'D' => {
                std::fs::remove_file(&in_repo)
                    .map_err(|e| ToolError::io("remove", &in_repo, &e))?;
                remove_empty_parents(&repo.dir.join(FILES), &in_repo);
            }
            _ => {
                let live = files::live_of(&ctx.env, &c.rel);
                let data = std::fs::read(&live).map_err(|e| ToolError::io("read", &live, &e))?;
                files::write_file(&in_repo, &data, files::executable(&live))?;
            }
        }
    }
    write_if_changed(&repo.dir.join(MANIFEST), &manifest(ctx, settings, &allow))?;
    let attributes = repo.dir.join(".gitattributes");
    if !attributes.exists() {
        write_if_changed(&attributes, "* text=auto\n")?;
    }
    if !repo.stage_all()? {
        ctx.ui.say("Nothing to back up.");
        return Ok(report);
    }
    let host = ctx.env.host.as_deref();
    let message = opts
        .message
        .clone()
        .unwrap_or_else(|| format!("backup {} {}", host.unwrap_or("unknown"), now()));
    repo.commit(&message, host)?;
    report.committed = true;
    super::log_action(&ctx.env, &format!("backup: {message}"));
    if report.changes.is_empty() {
        ctx.ui.say("Backed up (the list of files changed).");
    } else {
        ctx.ui
            .say(format!("Backed up {} file(s):", report.changes.len()));
        super::print_changes(ctx, &report.changes);
    }
    if opts.push {
        report.push = push_after(ctx, repo, settings)?;
    }
    Ok(report)
}

/// Pushes when a remote is set and `push` is on. A failed push keeps the
/// commit.
pub fn push_after(ctx: &Ctx, repo: &Repo, settings: &Backup) -> Result<Option<String>> {
    let Some(remote) = &settings.remote else {
        return Ok(None);
    };
    if !settings.push {
        return Ok(None);
    }
    repo.set_origin(Some(remote))?;
    let mut repo = repo.clone();
    super::credentials(ctx, settings, &mut repo, remote);
    Ok(Some(match repo.push()? {
        PushResult::Pushed => {
            ctx.ui.say(format!("Pushed to {remote}."));
            "pushed".into()
        }
        PushResult::Behind => {
            ctx.ui.warn(
                "another machine pushed first; the backup is kept here. \
                 `ri3-tool sync` takes its changes and pushes both",
            );
            "behind".into()
        }
        PushResult::Failed(e) => {
            ctx.ui.warn(format!(
                "the push failed: {e}\n  the backup is kept here; the next backup pushes again"
            ));
            format!("failed: {e}")
        }
    }))
}

fn write_if_changed(path: &std::path::Path, text: &str) -> Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
        return Ok(());
    }
    files::write_file(path, text.as_bytes(), false)
}

/// Removes the directories between `file` and `base` that are empty now.
pub fn remove_empty_parents(base: &std::path::Path, file: &std::path::Path) {
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d == base || !d.starts_with(base) || std::fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
}
