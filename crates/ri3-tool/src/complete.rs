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

/// Files and directories that start with `prefix`, relative to `cwd`;
/// a directory ends in `/`.
pub fn files_in(env: &Env, prefix: &str) -> Vec<CompletionCandidate> {
    let (dir_part, name_part) = match prefix.rfind('/') {
        Some(i) => (
            prefix.get(..=i).unwrap_or_default(),
            prefix.get(i + 1..).unwrap_or_default(),
        ),
        None => ("", prefix),
    };
    let dir = if dir_part.is_empty() {
        env.cwd.clone()
    } else if dir_part.starts_with('~') || dir_part.starts_with('/') {
        env.expand(dir_part)
    } else {
        env.cwd.join(dir_part)
    };
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            // Hidden files only when the word asks for them.
            if !name.starts_with(name_part)
                || (name.starts_with('.') && !name_part.starts_with('.'))
            {
                return None;
            }
            let slash = if e.path().is_dir() { "/" } else { "" };
            Some(format!("{dir_part}{name}{slash}"))
        })
        .collect();
    out.sort();
    out.into_iter().map(CompletionCandidate::new).collect()
}

/// The arguments of `backup add`: files and directories, and once the word has
/// no `/`, the installed packages.
pub fn add_item(c: &OsStr) -> Vec<CompletionCandidate> {
    let Ok(env) = Env::from_process() else {
        return Vec::new();
    };
    add_item_in(&env, &current(c))
}

pub fn add_item_in(env: &Env, prefix: &str) -> Vec<CompletionCandidate> {
    let mut out = files_in(env, prefix);
    if !prefix.contains('/')
        && !prefix.starts_with('~')
        && !prefix.starts_with('.')
        && let Some(deb) = crate::packages::debian(env)
    {
        out.extend(
            deb.installed_names(prefix, Duration::from_secs(1))
                .into_iter()
                .map(|n| CompletionCandidate::new(n).help(Some("package".into()))),
        );
    }
    out
}

/// The arguments of `backup remove`: the listed packages, the `paths`, and the
/// backed-up files.
pub fn remove_item(c: &OsStr) -> Vec<CompletionCandidate> {
    let Ok(env) = Env::from_process() else {
        return Vec::new();
    };
    remove_item_in(&env, &current(c))
}

pub fn remove_item_in(env: &Env, prefix: &str) -> Vec<CompletionCandidate> {
    let text = std::fs::read_to_string(env.config_path()).unwrap_or_default();
    let settings = ri3_core::config::backup::parse_section(&text).unwrap_or_default();
    let mut out: Vec<CompletionCandidate> = settings
        .packages
        .debian
        .iter()
        .filter(|n| n.starts_with(prefix))
        .map(|n| CompletionCandidate::new(n).help(Some("package".into())))
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    for p in &settings.paths {
        if p.starts_with(prefix) && seen.insert(p.clone()) {
            out.push(CompletionCandidate::new(p).help(Some("in paths".into())));
        }
    }
    // Backed-up files as `~/…`, one directory level at a time: a bare
    // `.config/…` would be taken as relative to the current directory.
    if (prefix.is_empty() || prefix.starts_with('~'))
        && let Some(repo) = repo(env)
    {
        let wanted = if prefix.len() < 2 { "~/" } else { prefix };
        let files = repo.files_at("HEAD").unwrap_or_default();
        let tilded = files.into_iter().map(|f| format!("~/{}", f.rel));
        for v in next_level(wanted, tilded) {
            let bare = v.trim_end_matches('/');
            let listed = settings
                .paths
                .iter()
                .any(|p| p.trim_end_matches('/') == bare);
            if v.ends_with('/') && listed {
                // A `paths` entry and its directory: only the directory,
                // which completes further.
                out.retain(|c| c.get_value().to_string_lossy() != bare);
            }
            if seen.insert(v.clone()) {
                let help = if listed {
                    Some("in paths".into())
                } else {
                    v.ends_with('/').then(|| "backed up".into())
                };
                out.push(CompletionCandidate::new(v).help(help));
            }
        }
    } else if prefix.contains('/') || prefix.starts_with('.') {
        // Live paths, as `remove` takes them too.
        out.extend(files_in(env, prefix));
    }
    out
}

/// The values of `all` that start with `prefix`, cut after the next `/`
/// that follows it, each once: a directory stands for its files.
pub fn next_level(prefix: &str, all: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in all {
        let Some(rest) = v.strip_prefix(prefix) else {
            continue;
        };
        let cut = match rest.find('/') {
            Some(i) => format!("{prefix}{}", rest.get(..=i).unwrap_or(rest)),
            None => v.clone(),
        };
        if !out.contains(&cut) {
            out.push(cut);
        }
    }
    out.sort();
    out
}
