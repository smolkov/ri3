//! `setup`: a new machine from a remote backup. See `spec/tool.md`,
//! "setup".

use ri3_core::config::edit::{ConfigFile, Edit};

use super::{TempDir, backup_settings, credentials, repo_dir};
use crate::cli::{InitArgs, SetupArgs};
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::files;
use crate::forge;
use crate::repo::{BRANCH, FILES, Repo};

pub fn run(ctx: &Ctx, args: &SetupArgs) -> Result<u8> {
    if !crate::repo::git_installed(&ctx.env) {
        return Err(ToolError::new("git is not installed")
            .hint("install git with the package manager, such as `sudo apt install git`"));
    }
    let settings = backup_settings(ctx);
    let url = forge::expand_remote(&ctx.env, &settings, &args.remote);
    let dir = repo_dir(&ctx.env, &settings);
    let mut repo = Repo::new(dir.clone(), &ctx.env, ctx.ui.interactive);
    credentials(ctx, &settings, &mut repo, &url);
    // 1: clone, or pull into the same repository.
    if repo.exists() {
        if repo.origin().as_deref() != Some(url.as_str()) {
            return Err(ToolError::new(format!(
                "{} holds a repository of another remote ({})",
                ctx.env.tilde(&dir),
                repo.origin().unwrap_or_else(|| "none".into())
            ))
            .hint("move it away, or set `[backup] repository` to another place"));
        }
        repo.ensure_identity()?;
        if !ctx.ui.dry_run {
            repo.git_net(&["fetch", "-q", "origin"])?;
            repo.git(&["merge", "-q", "--ff-only", &format!("origin/{BRANCH}")])
                .map_err(|e| {
                    e.hint("the repository has backups not pushed; `ri3-tool sync` merges them")
                })?;
        }
    } else {
        if ctx.ui.dry_run {
            ctx.ui
                .say(format!("Would clone {url} into {}.", ctx.env.tilde(&dir)));
            for s in super::init::preview(ctx, &init_args(args)) {
                ctx.ui.say(format!("  {s}"));
            }
            return Ok(0);
        }
        let parent = dir
            .parent()
            .ok_or_else(|| ToolError::new("the repository path has no parent"))?;
        std::fs::create_dir_all(parent).map_err(|e| ToolError::io("create", parent, &e))?;
        let mut cloner = Repo::new(parent.to_owned(), &ctx.env, ctx.ui.interactive);
        credentials(ctx, &settings, &mut cloner, &url);
        let target = dir.display().to_string();
        cloner
            .git_net(&["clone", "-q", &url, &target])
            .map_err(|e| e.hint("check the URL, and that your SSH key or token can read it"))?;
        repo.ensure_identity()?;
        ctx.ui.say(format!("Cloned {url}."));
    }
    if !repo.has_commits() {
        return Err(ToolError::new(format!("{url} has no backups yet")).hint(
            "on the machine with the config: `ri3-tool remote set <url>`, which pushes them",
        ));
    }
    // 2: what will change, then one question.
    let tmp = TempDir::new("setup")?;
    repo.export("HEAD", &tmp.0)?;
    let mut new = Vec::new();
    let mut replaced = Vec::new();
    for rel in super::files_in(&tmp.0) {
        if files::is_other_host_file(&ctx.env, &rel) {
            continue;
        }
        let live = files::live_of(&ctx.env, &rel);
        if !live.exists() {
            new.push(rel);
        } else if super::differs(&live, &tmp.0.join(FILES).join(&rel)) {
            replaced.push(rel);
        }
    }
    ctx.ui.say(format!(
        "Will write {} file(s), replace {} (kept in a backup first):",
        new.len(),
        replaced.len()
    ));
    for r in &new {
        ctx.ui.say(format!("  new      ~/{r}"));
    }
    for r in &replaced {
        ctx.ui.say(format!("  replace  ~/{r}"));
    }
    let init = init_args(args);
    for s in super::init::preview(ctx, &init) {
        ctx.ui.say(format!("  {s}"));
    }
    if ctx.ui.dry_run {
        return Ok(0);
    }
    if !ctx.ui.ask("Go on?") {
        return Err(ToolError::new("nothing changed; the repository is cloned")
            .hint("`ri3-tool restore` puts the files in place later"));
    }
    // 3: restore the newest backup.
    let settings = backup_settings(ctx);
    super::restore::restore(ctx, &repo, &settings, "HEAD", &[], false, false)?;
    if !ctx.env.config_path().exists() {
        let c = super::init::default_config(ctx)?;
        files::write_file(&ctx.env.config_path(), c.text.as_bytes(), false)?;
        ctx.ui
            .say("The backup has no ri3 config: wrote the default one.");
    }
    // 4: the remote in the config, and this machine's host file.
    let settings = backup_settings(ctx);
    if settings.remote.is_none() {
        let file = ConfigFile {
            path: ctx.env.config_path(),
            host: ctx.env.host_path(),
        };
        if let Err(e) = file.change(&[Edit::set(&["backup", "remote"], url.as_str())], || Ok(())) {
            ctx.ui.warn(format!("cannot write [backup] remote: {e}"));
        }
    }
    if let Some(h) = ctx.env.host_path()
        && !h.exists()
    {
        let host = ctx.env.host.clone().unwrap_or_default();
        files::write_file(&h, super::init::empty_host_file(&host).as_bytes(), false)?;
        ctx.ui
            .say(format!("Wrote an empty host file, {}.", ctx.env.tilde(&h)));
    }
    super::log_action(&ctx.env, &format!("setup from {url}"));
    // The packages the config lists, after asking. A failure does not
    // undo the restore.
    let settings = crate::packages::settings(ctx);
    if let Err(e) = crate::packages::install_missing(ctx, &settings.packages.debian, true) {
        ctx.ui.warn(format!(
            "{e}\n  `ri3-tool restore --packages` installs them later"
        ));
    }
    // 5: the init steps after a config. A failure does not undo the restore.
    if let Err(e) = super::init::run_with(ctx, &init, true) {
        ctx.ui.warn(format!(
            "{e}\n  `ri3-tool init` or `ri3-tool doctor --fix` finishes it"
        ));
    }
    Ok(0)
}

fn init_args(args: &SetupArgs) -> InitArgs {
    InitArgs {
        force: false,
        no_system: args.no_system,
        no_backup: true,
    }
}
