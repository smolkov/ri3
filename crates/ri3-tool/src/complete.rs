//! Values completed from the live state, for `clap_complete`'s dynamic
//! completion. A completer never fails loudly: any error gives no
//! candidates. See `spec/tool.md`, "Completion".

use std::ffi::OsStr;
use std::time::Duration;

use clap_complete::engine::CompletionCandidate;

use crate::ctx::Env;
use crate::repo::Repo;

/// The repository of the user's config, quietly.
fn repo(env: &Env) -> Option<Repo> {
    let text = std::fs::read_to_string(env.config_path()).unwrap_or_default();
    let settings = ri3_core::config::backup::parse_section(&text).unwrap_or_default();
    let repo = Repo::new(crate::commands::repo_dir(env, &settings), env, false);
    repo.exists().then_some(repo)
}

fn current(c: &OsStr) -> String {
    c.to_string_lossy().into_owned()
}

/// `<rev>`: backups with their date and message, `HEAD~N`, branches.
pub fn rev(c: &OsStr) -> Vec<CompletionCandidate> {
    let Ok(env) = Env::from_process() else {
        return Vec::new();
    };
    rev_in(&env, &current(c))
}

pub fn rev_in(env: &Env, prefix: &str) -> Vec<CompletionCandidate> {
    let Some(repo) = repo(env) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let commits = repo.log(None, None, Some(30)).unwrap_or_default();
    for (i, c) in commits.iter().enumerate() {
        out.push(
            CompletionCandidate::new(&c.short)
                .help(Some(format!("{}  {}", c.date, c.message).into()))
                .display_order(Some(i)),
        );
    }
    for n in 1..commits.len().min(6) {
        let msg = commits
            .get(n)
            .map(|c| c.message.clone())
            .unwrap_or_default();
        out.push(CompletionCandidate::new(format!("HEAD~{n}")).help(Some(msg.into())));
    }
    if let Ok(refs) = repo.git(&[
        "for-each-ref",
        "--format=%(refname:short)",
        "refs/heads",
        "refs/remotes",
    ]) {
        out.extend(
            refs.lines()
                .filter(|l| !l.is_empty())
                .map(CompletionCandidate::new),
        );
    }
    out.retain(|c| c.get_value().to_string_lossy().starts_with(prefix));
    out
}

/// The `<rev>` already on the command line of `diff`, `restore` or `log`.
fn typed_rev(repo: &Repo) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let after = args.iter().position(|a| a == "--").map_or(0, |i| i + 1);
    let words = args.get(after..)?;
    let cmd = words.iter().position(|w| w == "diff" || w == "restore")?;
    let candidate = words.get(cmd + 1)?;
    if candidate.starts_with('-') || candidate.starts_with('~') || candidate.starts_with('/') {
        return None;
    }
    let rev = candidate.split("..").last().filter(|r| !r.is_empty())?;
    repo.resolve(rev).ok().map(|_| rev.to_owned())
}

/// `<path>…`: paths in the backup at the `<rev>` typed, else at `HEAD`.
pub fn backup_path(c: &OsStr) -> Vec<CompletionCandidate> {
    let Ok(env) = Env::from_process() else {
        return Vec::new();
    };
    let Some(repo) = repo(&env) else {
        return Vec::new();
    };
    let rev = typed_rev(&repo).unwrap_or_else(|| "HEAD".into());
    paths_in(&repo, &rev, &current(c))
}

pub fn paths_in(repo: &Repo, rev: &str, prefix: &str) -> Vec<CompletionCandidate> {
    let files = repo.files_at(rev).unwrap_or_default();
    // `~/.co` and `.co` both complete.
    let bare = prefix.strip_prefix("~/").unwrap_or(prefix);
    files
        .into_iter()
        .filter(|f| f.rel.starts_with(bare))
        .map(|f| {
            let value = if prefix.starts_with("~/") || prefix.is_empty() {
                format!("~/{}", f.rel)
            } else {
                f.rel
            };
            CompletionCandidate::new(value)
        })
        .collect()
}

/// `--allow <path>`: the files a backup skips as possible secrets.
pub fn live_path(c: &OsStr) -> Vec<CompletionCandidate> {
    let Ok(env) = Env::from_process() else {
        return Vec::new();
    };
    let text = std::fs::read_to_string(env.config_path()).unwrap_or_default();
    let settings = ri3_core::config::backup::parse_section(&text).unwrap_or_default();
    let prefix = current(c);
    crate::files::select(&env, &settings, &[])
        .skipped
        .into_iter()
        .filter(|s| s.allowable && s.path.starts_with(&prefix))
        .map(|s| CompletionCandidate::new(s.path).help(Some(s.reason.into())))
        .collect()
}

/// `<remote>` of `setup`: the short forms, then the user's repositories
/// when a token is stored.
pub fn remote(c: &OsStr) -> Vec<CompletionCandidate> {
    let prefix = current(c);
    let mut out: Vec<CompletionCandidate> = ["github:", "gitlab:"]
        .into_iter()
        .filter(|p| p.starts_with(&prefix))
        .map(CompletionCandidate::new)
        .collect();
    for kind in [crate::cli::ForgeKind::Github, crate::cli::ForgeKind::Gitlab] {
        let short = format!("{}:", kind.name());
        if !prefix.starts_with(&short) {
            continue;
        }
        let Ok(env) = Env::from_process() else {
            continue;
        };
        let text = std::fs::read_to_string(env.config_path()).unwrap_or_default();
        let settings = ri3_core::config::backup::parse_section(&text).unwrap_or_default();
        let Some(forge) = crate::forge::stored(&env, &settings, kind, Duration::from_secs(1))
        else {
            continue;
        };
        for name in forge.list_repos().unwrap_or_default() {
            let value = format!("{short}{name}");
            if value.starts_with(&prefix) {
                out.push(CompletionCandidate::new(value));
            }
        }
    }
    out
}
