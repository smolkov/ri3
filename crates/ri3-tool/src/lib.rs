//! `ri3-tool`: sets `ri3` up on a machine, imports i3 and sway configs,
//! keeps the desktop config in git, shares it between machines, and
//! finds and repairs what keeps `ri3` from working.
//! See `spec/tool.md` and RFC 0011.

pub mod backup_file;
pub mod cli;
pub mod commands;
pub mod complete;
pub mod ctx;
pub mod doctor;
pub mod error;
pub mod files;
pub mod forge;
pub mod import;
pub mod ipc;
pub mod keyring;
pub mod packages;
pub mod proc;
pub mod repo;
pub mod system;

use cli::{BackupAction, Cli, Command};
use ctx::Ctx;
use error::Result;

/// Runs a parsed command line; the exit code on success.
pub fn run(cli: &Cli, ctx: &Ctx) -> Result<u8> {
    use commands as c;
    // The config's old name, `config`, before any command reads it.
    if !ctx.ui.dry_run {
        let path = ctx.env.config_path();
        if let Some(old) = ri3_core::config::rename_old(&path)? {
            ctx.ui.say(format!(
                "Renamed {} to {}.",
                ctx.env.tilde(&old),
                ctx.env.tilde(&path)
            ));
        }
    }
    match &cli.command {
        Command::Init(a) => c::init::run(ctx, a),
        Command::Import(a) => import::run(ctx, a),
        Command::Backup(a) => match &a.action {
            None => c::backup::run(ctx, a),
            Some(BackupAction::Add(x)) => c::add::run(ctx, x, c::add::Action::Add),
            Some(BackupAction::List(x)) => c::list::run(ctx, x),
            Some(BackupAction::Remove(x)) => c::add::run(ctx, &x.into(), c::add::Action::Remove),
        },
        Command::Status => c::status::run(ctx),
        Command::Diff(a) => c::diff::run(ctx, a),
        Command::Log(a) => c::log::run(ctx, a),
        Command::Restore(a) => c::restore::run(ctx, a),
        Command::Sync(a) => c::sync::run(ctx, a),
        Command::Setup(a) => c::setup::run(ctx, a),
        Command::Remote(a) => c::remote::run(ctx, a),
        Command::Login(a) => c::login::run(ctx, a),
        Command::Doctor(a) => doctor::run(ctx, a),
        Command::Completions(a) => c::completions::run(ctx, a),
    }
}
