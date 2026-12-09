//! `init`: make a machine ready to log in to `ri3`. See `spec/tool.md`,
//! "init".

use std::path::PathBuf;
use std::time::Duration;

use ri3_core::config::{Config, MachineDefaults, backup_defaults_toml, defaults_toml};

use super::backup::{self, Options};
use super::{backup_settings, repo_dir, today};
use crate::cli::{InitArgs, Source};
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::files;
use crate::import;
use crate::repo::Repo;
use crate::system::{self, SystemFile};

/// Terminals looked for, in order.
pub const TERMINALS: &[&str] = &[
    "foot",
    "alacritty",
    "kitty",
    "wezterm",
    "gnome-terminal",
    "konsole",
    "xterm",
];

/// What `init` takes from the machine.
pub fn machine_defaults(ctx: &Ctx) -> MachineDefaults {
    MachineDefaults {
        layout: keyboard(ctx),
        terminal: TERMINALS
            .iter()
            .find(|t| ctx.env.which(t).is_some())
            .map(|t| (*t).to_owned()),
    }
}

/// The system keyboard: `localectl`, else `/etc/default/keyboard`.
fn keyboard(ctx: &Ctx) -> Option<(String, String)> {
    if ctx.env.system == crate::ctx::SystemMode::Real {
        let mut c = std::process::Command::new("localectl");
        c.arg("status").env("LC_ALL", "C");
        if let Ok(o) = crate::proc::run(&mut c, None, Duration::from_secs(5))
            && o.ok()
        {
            let text = o.stdout();
            let field = |name: &str| {
                text.lines()
                    .find_map(|l| l.trim().strip_prefix(name))
                    .map(|v| v.trim().to_owned())
            };
            if let Some(layout) = field("X11 Layout:").filter(|l| !l.is_empty()) {
                return Some((layout, field("X11 Variant:").unwrap_or_default()));
            }
        }
    }
    let text = std::fs::read_to_string(ctx.env.sys("/etc/default/keyboard")).ok()?;
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(name))
            .map(|v| v.trim().trim_matches('"').to_owned())
    };
    let layout = field("XKBLAYOUT=").filter(|l| !l.is_empty())?;
    Some((layout, field("XKBVARIANT=").unwrap_or_default()))
}

/// A config to write, and where it came from.
pub struct NewConfig {
    pub text: String,
    /// The host file's text, from an import; empty for none.
    pub host: String,
    pub origin: String,
}

/// The default config, set from the machine, checked like `reload`.
pub fn default_config(ctx: &Ctx) -> Result<NewConfig> {
    let text = defaults_toml(&machine_defaults(ctx));
    Config::parse(&text).map_err(|e| {
        ToolError::new(format!("the generated config is invalid: {e}"))
            .hint("this is a bug in ri3-tool; nothing was written")
    })?;
    Ok(NewConfig {
        text,
        host: String::new(),
        origin: "default".into(),
    })
}

/// The text of an empty host file.
pub fn empty_host_file(host: &str) -> String {
    format!(
        "# Settings of this machine ({host}) only: [output.\"…\"], [workspace] output,\n\
         # [input.\"<device name>\"]. They win over the config. See the ri3 readme.\n"
    )
}

/// The steps `init` would take.
#[derive(Default)]
struct Plan {
    config: Option<NewConfig>,
    /// The old config moved aside (`--force`).
    backup_old: Option<PathBuf>,
    host_file: Option<(PathBuf, String)>,
    /// The default `backup.toml`.
    backup_file: Option<(PathBuf, String)>,
    portals: Option<PathBuf>,
    completion: Option<crate::cli::Shell>,
    system: Vec<(SystemFile, bool)>,
    activate: bool,
    repo: Option<PathBuf>,
}

pub fn run(ctx: &Ctx, args: &InitArgs) -> Result<u8> {
    run_with(ctx, args, false)
}

/// `init`; `confirmed` when the caller (`setup`) asked already.
pub fn run_with(ctx: &Ctx, args: &InitArgs, confirmed: bool) -> Result<u8> {
    let config_path = ctx.env.config_path();
    let mut plan = Plan::default();

    // Step 1: the config.
    if !config_path.exists() || args.force {
        let mut chosen = None;
        for source in [Source::Sway, Source::I3] {
            let Some(path) = import::find_source(&ctx.env, source) else {
                continue;
            };
            let q = format!(
                "Found {}. Import it instead of the default config?",
                ctx.env.tilde(&path)
            );
            if ctx.ui.ask(&q) {
                let imported = import::convert(&ctx.env, source, &path)?;
                chosen = Some(NewConfig {
                    origin: format!(
                        "imported from {}, {} entries",
                        source.name(),
                        imported.report.converted + imported.report.rewritten
                    ),
                    text: imported.config,
                    host: imported.host,
                });
            }
            break;
        }
        plan.config = Some(match chosen {
            Some(c) => c,
            None => default_config(ctx)?,
        });
        if config_path.exists() {
            plan.backup_old = Some(config_path.with_file_name(format!("config.{}.bak", today())));
        }
    }
    if let Some(host_path) = ctx.env.host_path()
        && !host_path.exists()
    {
        let host = ctx.env.host.clone().unwrap_or_default();
        let imported = plan
            .config
            .as_ref()
            .map(|c| c.host.clone())
            .unwrap_or_default();
        let text = if imported.is_empty() {
            empty_host_file(&host)
        } else {
            imported
        };
        plan.host_file = Some((host_path, text));
    }
    let backup_path = ctx.env.backup_path();
    let old_config = std::fs::read_to_string(&config_path).unwrap_or_default();
    // With `[backup]` still in the config, `doctor --fix` moves it there.
    if !backup_path.exists() && !ri3_core::config::backup::config_has_section(&old_config) {
        plan.backup_file = Some((backup_path, backup_defaults_toml()));
    }
    // Step 2: user files.
    plan.portals = portals_needed(ctx);
    plan.completion = completion_needed(ctx);
    // Steps 3 and 4: system files and activate.
    if !args.no_system {
        let mut wanted = Vec::new();
        match system::session_file(ctx) {
            Ok(Some(f)) => wanted.push(f),
            Ok(None) => {}
            Err(e) => ctx.ui.warn(format!("{e}")),
        }
        wanted.extend(system::pam_needed(ctx));
        plan.system = system::needed(ctx, &wanted);
        plan.activate = !system::activated(ctx);
    }
    // Step 5: the repository.
    let repo_path = if args.no_backup {
        None
    } else {
        Some(repo_dir(&ctx.env, &backup_settings(ctx)?))
    };
    if let Some(r) = &repo_path
        && !r.join(".git").exists()
    {
        plan.repo = Some(r.clone());
    }

    let steps = describe(ctx, &plan);
    if confirmed && ctx.ui.dry_run {
        return Ok(0);
    }
    if steps.is_empty() {
        ctx.ui.say("Everything is set up already.");
    } else {
        ctx.ui.say("Will:");
        for s in &steps {
            ctx.ui.say(format!("  {s}"));
        }
        if ctx.ui.dry_run {
            show_contents(ctx, &plan);
            return Ok(0);
        }
        if !confirmed && !ctx.ui.ask("Go on?") {
            return Err(ToolError::new("nothing changed").hint("`--yes` answers the question"));
        }
        apply(ctx, &plan, &config_path)?;
    }
    if let Some(r) = &repo_path
        && plan.repo.is_none()
        && r.join(".git").exists()
    {
        check_repo(ctx, r);
    }
    // Step 6: check.
    let summary = crate::doctor::summary(ctx);
    ctx.ui.say(format!("doctor: {summary}"));
    if system::profile_has_start(ctx) {
        ctx.ui.say("Log in on TTY 1 to start ri3.");
    } else {
        ctx.ui.say("Log out and choose ri3.");
    }
    Ok(0)
}

/// The user's portal config to write; `None` when it exists, or a
/// package or `ci/install.sh` installed one.
fn portals_needed(ctx: &Ctx) -> Option<PathBuf> {
    let portals = ctx
        .env
        .config_home
        .join("xdg-desktop-portal/ri3-portals.conf");
    if portals.exists() || system::system_portals(ctx).is_some() {
        return None;
    }
    Some(portals)
}

/// The shell to install the completion for; `None` when it is there,
/// in the user's or the system's directory.
fn completion_needed(ctx: &Ctx) -> Option<crate::cli::Shell> {
    let shell = super::completions::from_env(ctx)?;
    if super::completions::system_script(ctx, shell).is_some() {
        return None;
    }
    match super::completions::place(ctx, shell) {
        super::completions::Place::File(p) if !p.exists() => Some(shell),
        _ => None,
    }
}

/// The steps `init` would take now, for `setup` to show.
pub fn preview(ctx: &Ctx, args: &InitArgs) -> Vec<String> {
    let mut plan = Plan {
        portals: portals_needed(ctx),
        ..Plan::default()
    };
    if !args.no_system {
        let mut wanted = Vec::new();
        if let Ok(Some(f)) = system::session_file(ctx) {
            wanted.push(f);
        }
        wanted.extend(system::pam_needed(ctx));
        plan.system = system::needed(ctx, &wanted);
        plan.activate = !system::activated(ctx);
    }
    describe(ctx, &plan)
}

fn describe(ctx: &Ctx, plan: &Plan) -> Vec<String> {
    let t = |p: &std::path::Path| ctx.env.tilde(p);
    let mut s = Vec::new();
    if let Some(old) = &plan.backup_old {
        s.push(format!(
            "move    {} to {}",
            t(&ctx.env.config_path()),
            t(old)
        ));
    }
    if let Some(c) = &plan.config {
        s.push(format!(
            "write   {}  ({})",
            t(&ctx.env.config_path()),
            c.origin
        ));
    }
    if let Some((p, _)) = &plan.host_file {
        s.push(format!("write   {}  (this machine's settings)", t(p)));
    }
    if let Some((p, _)) = &plan.backup_file {
        s.push(format!("write   {}  (backup settings)", t(p)));
    }
    if let Some(p) = &plan.portals {
        s.push(format!("write   {}", t(p)));
    }
    if let Some(shell) = plan.completion
        && let super::completions::Place::File(p) = super::completions::place(ctx, shell)
    {
        s.push(format!("write   {}  ({} completion)", t(&p), shell.name()));
    }
    for (f, replaces) in &plan.system {
        let how = if *replaces { "replace" } else { "install" };
        s.push(format!("{how} {}  (sudo)", f.path));
    }
    if plan.activate {
        match system::display_manager(ctx) {
            Some(dm) => s.push(format!("set     ri3 as your session ({dm})")),
            None => s.push("ask     to start ri3 on TTY 1 from ~/.profile".into()),
        }
    }
    if let Some(r) = &plan.repo {
        s.push(format!("create  {}  (backup repository)", t(r)));
    }
    s
}

fn show_contents(ctx: &Ctx, plan: &Plan) {
    let show = |title: String, text: &str| {
        ctx.ui.say(format!("\n--- {title}"));
        ctx.ui.say(text.trim_end());
    };
    if let Some(c) = &plan.config {
        show(ctx.env.tilde(&ctx.env.config_path()), &c.text);
    }
    if let Some((p, text)) = &plan.host_file {
        show(ctx.env.tilde(p), text);
    }
    if let Some((p, text)) = &plan.backup_file {
        show(ctx.env.tilde(p), text);
    }
    if let Some(p) = &plan.portals {
        show(ctx.env.tilde(p), system::PORTALS);
    }
    for (f, _) in &plan.system {
        show(f.path.to_owned(), &f.content);
    }
}

fn apply(ctx: &Ctx, plan: &Plan, config_path: &std::path::Path) -> Result<()> {
    if let Some(old) = &plan.backup_old {
        std::fs::rename(config_path, old).map_err(|e| ToolError::io("move", config_path, &e))?;
        ctx.ui
            .say(format!("Kept the old config as {}.", ctx.env.tilde(old)));
    }
    if let Some(c) = &plan.config {
        files::write_file(config_path, c.text.as_bytes(), false)?;
        ctx.ui.say(format!("Wrote {}.", ctx.env.tilde(config_path)));
    }
    if let Some((p, text)) = &plan.host_file {
        files::write_file(p, text.as_bytes(), false)?;
    }
    if let Some((p, text)) = &plan.backup_file {
        files::write_file(p, text.as_bytes(), false)?;
    }
    if let Some(p) = &plan.portals {
        files::write_file(p, system::PORTALS.as_bytes(), false)?;
    }
    if let Some(shell) = plan.completion {
        super::completions::install(ctx, shell)?;
    }
    // A failed system step does not stop the rest.
    if !plan.system.is_empty() {
        let files: Vec<SystemFile> = plan.system.iter().map(|(f, _)| f.clone()).collect();
        if let Err(e) = system::install(ctx, &files) {
            ctx.ui
                .warn(format!("{e}; `ri3-tool doctor --fix` tries again"));
        }
    }
    if plan.activate
        && let Err(e) = system::activate(ctx)
    {
        ctx.ui.warn(format!("{e}"));
    }
    if let Some(dir) = &plan.repo {
        create_repo(ctx, dir)?;
    }
    Ok(())
}

/// `git init`, the first backup.
pub fn create_repo(ctx: &Ctx, dir: &std::path::Path) -> Result<Repo> {
    if !crate::repo::git_installed(&ctx.env) {
        return Err(
            ToolError::new("git is not installed, so there is no backup repository")
                .hint("install git, then run `ri3-tool init` again"),
        );
    }
    let mut repo = Repo::new(dir.to_owned(), &ctx.env, ctx.ui.interactive);
    repo.init()?;
    let settings = backup_settings(ctx)?;
    backup::backup(
        ctx,
        &repo,
        &settings,
        &Options {
            message: Some(format!(
                "first backup {}",
                ctx.env.host.as_deref().unwrap_or("")
            )),
            push: true,
            ..Options::default()
        },
    )?;
    ctx.ui.say(format!(
        "Created the backup repository {}.",
        ctx.env.tilde(dir)
    ));
    Ok(repo)
}

/// An existing repository is used as it is, and only checked.
fn check_repo(ctx: &Ctx, dir: &std::path::Path) {
    let repo = Repo::new(dir.to_owned(), &ctx.env, false);
    match repo.raw(&["fsck", "--no-progress", "--connectivity-only"], false) {
        Ok(o) if o.ok() => {}
        Ok(o) => ctx.ui.warn(format!(
            "the backup repository {} has problems: {}",
            ctx.env.tilde(dir),
            o.stderr()
        )),
        Err(e) => ctx.ui.warn(format!("{e}")),
    }
}
