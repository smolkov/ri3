//! `status`: files changed since the last backup, and with a remote,
//! the backups of other machines waiting for `sync`.

use std::collections::BTreeMap;

use super::{backup_settings, open_repo, plan};
use crate::ctx::Ctx;
use crate::error::{EXIT_FOUND, Result};
use crate::files;

pub fn run(ctx: &Ctx) -> Result<u8> {
    let settings = backup_settings(ctx);
    let repo = open_repo(ctx, &settings)?;
    let sel = files::select(&ctx.env, &settings, &[]);
    let changes = plan(&ctx.env, &sel.files, &repo.dir);
    let mut waiting: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(remote) = &settings.remote {
        repo.set_origin(Some(remote))?;
        match repo.raw(&["fetch", "-q", "origin"], true) {
            Ok(o) if o.ok() => {}
            Ok(o) => ctx
                .ui
                .warn(format!("cannot fetch from {remote}: {}", o.stderr())),
            Err(e) => ctx.ui.warn(format!("cannot fetch from {remote}: {e}")),
        }
        for c in repo.waiting().unwrap_or_default() {
            let host = c.host.unwrap_or_else(|| "another machine".into());
            *waiting.entry(host).or_default() += 1;
        }
    }
    if ctx.ui.json {
        let v = serde_json::json!({"changes": changes, "to_sync": waiting});
        ctx.ui
            .print(&serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        if changes.is_empty() {
            ctx.ui.say("No changes since the last backup.");
        }
        super::print_changes(ctx, &changes);
        for (host, n) in &waiting {
            ctx.ui.say(format!("{n} to sync from {host}"));
        }
    }
    Ok(if changes.is_empty() { 0 } else { EXIT_FOUND })
}
