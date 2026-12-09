//! `sync`: back up, take the other machines' changes, push. See
//! `spec/tool.md`, "sync".

use std::collections::BTreeSet;

use super::backup::{self, Options};
use super::{backup_settings, check_and_reload, credentials, open_repo};
use crate::cli::SyncArgs;
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::files;
use crate::repo::{BRANCH, FILES, MANIFEST, PushResult, Repo};

/// Which side wins a conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// This machine's version.
    Ours,
    /// The remote's version.
    Theirs,
}

/// What a sync did.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Report {
    /// Files that came in: `(kind, rel)`.
    pub incoming: Vec<(char, String)>,
    /// The machines they came from.
    pub from: Vec<String>,
    pub pushed: bool,
}

pub fn run(ctx: &Ctx, args: &SyncArgs) -> Result<u8> {
    let side = match (args.ours, args.theirs) {
        (true, _) => Some(Side::Ours),
        (_, true) => Some(Side::Theirs),
        _ => None,
    };
    let report = sync(ctx, side)?;
    if ctx.ui.json {
        ctx.ui
            .print(&serde_json::to_string_pretty(&report).unwrap_or_default());
    }
    Ok(0)
}

pub fn sync(ctx: &Ctx, side: Option<Side>) -> Result<Report> {
    let settings = backup_settings(ctx)?;
    let mut repo = open_repo(ctx, &settings)?;
    let remote = settings.remote.clone().ok_or_else(|| {
        ToolError::new("there is no remote to sync with")
            .hint("add one: `ri3-tool remote github`, `remote gitlab` or `remote set <url>`")
    })?;
    if ctx.ui.dry_run {
        ctx.ui.say(format!(
            "Would back up, pull from {remote}, apply the changes and push."
        ));
        return Ok(Report::default());
    }
    repo.set_origin(Some(&remote))?;
    credentials(ctx, &settings, &mut repo, &remote);
    let listed_before = settings.packages.debian.clone();
    // 2: this machine's changes, so the live files equal the last commit.
    backup::backup(ctx, &repo, &settings, &Options::default())?;
    let before = head(&repo)?;
    // 3: pull. Where the remote was, to name the machines that came in.
    let old_up = repo
        .raw(
            &["rev-parse", "--verify", "-q", &format!("{BRANCH}@{{u}}")],
            false,
        )
        .ok()
        .filter(|o| o.ok())
        .map(|o| o.stdout().trim().to_owned());
    repo.git_net(&["fetch", "-q", "origin"])?;
    let upstream = format!("origin/{BRANCH}");
    let remote_has = repo
        .raw(&["rev-parse", "--verify", "-q", &upstream], false)
        .is_ok_and(|o| o.ok());
    let mut report = Report::default();
    if remote_has {
        let _ = repo.raw(
            &["branch", "-q", "--set-upstream-to", &upstream, BRANCH],
            false,
        );
        let from_remote = rebase(ctx, &repo, &before, &upstream, side)?;
        take_from_remote(&repo, &upstream, &from_remote)?;
        // 4: apply what came in.
        let head_now = head(&repo)?;
        report.incoming = repo.changed(&before, &head_now)?;
        report
            .incoming
            .retain(|(_, rel)| !files::is_other_host_file(&ctx.env, rel));
        apply(ctx, &repo, &report.incoming)?;
        let range = match old_up {
            Some(o) => format!("{o}..{upstream}"),
            None => format!("{before}..{upstream}"),
        };
        let mine = ctx.env.host.clone();
        let hosts: BTreeSet<String> = repo
            .log(Some(&range), None, None)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|c| c.host)
            .filter(|h| Some(h) != mine.as_ref())
            .collect();
        report.from = hosts.into_iter().collect();
    }
    // 5: push.
    match repo.push()? {
        PushResult::Pushed => report.pushed = true,
        PushResult::Behind => {
            return Err(ToolError::new("another machine pushed while this sync ran")
                .hint("run `ri3-tool sync` again"));
        }
        PushResult::Failed(e) => {
            ctx.ui.warn(format!(
                "the push failed: {e}; the next sync or backup pushes again"
            ));
        }
    }
    // 6 and 7.
    if report.incoming.is_empty() {
        ctx.ui.say("Nothing came in.");
    } else {
        let from = if report.from.is_empty() {
            String::new()
        } else {
            format!(" from {}", report.from.join(", "))
        };
        let names: Vec<String> = report.incoming.iter().map(|(_, r)| short(r)).collect();
        ctx.ui.say(format!(
            "{} file(s){from}: {}",
            report.incoming.len(),
            names.join(", ")
        ));
        check_and_reload(ctx);
        new_packages(ctx, &listed_before);
    }
    super::log_action(
        &ctx.env,
        &format!("sync: {} file(s) in", report.incoming.len()),
    );
    Ok(report)
}

/// Names the packages the pulled config added that are missing here.
/// Never installs them: `sync` does not run `sudo`.
fn new_packages(ctx: &Ctx, before: &[String]) {
    let Ok(after) = backup_settings(ctx).map(|b| b.packages.debian) else {
        return;
    };
    let added: Vec<String> = after.into_iter().filter(|n| !before.contains(n)).collect();
    if added.is_empty() {
        return;
    }
    let Some(deb) = crate::packages::debian(&ctx.env) else {
        ctx.ui.say(crate::packages::UNSUPPORTED);
        return;
    };
    let missing = deb.missing(&added);
    if !missing.is_empty() {
        ctx.ui.say(format!(
            "The config lists packages not installed here: {}\n  \
             `ri3-tool restore --packages` installs them",
            missing.join(" ")
        ));
    }
}

/// `.config/ri3/config.toml` as `config.toml`, the way the report names files.
fn short(rel: &str) -> String {
    rel.strip_prefix(".config/ri3/").unwrap_or(rel).to_owned()
}

fn head(repo: &Repo) -> Result<String> {
    Ok(repo.git(&["rev-parse", "HEAD"])?.trim().to_owned())
}

/// The files in conflict.
fn conflicts(repo: &Repo) -> Result<Vec<String>> {
    let out = repo.git(&["diff", "--name-only", "--diff-filter=U", "-z"])?;
    Ok(out
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}

/// Takes one side of a conflicting file. In a rebase `--ours` is the
/// remote (the base being rebased onto) and `--theirs` this machine.
fn take(repo: &Repo, path: &str, side: Side) -> Result<()> {
    let flag = match side {
        Side::Ours => "--theirs",
        Side::Theirs => "--ours",
    };
    let out = repo.raw(&["checkout", flag, "--", path], false)?;
    if out.ok() {
        repo.git(&["add", "--", path])?;
    } else {
        // That side removed it.
        repo.git(&["rm", "-q", "--", path])?;
    }
    Ok(())
}

/// After the rebase, the files where the remote wins get its version in
/// a commit of their own, so this machine's stays in the history.
fn take_from_remote(repo: &Repo, upstream: &str, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    for p in paths {
        let out = repo.raw(&["checkout", upstream, "--", p], false)?;
        if !out.ok() {
            repo.git(&["rm", "-q", "--ignore-unmatch", "--", p])?;
        }
    }
    if repo.stage_all()? {
        let names: Vec<&str> = paths
            .iter()
            .map(|p| p.strip_prefix(&format!("{FILES}/")).unwrap_or(p))
            .collect();
        repo.commit(&format!("sync: the remote's {}", names.join(", ")), None)?;
    }
    Ok(())
}

/// `git pull --rebase` by hand: per-file conflict choices, the manifest
/// resolved by itself. Returns the files where the remote wins; they keep
/// this machine's version in the rebase and get the remote's after it.
fn rebase(
    ctx: &Ctx,
    repo: &Repo,
    before: &str,
    upstream: &str,
    side: Option<Side>,
) -> Result<Vec<String>> {
    let mut from_remote: Vec<String> = Vec::new();
    let out = repo.raw(
        &[
            "-c",
            "core.editor=true",
            "rebase",
            "-q",
            "--no-autostash",
            upstream,
        ],
        false,
    )?;
    if out.ok() {
        return Ok(from_remote);
    }
    let editor = ["-c", "core.editor=true"];
    // Each replayed commit may stop.
    for _ in 0..1000 {
        let list = conflicts(repo)?;
        if list.is_empty() {
            // Stopped with nothing to resolve: an empty commit, or an error.
            let skip = repo.raw(&[editor[0], editor[1], "rebase", "--skip"], false)?;
            if skip.ok() {
                return Ok(from_remote);
            }
            let _ = repo.raw(&["rebase", "--abort"], false);
            return Err(ToolError::new(format!(
                "git rebase failed: {}",
                out.stderr()
            )));
        }
        let files: Vec<&String> = list.iter().filter(|p| p.as_str() != MANIFEST).collect();
        if !files.is_empty() && side.is_none() {
            show_conflicts(ctx, repo, before, upstream, &files);
            let _ = repo.raw(&["rebase", "--abort"], false);
            return Err(ToolError::new(format!(
                "{} file(s) changed here and on another machine: nothing was synced",
                files.len()
            ))
            .hint(
                "`ri3-tool sync --ours` keeps this machine's version of each, `--theirs` the remote's; \
                 or merge by hand with git in the repository, then sync again",
            ));
        }
        for p in &list {
            if p == MANIFEST {
                // Rewritten by the next backup anyway.
                take(repo, p, Side::Theirs)?;
            } else if let Some(s) = side {
                take(repo, p, Side::Ours)?;
                if s == Side::Theirs && !from_remote.contains(p) {
                    from_remote.push(p.clone());
                }
            }
        }
        let cont = repo.raw(&[editor[0], editor[1], "rebase", "--continue"], false)?;
        if cont.ok() {
            return Ok(from_remote);
        }
        if !repo.dir.join(".git/rebase-merge").exists()
            && !repo.dir.join(".git/rebase-apply").exists()
        {
            return Ok(from_remote);
        }
    }
    let _ = repo.raw(&["rebase", "--abort"], false);
    Err(ToolError::new("the rebase did not finish"))
}

fn show_conflicts(ctx: &Ctx, repo: &Repo, before: &str, upstream: &str, files: &[&String]) {
    ctx.ui
        .say("Changed on both sides (- this machine, + the remote):");
    for f in files {
        let rel = f.strip_prefix(&format!("{FILES}/")).unwrap_or(f);
        ctx.ui.say(format!("~/{rel}"));
        if let Ok(o) = repo.raw(&["diff", "--no-color", before, upstream, "--", f], false) {
            for line in o.stdout().lines().skip_while(|l| !l.starts_with("@@")) {
                ctx.ui.say(format!("  {line}"));
            }
        }
    }
}

/// Copies the files that came in to their live places; removes the ones
/// removed.
fn apply(ctx: &Ctx, repo: &Repo, incoming: &[(char, String)]) -> Result<()> {
    for (kind, rel) in incoming {
        let live = files::live_of(&ctx.env, rel);
        if *kind == 'D' {
            if live.exists() {
                std::fs::remove_file(&live).map_err(|e| ToolError::io("remove", &live, &e))?;
            }
            continue;
        }
        let from = repo.dir.join(FILES).join(rel);
        let data = std::fs::read(&from).map_err(|e| ToolError::io("read", &from, &e))?;
        files::write_file(&live, &data, files::executable(&from))?;
    }
    Ok(())
}
