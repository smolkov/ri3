//! `log`: the backups, newest first.

use super::{backup_settings, open_repo, rel_arg};
use crate::cli::LogArgs;
use crate::ctx::{Color, Ctx};
use crate::error::Result;

pub fn run(ctx: &Ctx, args: &LogArgs) -> Result<u8> {
    let settings = backup_settings(ctx)?;
    let repo = open_repo(ctx, &settings)?;
    let rel = args
        .path
        .as_deref()
        .map(|p| rel_arg(&ctx.env, p))
        .transpose()?;
    let commits = repo.log(None, rel.as_deref(), None)?;
    if ctx.ui.json {
        ctx.ui
            .print(&serde_json::to_string_pretty(&commits).unwrap_or_default());
        return Ok(0);
    }
    if commits.is_empty() {
        ctx.ui.say("No backups yet.");
    }
    for c in commits {
        ctx.ui.say(format!(
            "{}  {}  {}",
            ctx.ui.paint(&c.short, Color::Yellow),
            c.date,
            c.message
        ));
    }
    Ok(0)
}
