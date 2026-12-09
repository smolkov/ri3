//! `import`: turn an i3 or sway config into a `ri3` config. See
//! `spec/tool.md`, "import".

pub mod lexer;
pub mod map;

use std::path::{Path, PathBuf};

use crate::cli::{ImportArgs, Source};
use crate::commands::{self, backup_settings, repo_dir, today};
use crate::ctx::{Ctx, Env};
use crate::error::{Result, ToolError};
use crate::files;

pub use map::Report;

/// The result of an import.
pub struct Imported {
    pub config: String,
    /// The host file's text; empty when the source has no machine
    /// settings.
    pub host: String,
    pub report: Report,
    pub source: PathBuf,
}

/// The first config of `source` that exists.
pub fn find_source(env: &Env, source: Source) -> Option<PathBuf> {
    let candidates: Vec<PathBuf> = match source {
        Source::I3 => vec![
            env.config_home.join("i3/config"),
            env.home.join(".i3/config"),
        ],
        Source::Sway => vec![env.config_home.join("sway/config")],
    };
    candidates.into_iter().find(|p| p.is_file())
}

/// Reads and converts `path`, checked like `reload`.
pub fn convert(env: &Env, source: Source, path: &Path) -> Result<Imported> {
    let src = lexer::read(env, path)?;
    let out = map::map(&src, source, path);
    let header = format!(
        "# Imported from {} by ri3-tool on {}.\n\
         # Each entry names its source line; `ri3-tool import --help` says more.\n",
        env.tilde(path),
        today()
    );
    let (config, host) = map::render(&out, &header);
    map::check(&config, &host).map_err(|e| {
        ToolError::new(format!("the imported config does not load: {e}")).hint(
            "nothing was written; the entry named is the one to fix in the source, or report it",
        )
    })?;
    Ok(Imported {
        config,
        host,
        report: out.report,
        source: path.to_owned(),
    })
}

fn print_report(ctx: &Ctx, r: &Report) {
    if ctx.ui.json {
        ctx.ui
            .print(&serde_json::to_string_pretty(r).unwrap_or_default());
        return;
    }
    ctx.ui.say(format!(
        "{} converted, {} rewritten, {} commented out, {} dropped.",
        r.converted, r.rewritten, r.commented_out, r.dropped
    ));
    for n in &r.notes {
        ctx.ui
            .say(format!("{}:{}: {}: {}", n.file, n.line, n.what, n.why));
    }
}

pub fn run(ctx: &Ctx, args: &ImportArgs) -> Result<u8> {
    let path = match &args.path {
        Some(p) => p.clone(),
        None => find_source(&ctx.env, args.from).ok_or_else(|| {
            ToolError::new(format!("no {} config found", args.from.name())).hint(format!(
                "name it: `ri3-tool import {} <path>`",
                args.from.name()
            ))
        })?,
    };
    let imported = convert(&ctx.env, args.from, &path)?;
    if args.stdout {
        ctx.ui.print(imported.config.trim_end());
        if !imported.host.is_empty() {
            ctx.ui.print("\n# ---- the host file ----");
            ctx.ui.print(imported.host.trim_end());
        }
        return Ok(0);
    }
    if ctx.ui.dry_run {
        print_report(ctx, &imported.report);
        return Ok(0);
    }
    let config_path = ctx.env.config_path();
    let host_path = ctx.env.host_path();
    let replaced = if !config_path.exists() {
        files::write_file(&config_path, imported.config.as_bytes(), false)?;
        ctx.ui
            .say(format!("Wrote {}.", ctx.env.tilde(&config_path)));
        true
    } else if args.replace {
        keep_old(ctx, &config_path)?;
        files::write_file(&config_path, imported.config.as_bytes(), false)?;
        ctx.ui
            .say(format!("Replaced {}.", ctx.env.tilde(&config_path)));
        true
    } else {
        let side = config_path.with_file_name("config.imported");
        files::write_file(&side, imported.config.as_bytes(), false)?;
        ctx.ui.say(format!(
            "A config exists, so the import is in {}. The difference:",
            ctx.env.tilde(&side)
        ));
        show_diff(ctx, &config_path, &side);
        ctx.ui.say("`--replace` puts it in place of the config.");
        false
    };
    if !imported.host.is_empty()
        && let Some(h) = &host_path
    {
        let target = if replaced && !h.exists() {
            h.clone()
        } else {
            h.with_extension("toml.imported")
        };
        files::write_file(&target, imported.host.as_bytes(), false)?;
        ctx.ui.say(format!(
            "Wrote the displays and devices to {}.",
            ctx.env.tilde(&target)
        ));
    }
    print_report(ctx, &imported.report);
    if replaced && let Some(Err(e)) = commands::reload(&ctx.env) {
        ctx.ui.warn(format!("ri3 did not reload: {e}"));
    }
    Ok(0)
}

/// Before `--replace`: a backup when a repository exists, else the old
/// config moved to `config.<date>.bak`.
fn keep_old(ctx: &Ctx, config: &Path) -> Result<()> {
    let settings = backup_settings(ctx)?;
    if repo_dir(&ctx.env, &settings).join(".git").exists() {
        let repo = commands::open_repo(ctx, &settings)?;
        commands::backup::backup(
            ctx,
            &repo,
            &settings,
            &commands::backup::Options {
                message: Some("before import".into()),
                ..Default::default()
            },
        )?;
        return Ok(());
    }
    let bak = config.with_file_name(format!("config.{}.bak", today()));
    std::fs::rename(config, &bak).map_err(|e| ToolError::io("move", config, &e))?;
    ctx.ui
        .say(format!("Kept the old config as {}.", ctx.env.tilde(&bak)));
    Ok(())
}

fn show_diff(ctx: &Ctx, a: &Path, b: &Path) {
    let mut c = std::process::Command::new("git");
    c.args(["diff", "--no-index", "--color=never"])
        .arg(a)
        .arg(b);
    match crate::proc::run(&mut c, None, std::time::Duration::from_secs(20)) {
        Ok(o) => ctx.ui.say(o.stdout().trim_end()),
        Err(_) => ctx
            .ui
            .say(format!("  diff {} {}", a.display(), b.display())),
    }
}
