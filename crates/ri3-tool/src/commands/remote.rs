//! `remote`: create a repository on GitHub or GitLab, or set or drop the
//! remote. See `spec/tool.md`, "remote and login".

use ri3_core::config::Backup;
use ri3_core::config::edit::{ConfigFile, Edit};

use super::{backup_settings, open_repo};
use crate::cli::{CreateArgs, ForgeKind, RemoteAction, RemoteArgs};
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::forge::{self, Forge};
use crate::repo::{PushResult, Repo};

pub fn run(ctx: &Ctx, args: &RemoteArgs) -> Result<u8> {
    let settings = backup_settings(ctx);
    match &args.action {
        RemoteAction::Github(a) => create(ctx, &settings, ForgeKind::Github, a, None),
        RemoteAction::Gitlab(a) => create(ctx, &settings, ForgeKind::Gitlab, a, None),
        RemoteAction::Set { url } => {
            let mut repo = open_repo(ctx, &settings)?;
            use_remote(ctx, &settings, &mut repo, Some(url))?;
            Ok(0)
        }
        RemoteAction::None => {
            let mut repo = open_repo(ctx, &settings)?;
            use_remote(ctx, &settings, &mut repo, None)?;
            ctx.ui.say("No remote: the backups stay on this machine.");
            Ok(0)
        }
    }
}

/// Creates the repository with `forge` (the stored token's when `None`).
pub fn create(
    ctx: &Ctx,
    settings: &Backup,
    kind: ForgeKind,
    args: &CreateArgs,
    forge: Option<&dyn Forge>,
) -> Result<u8> {
    let mut repo = open_repo(ctx, settings)?;
    let owned;
    let forge = match forge {
        Some(f) => f,
        None => {
            let token = forge::token(&ctx.env, settings, kind)?.ok_or_else(|| {
                ToolError::new(format!("no {} token is stored", kind.title()))
                    .hint(format!("`ri3-tool login {}` stores one", kind.name()))
            })?;
            owned = forge::client(settings, kind, token, forge::TIMEOUT);
            owned.as_ref()
        }
    };
    if args.public {
        ctx.ui.warn(format!(
            "a public repository makes every backed-up file readable by anyone on {}",
            kind.title()
        ));
        if !ctx.ui.ask("Create it public anyway?") {
            return Err(
                ToolError::new("nothing created").hint("leave out `--public` for a private one")
            );
        }
    }
    let what = if args.public { "public" } else { "private" };
    if ctx.ui.dry_run {
        ctx.ui.say(format!(
            "Would create the {what} repository `{}` on {} and push the backups.",
            args.name,
            kind.title()
        ));
        return Ok(0);
    }
    let created = forge.create_repo(&args.name, !args.public)?;
    let url = if forge::has_ssh_key(&ctx.env) {
        created.ssh_url
    } else {
        created.https_url
    };
    ctx.ui.say(format!(
        "Created the {what} repository {} on {}.",
        created.full_name,
        kind.title()
    ));
    use_remote(ctx, settings, &mut repo, Some(&url))?;
    Ok(0)
}

/// Writes `[backup] remote` (or removes it), sets `origin`, and pushes.
pub fn use_remote(ctx: &Ctx, settings: &Backup, repo: &mut Repo, url: Option<&str>) -> Result<()> {
    if ctx.ui.dry_run {
        match url {
            Some(u) => ctx.ui.say(format!("Would use {u} as the remote and push.")),
            None => ctx.ui.say("Would remove the remote."),
        }
        return Ok(());
    }
    let edit = match url {
        Some(u) => Edit::set(&["backup", "remote"], u),
        None => Edit::remove(&["backup", "remote"]),
    };
    let file = ConfigFile {
        path: ctx.env.config_path(),
        host: ctx.env.host_path(),
    };
    file.change(&[edit], || match super::reload(&ctx.env) {
        None | Some(Ok(())) => Ok(()),
        Some(Err(e)) => Err(e.to_string()),
    })
    .map_err(|e| {
        ToolError::new(format!("cannot write [backup] remote: {e}"))
            .hint("fix the config first; `ri3-tool doctor config` shows the error")
    })?;
    repo.set_origin(url)?;
    // The config with its new remote is part of the backup.
    if repo.exists() {
        let message = match url {
            Some(u) => format!("remote {u}"),
            None => "no remote".to_owned(),
        };
        let settings = super::backup_settings(ctx);
        super::backup::backup(
            ctx,
            repo,
            &settings,
            &super::backup::Options {
                message: Some(message),
                ..Default::default()
            },
        )?;
    }
    let Some(url) = url else {
        return Ok(());
    };
    ctx.ui.say(format!("Remote: {url}"));
    super::credentials(ctx, settings, repo, url);
    if !repo.has_commits() {
        return Ok(());
    }
    match repo.push()? {
        PushResult::Pushed => ctx.ui.say("Pushed the backups."),
        PushResult::Behind => ctx.ui.warn(
            "the remote has backups this machine does not have; `ri3-tool sync` takes them and pushes",
        ),
        PushResult::Failed(e) => ctx.ui.warn(format!(
            "the push failed: {e}\n  the next `ri3-tool backup` pushes again"
        )),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Common;
    use crate::ctx::{Env, Ui};
    use crate::forge::fake::Fake;

    fn home(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ri3-tool-remote-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(".gitconfig"), "").unwrap();
        d
    }

    fn ctx(dir: &std::path::Path, dry_run: bool, yes: bool) -> Ctx {
        let common = Common {
            dry_run,
            yes,
            json: false,
        };
        Ctx::new(Env::for_test(dir, "h"), Ui::for_test(&common, &[]))
    }

    fn args(name: &str, public: bool) -> CreateArgs {
        CreateArgs {
            name: name.into(),
            public,
        }
    }

    #[test]
    fn create_with_a_fake_forge() {
        let d = home("create");
        let init = ctx(&d, false, true);
        let init_args = crate::cli::InitArgs {
            force: false,
            no_system: true,
            no_backup: false,
        };
        crate::commands::init::run(&init, &init_args).unwrap();
        let forge = Fake {
            user: "ann".into(),
            ..Default::default()
        };
        let settings = Backup::default();
        // A dry run creates nothing.
        let c = ctx(&d, true, false);
        create(
            &c,
            &settings,
            ForgeKind::Github,
            &args("dots", false),
            Some(&forge),
        )
        .unwrap();
        assert!(forge.repos.borrow().is_empty());
        assert!(
            c.ui.output()
                .contains("Would create the private repository `dots` on GitHub")
        );
        // Public needs its own yes; without one nothing is created.
        let c = ctx(&d, false, false);
        let e = create(
            &c,
            &settings,
            ForgeKind::Github,
            &args("dots", true),
            Some(&forge),
        )
        .unwrap_err();
        assert!(e.to_string().contains("nothing created"), "{e}");
        assert!(forge.repos.borrow().is_empty());
        // A taken name is the forge's error, and the remote stays unset.
        forge.repos.borrow_mut().push("ann/dots".into());
        let e = create(
            &c,
            &settings,
            ForgeKind::Github,
            &args("dots", false),
            Some(&forge),
        )
        .unwrap_err();
        assert!(e.to_string().contains("exists"), "{e}");
        let config = std::fs::read_to_string(d.join(".config/ri3/config")).unwrap();
        assert!(!config.contains("\nremote = "), "{config}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn short_remotes_expand() {
        let d = home("expand");
        let env = Env::for_test(&d, "h");
        let s = Backup::default();
        let url = crate::forge::expand_remote(&env, &s, "github:ann/dots");
        assert!(
            url.ends_with("github.com/ann/dots.git") || url.ends_with("github.com:ann/dots.git"),
            "{url}"
        );
        assert_eq!(
            crate::forge::expand_remote(&env, &s, "/srv/x.git"),
            "/srv/x.git"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
