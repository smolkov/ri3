//! `backup add` and `backup remove`: change what is backed up, files, directories and
//! packages, without editing the config by hand. Each argument is taken
//! as a path or a package by itself. See `spec/tool.md`, "backup add
//! and backup remove".

use std::path::{Component, Path, PathBuf};

use ri3_core::config::Backup;
use ri3_core::config::backup::{SETS, valid_debian_name};
use ri3_core::config::edit::{self, ConfigFile, Edit};

use crate::cli::AddArgs;
use crate::ctx::{Ctx, Env};
use crate::error::{EXIT_ERROR, Result, ToolError};
use crate::files;
use crate::packages::{self, Debian};

/// What an argument was taken as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// Absolute, without `.` and `..`.
    Path(PathBuf),
    Package(String),
}

/// Which of the two commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Add,
    Remove,
}

/// What the user forced with `--package` or `--path`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Force {
    None,
    Package,
    Path,
}

/// The lists `add` and `remove` change, as the config has them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Lists {
    sets: Vec<String>,
    paths: Vec<String>,
    exclude: Vec<String>,
    debian: Vec<String>,
}

impl Lists {
    fn of(b: &Backup) -> Self {
        Self {
            sets: b.sets.clone(),
            paths: b.paths.clone(),
            exclude: b.exclude.clone(),
            debian: b.packages.debian.clone(),
        }
    }

    fn backup(&self) -> Backup {
        Backup {
            sets: self.sets.clone(),
            paths: self.paths.clone(),
            exclude: self.exclude.clone(),
            ..Backup::default()
        }
    }
}

/// `path` without `.` and `..`, made absolute against `cwd`.
pub fn normalize(cwd: &Path, path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_owned()
    } else {
        cwd.join(path)
    };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// What the user typed, as an absolute path.
fn absolute(env: &Env, arg: &str) -> PathBuf {
    let p = if arg == "~" || arg.starts_with("~/") {
        env.expand(arg)
    } else {
        PathBuf::from(arg)
    };
    normalize(&env.cwd, &p)
}

/// Decides whether `arg` is a path or a package. `Ok` with a note to
/// show, or the error for this argument.
pub fn classify(
    env: &Env,
    deb: Option<&Debian>,
    arg: &str,
    force: Force,
    action: Action,
    listed: &[String],
) -> Result<(Item, Option<String>), String> {
    match force {
        Force::Path => return Ok((Item::Path(absolute(env, arg)), None)),
        Force::Package if valid_debian_name(arg) => {
            return Ok((Item::Package(arg.to_owned()), None));
        }
        Force::Package => return Err(format!("`{arg}` is not a Debian package name")),
        Force::None => {}
    }
    // 1: written as a path.
    if arg.contains('/') || arg.starts_with('~') || arg.starts_with('.') {
        return Ok((Item::Path(absolute(env, arg)), None));
    }
    let here = env.cwd.join(arg);
    let file_here = std::fs::symlink_metadata(&here).is_ok();
    // 2: a package apt knows, or for `remove` one in the list.
    if let Some(deb) = deb
        && valid_debian_name(arg)
        && ((action == Action::Remove && listed.iter().any(|l| l == arg)) || deb.knows(arg))
    {
        let note =
            file_here.then(|| format!("`{arg}` is a package; for the file, write `./{arg}`"));
        return Ok((Item::Package(arg.to_owned()), note));
    }
    // 3: a file or directory here.
    if file_here {
        return Ok((Item::Path(normalize(&env.cwd, Path::new(arg))), None));
    }
    // 4.
    Err(if deb.is_some() {
        format!("`{arg}` is neither a package apt knows nor a file here")
    } else {
        format!("`{arg}` is not a file here")
    })
}

/// The path under `$HOME` of an absolute `path`, as the config writes
/// it: `~/…`.
fn tilde_rel(env: &Env, path: &Path) -> Result<String, String> {
    let shown = env.tilde(path);
    let rel = files::rel_of(env, path)
        .ok_or_else(|| format!("`{shown}` is not under your home directory"))?;
    Ok(format!("~/{rel}"))
}

/// The entry of the sets or `paths` that holds `path`, if one does.
fn covered_by(env: &Env, lists: &Lists, path: &Path) -> Option<String> {
    let backup = lists.backup();
    for written in files::listed(&backup) {
        let root = files::live_path(env, &written);
        if root == path || (written.ends_with('/') && path.starts_with(&root)) {
            let set = SETS
                .iter()
                .find(|(n, ps)| {
                    (*n == "ri3" || lists.sets.iter().any(|s| s == n))
                        && ps.contains(&written.as_str())
                })
                .map(|(n, _)| *n);
            return Some(match set {
                Some(n) if !lists.paths.contains(&written) => format!("the set `{n}`"),
                _ => format!("`{written}`"),
            });
        }
    }
    None
}

/// The `exclude` entries that are `tilde` itself, with or without the
/// `/` of a directory.
fn exact_excludes(lists: &Lists, tilde: &str) -> Vec<String> {
    lists
        .exclude
        .iter()
        .filter(|e| e.trim_end_matches('/') == tilde)
        .cloned()
        .collect()
}

/// What one run changed, for the report.
#[derive(Clone, Debug, Default, serde::Serialize)]
struct Report {
    added: Vec<String>,
    removed: Vec<String>,
    excluded: Vec<String>,
    unexcluded: Vec<String>,
    packages_added: Vec<String>,
    packages_removed: Vec<String>,
    notes: Vec<String>,
    errors: Vec<String>,
}

impl Report {
    fn changed(&self) -> bool {
        !(self.added.is_empty()
            && self.removed.is_empty()
            && self.excluded.is_empty()
            && self.unexcluded.is_empty()
            && self.packages_added.is_empty()
            && self.packages_removed.is_empty())
    }
}

fn add_path(env: &Env, lists: &mut Lists, path: &Path, r: &mut Report) -> Result<(), String> {
    let tilde = tilde_rel(env, path)?;
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Err(format!("`{tilde}` does not exist"));
    };
    let rel = tilde.trim_start_matches("~/");
    if let Some(why) = files::secret_by_place(rel) {
        return Err(format!("`{tilde}` is never backed up: {why}"));
    }
    let written = if meta.is_dir() {
        format!("{tilde}/")
    } else {
        tilde.clone()
    };
    ri3_core::config::backup::check_home_path(&written)?;
    let exact = exact_excludes(lists, &tilde);
    let others: Vec<String> = lists
        .exclude
        .iter()
        .filter(|e| !exact.contains(e))
        .cloned()
        .collect();
    if let Some(by) = others
        .iter()
        .find(|e| files::excluded(&tilde, std::slice::from_ref(*e)))
    {
        return Err(format!(
            "`{tilde}` is left out by the exclude entry `{by}`; change `[backup] exclude` by hand"
        ));
    }
    if !exact.is_empty() {
        lists.exclude.retain(|e| !exact.contains(e));
        r.unexcluded.push(written.clone());
    }
    match covered_by(env, lists, path) {
        Some(by) if exact.is_empty() => {
            r.notes
                .push(format!("`{written}` is backed up already, by {by}"));
        }
        Some(_) => {}
        None => {
            lists.paths.push(written.clone());
            r.added.push(written);
        }
    }
    Ok(())
}

fn remove_path(env: &Env, lists: &mut Lists, path: &Path, r: &mut Report) -> Result<(), String> {
    let tilde = tilde_rel(env, path)?;
    let ri3_dir = env.config_home.join("ri3");
    if path == env.config_path() || path == ri3_dir {
        return Err(format!(
            "`{tilde}` is always backed up: the `ri3` set is always on"
        ));
    }
    let listed: Vec<String> = lists
        .paths
        .iter()
        .filter(|p| files::live_path(env, p) == path)
        .cloned()
        .collect();
    lists.paths.retain(|p| !listed.contains(p));
    r.removed.extend(listed.iter().cloned());
    if covered_by(env, lists, path).is_some() {
        if !files::excluded(&tilde, &lists.exclude) {
            let entry = if path.is_dir() {
                format!("{tilde}/")
            } else {
                tilde.clone()
            };
            lists.exclude.push(entry.clone());
            r.excluded.push(entry);
        } else if listed.is_empty() {
            r.notes.push(format!("`{tilde}` is left out already"));
        }
    } else if listed.is_empty() {
        r.notes.push(format!("`{tilde}` is not backed up"));
    }
    Ok(())
}

fn add_package(deb: Option<&Debian>, lists: &mut Lists, name: &str, r: &mut Report) {
    if lists.debian.iter().any(|n| n == name) {
        r.notes.push(format!("`{name}` is listed already"));
        return;
    }
    if let Some(deb) = deb {
        if !deb.is_installed(name) {
            if deb.has_candidate(name) {
                r.notes
                    .push(format!("`{name}` is not installed on this machine"));
            } else {
                r.notes.push(format!(
                    "apt on this machine does not know `{name}`; added as you asked"
                ));
            }
        }
    }
    lists.debian.push(name.to_owned());
    r.packages_added.push(name.to_owned());
}

fn remove_package(lists: &mut Lists, name: &str, r: &mut Report) {
    if lists.debian.iter().any(|n| n == name) {
        lists.debian.retain(|n| n != name);
        r.packages_removed.push(name.to_owned());
    } else {
        r.notes.push(format!("`{name}` is not in the package list"));
    }
}

/// The edits that turn the lists in `text` into `new`.
fn edits(text: &str, old: &Lists, new: &Lists) -> Result<Vec<Edit>, String> {
    let mut out = Vec::new();
    let pairs: [(&[&str], &Vec<String>, &Vec<String>); 3] = [
        (&["backup", "paths"], &old.paths, &new.paths),
        (&["backup", "exclude"], &old.exclude, &new.exclude),
        (
            &["backup", "packages", packages::SYSTEM],
            &old.debian,
            &new.debian,
        ),
    ];
    for (path, before, after) in pairs {
        if before == after {
            continue;
        }
        let add: Vec<String> = after
            .iter()
            .filter(|a| !before.contains(a))
            .cloned()
            .collect();
        let remove: Vec<String> = before
            .iter()
            .filter(|b| !after.contains(b))
            .cloned()
            .collect();
        out.push(edit::list_edit(text, path, &add, &remove)?);
    }
    Ok(out)
}

pub fn run(ctx: &Ctx, args: &AddArgs, action: Action) -> Result<u8> {
    let force = match (args.package, args.path) {
        (true, _) => Force::Package,
        (_, true) => Force::Path,
        _ => Force::None,
    };
    let deb = packages::debian(&ctx.env);
    if force == Force::Package && deb.is_none() {
        return Err(ToolError::new(
            "unsupported: packages are supported only on Debian and systems based on it",
        ));
    }
    let file = ConfigFile {
        path: ctx.env.config_path(),
        host: ctx.env.host_path(),
    };
    let text = file.read()?;
    let settings = ri3_core::config::backup::parse_section(&text).map_err(|e| {
        ToolError::new(format!("{}: {e}", ctx.env.tilde(&file.path)))
            .hint("fix the line named, then run the command again")
    })?;
    let old = Lists::of(&settings);
    let mut lists = old.clone();
    let mut report = Report::default();
    for arg in &args.items {
        let (item, note) = match classify(&ctx.env, deb.as_ref(), arg, force, action, &lists.debian)
        {
            Ok(x) => x,
            Err(e) => {
                report.errors.push(e);
                continue;
            }
        };
        report.notes.extend(note);
        if ctx.ui.dry_run {
            ctx.ui.say(match &item {
                Item::Path(p) => format!("{arg}: the path {}", ctx.env.tilde(p)),
                Item::Package(n) => format!("{arg}: the package {n} ({})", packages::SYSTEM),
            });
        }
        let done = match (&item, action) {
            (Item::Path(p), Action::Add) => add_path(&ctx.env, &mut lists, p, &mut report),
            (Item::Path(p), Action::Remove) => remove_path(&ctx.env, &mut lists, p, &mut report),
            (Item::Package(n), Action::Add) => {
                add_package(deb.as_ref(), &mut lists, n, &mut report);
                Ok(())
            }
            (Item::Package(n), Action::Remove) => {
                remove_package(&mut lists, n, &mut report);
                Ok(())
            }
        };
        if let Err(e) = done {
            report.errors.push(e);
        }
    }
    let changes = edits(&text, &old, &lists)?;
    if ctx.ui.dry_run {
        if changes.is_empty() {
            ctx.ui.say("The config would not change.");
        } else {
            let new = edit::apply(&text, &changes)?;
            ctx.ui
                .say(format!("Would change {}:", ctx.env.tilde(&file.path)));
            ctx.ui.say(crate::system::line_diff(&text, &new).trim_end());
        }
    } else if !changes.is_empty() {
        // `ri3` does not use `[backup]`: nothing to reload.
        file.change(&changes, || Ok(()))?;
    }
    print_report(ctx, &report, action);
    if args.now && report.changed() && !ctx.ui.dry_run {
        super::backup::run(ctx, &crate::cli::BackupArgs::default())?;
    }
    Ok(if report.errors.is_empty() {
        0
    } else {
        EXIT_ERROR
    })
}

fn print_report(ctx: &Ctx, r: &Report, action: Action) {
    if ctx.ui.json {
        ctx.ui
            .print(&serde_json::to_string_pretty(r).unwrap_or_default());
        return;
    }
    for e in &r.errors {
        ctx.ui.error(e);
    }
    for n in &r.notes {
        ctx.ui.say(format!("Note: {n}."));
    }
    let would = if ctx.ui.dry_run { "Would be " } else { "" };
    let line = |title: &str, items: &[String]| {
        if !items.is_empty() {
            let title = if would.is_empty() {
                title.to_owned()
            } else {
                format!("{would}{}", title.to_ascii_lowercase())
            };
            ctx.ui.say(format!("{title}: {}", items.join(", ")));
        }
    };
    line("Added to the backup", &r.added);
    line("Taken out of exclude", &r.unexcluded);
    line("Taken off the backup", &r.removed);
    line("Left out by exclude", &r.excluded);
    line(
        &format!("Added packages ({})", packages::SYSTEM),
        &r.packages_added,
    );
    line(
        &format!("Removed packages ({})", packages::SYSTEM),
        &r.packages_removed,
    );
    if r.changed() && !ctx.ui.dry_run {
        ctx.ui.say(match action {
            Action::Add => "The next `ri3-tool backup` takes them.",
            Action::Remove => {
                "The next `ri3-tool backup` drops them; older backups keep them. \
                 No package is uninstalled."
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_normalized() {
        let cwd = Path::new("/home/a/src");
        assert_eq!(
            normalize(cwd, Path::new("./x/../y")),
            Path::new("/home/a/src/y")
        );
        assert_eq!(normalize(cwd, Path::new("/etc/./x")), Path::new("/etc/x"));
        assert_eq!(normalize(cwd, Path::new("..")), Path::new("/home/a"));
    }

    fn home(name: &str) -> (Env, PathBuf) {
        let dir = std::env::temp_dir().join(format!("ri3-add-unit-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let mut env = Env::for_test(&dir, "laptop");
        env.cwd = dir.join("work");
        (env, dir)
    }

    #[test]
    fn the_kind_of_each_argument_without_debian() {
        let (env, dir) = home("kinds");
        std::fs::write(dir.join("work/notes"), "").unwrap();
        let c = |arg: &str, force: Force| classify(&env, None, arg, force, Action::Add, &[]);
        // 1: written as a path, even when missing.
        assert_eq!(
            c("./alacritty", Force::None).unwrap().0,
            Item::Path(dir.join("work/alacritty"))
        );
        assert_eq!(
            c("~/notes", Force::None).unwrap().0,
            Item::Path(dir.join("notes"))
        );
        assert_eq!(
            c(".bashrc", Force::None).unwrap().0,
            Item::Path(dir.join("work/.bashrc"))
        );
        // 3: a file here.
        assert_eq!(
            c("notes", Force::None).unwrap().0,
            Item::Path(dir.join("work/notes"))
        );
        // 4: nothing.
        assert!(
            c("ripgrep", Force::None)
                .unwrap_err()
                .contains("not a file here")
        );
        // Forced.
        assert_eq!(
            c("ripgrep", Force::Package).unwrap().0,
            Item::Package("ripgrep".into())
        );
        assert!(c("-y", Force::Package).is_err());
        assert_eq!(
            c("ripgrep", Force::Path).unwrap().0,
            Item::Path(dir.join("work/ripgrep"))
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn edits_keep_comments() {
        let text = "# Mine.\n[backup]\n# My paths.\npaths = [\n  \"~/a\",  # first\n]\n";
        let old = Lists {
            paths: vec!["~/a".into()],
            ..Lists::default()
        };
        let new = Lists {
            paths: vec!["~/a".into(), "~/b/".into()],
            exclude: vec!["~/a/x".into()],
            debian: vec!["ripgrep".into()],
            ..Lists::default()
        };
        let e = edits(text, &old, &new).unwrap();
        let out = edit::apply(text, &e).unwrap();
        assert_eq!(
            out,
            "# Mine.\n[backup]\n# My paths.\npaths = [\n  \"~/a\",  # first\n  \"~/b/\",\n]\n\
             exclude = [\"~/a/x\"]\n\n[backup.packages]\ndebian = [\"ripgrep\"]\n"
        );
    }
}
