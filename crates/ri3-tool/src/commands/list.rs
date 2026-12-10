//! `backup list`: every file and package in the backup, with its state.
//! See `spec/tool.md`, "backup list".

use std::collections::BTreeMap;

use ri3_core::config::Backup;
use serde_json::{Map, Value, json};

use super::{allowed, files_in, letter, open_repo, plan};
use crate::cli::ListArgs;
use crate::ctx::Ctx;
use crate::error::Result;
use crate::files;
use crate::packages;

/// A file the backup does not take, and why.
#[derive(serde::Serialize)]
struct LeftOut {
    path: String,
    reason: String,
}

/// The files of the backup, as `~/…`, with the state `status` finds.
struct Files {
    files: BTreeMap<String, Option<char>>,
    left_out: Vec<LeftOut>,
}

/// The listed packages; whether each is installed, `None` off Debian.
struct Packages {
    items: Vec<(String, Option<bool>)>,
}

pub fn run(ctx: &Ctx, args: &ListArgs) -> Result<u8> {
    let settings = packages::settings(ctx)?;
    let files = if args.packages {
        None
    } else {
        Some(find_files(ctx, &settings)?)
    };
    let packages = (!args.files).then(|| find_packages(ctx, &settings));
    if ctx.ui.json {
        let v = to_json(files.as_ref(), packages.as_ref());
        ctx.ui
            .print(&serde_json::to_string_pretty(&v).unwrap_or_default());
        return Ok(0);
    }
    // One part alone into a pipe is only its lines, for `grep` and such.
    let bare = (args.files || args.packages) && !ctx.ui.tty;
    if let Some(f) = &files {
        print_files(ctx, f, bare);
    }
    if files.is_some() && packages.is_some() {
        ctx.ui.say("");
    }
    if let Some(p) = &packages {
        print_packages(ctx, p, bare);
    }
    Ok(0)
}

fn find_files(ctx: &Ctx, settings: &Backup) -> Result<Files> {
    let env = &ctx.env;
    let repo = open_repo(ctx, settings)?;
    let sel = files::select(env, settings, &allowed(&repo));
    let mut found: BTreeMap<String, Option<char>> = files_in(&repo.dir)
        .into_iter()
        .chain(sel.files.iter().map(|e| e.rel.clone()))
        .map(|rel| (rel, None))
        .collect();
    for c in plan(env, &sel.files, &repo.dir) {
        found.insert(c.rel, Some(c.kind));
    }
    let mut left_out: Vec<LeftOut> = sel
        .skipped
        .into_iter()
        .map(|s| LeftOut {
            path: s.path,
            reason: s.reason,
        })
        .collect();
    // A missing path of a set is usual, so only `paths` is looked at.
    for p in &settings.paths {
        if !files::live_path(env, p).exists() {
            left_out.push(LeftOut {
                path: p.clone(),
                reason: "does not exist".into(),
            });
        }
    }
    left_out.sort_by(|a, b| a.path.cmp(&b.path));
    left_out.dedup_by(|a, b| a.path == b.path);
    Ok(Files {
        files: found
            .into_iter()
            .map(|(rel, state)| (format!("~/{rel}"), state))
            .collect(),
        left_out,
    })
}

fn find_packages(ctx: &Ctx, settings: &Backup) -> Packages {
    let listed = &settings.packages.debian;
    let have = packages::debian(&ctx.env).map(|d| d.installed(listed));
    Packages {
        items: listed
            .iter()
            .map(|n| (n.clone(), have.as_ref().map(|h| h.contains(n))))
            .collect(),
    }
}

fn to_json(files: Option<&Files>, packages: Option<&Packages>) -> Value {
    let mut v = Map::new();
    if let Some(f) = files {
        let list: Vec<Value> = f
            .files
            .iter()
            .map(|(path, state)| json!({ "path": path, "state": state }))
            .collect();
        v.insert("files".into(), list.into());
        v.insert("left_out".into(), json!(f.left_out));
    }
    if let Some(p) = packages {
        let list: Vec<Value> = p
            .items
            .iter()
            .map(|(name, installed)| {
                json!({ "name": name, "system": packages::SYSTEM, "installed": installed })
            })
            .collect();
        v.insert("packages".into(), list.into());
    }
    Value::Object(v)
}

fn print_files(ctx: &Ctx, f: &Files, bare: bool) {
    if !bare {
        ctx.ui.say(format!("Files ({})", f.files.len()));
    }
    for (path, state) in &f.files {
        let mark = state.map_or_else(|| " ".to_owned(), |k| letter(ctx, k));
        ctx.ui.say(format!("{mark}  {path}"));
    }
    if bare || f.left_out.is_empty() {
        return;
    }
    ctx.ui.say(format!("\nLeft out ({})", f.left_out.len()));
    let width = width(f.left_out.iter().map(|l| l.path.as_str()));
    for l in &f.left_out {
        ctx.ui.say(format!("   {:<width$}    {}", l.path, l.reason));
    }
}

fn print_packages(ctx: &Ctx, p: &Packages, bare: bool) {
    if !bare {
        ctx.ui.say(format!("Packages ({})", p.items.len()));
    }
    let missing = |i: &&(String, Option<bool>)| i.1 == Some(false);
    let width = width(p.items.iter().filter(missing).map(|i| i.0.as_str()));
    for (name, installed) in &p.items {
        if *installed == Some(false) {
            ctx.ui.say(format!(
                "{}  {name:<width$}    not installed here",
                letter(ctx, 'P')
            ));
        } else {
            ctx.ui.say(format!("   {name}"));
        }
    }
    if !bare && p.items.iter().any(|i| i.1.is_none()) {
        ctx.ui.say(packages::UNSUPPORTED);
    }
}

/// The length of the longest, in characters as `{:<width$}` counts.
fn width<'a>(items: impl Iterator<Item = &'a str>) -> usize {
    items.map(|s| s.chars().count()).max().unwrap_or(0)
}
