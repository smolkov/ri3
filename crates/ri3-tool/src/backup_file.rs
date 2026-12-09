//! `backup.toml`, the settings of the backup next to the config: reading
//! it, writing it, and moving a `[backup]` section out of the config.
//! See `spec/tool.md`, "Configuration".

use ri3_core::config::Backup;
use ri3_core::config::backup::{self, FILE_HEADER};
use ri3_core::config::edit::{self, Edit};

use crate::ctx::{Ctx, Env};
use crate::error::{Result, ToolError};
use crate::files;

/// A file's text; a missing file is `None`.
fn read(path: &std::path::Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(ToolError::io("read", path, &e)),
    }
}

/// Stops when the config still has a `[backup]` section: it is no
/// longer read, and the defaults in its place would back up less.
pub fn guard(env: &Env) -> Result<()> {
    let text = read(&env.config_path())?.unwrap_or_default();
    if backup::config_has_section(&text) {
        return Err(ToolError::new(format!(
            "the config still has [backup]; the backup settings are read from {} now",
            env.tilde(&env.backup_path())
        ))
        .hint("`ri3-tool doctor config --fix` moves it there"));
    }
    Ok(())
}

/// The settings with their warnings; a missing file is the defaults.
pub fn load(env: &Env) -> Result<(Backup, Vec<String>)> {
    guard(env)?;
    let path = env.backup_path();
    let text = read(&path)?.unwrap_or_default();
    backup::parse_file_warnings(&text).map_err(|e| {
        ToolError::new(format!("{}: {e}", env.tilde(&path)))
            .hint("fix the line named, then run the command again")
    })
}

/// The settings for shell completion: never an error, the defaults
/// instead.
pub fn quiet(env: &Env) -> Backup {
    let text = std::fs::read_to_string(env.backup_path()).unwrap_or_default();
    backup::parse_file(&text).unwrap_or_default()
}

/// The text of `backup.toml` to edit; a missing file starts with its
/// header line.
pub fn text(env: &Env) -> Result<String> {
    guard(env)?;
    Ok(read(&env.backup_path())?.unwrap_or_else(|| FILE_HEADER.to_owned()))
}

/// Makes `edits` in `backup.toml`; the result is checked before it is
/// written. `ri3` does not read the file: nothing to reload.
pub fn change(env: &Env, edits: &[Edit]) -> Result<Backup> {
    let old = text(env)?;
    let new = edit::apply(&old, edits)?;
    let path = env.backup_path();
    let settings = backup::parse_file(&new)
        .map_err(|e| ToolError::new(format!("{}: {e}", env.tilde(&path))))?;
    if new != old || !path.exists() {
        files::write_file(&path, new.as_bytes(), false)?;
    }
    Ok(settings)
}

/// What [`move_section`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// The config has no `[backup]`.
    Nothing,
    /// Written to `backup.toml`, new or without a `[backup]` before.
    Moved,
    /// `backup.toml` had its own `[backup]`; the config's was dropped.
    Dropped,
}

/// Moves the config's `[backup]` section, with its comments, into
/// `backup.toml`. A `backup.toml` that has its own `[backup]` keeps it,
/// and the config's is dropped, after a question `--yes` does not answer
/// when the two differ. The caller reloads `ri3`.
pub fn move_section(ctx: &Ctx) -> Result<Moved> {
    let env = &ctx.env;
    let config_path = env.config_path();
    let path = env.backup_path();
    let Some(config) = read(&config_path)? else {
        return Ok(Moved::Nothing);
    };
    if !backup::config_has_section(&config) {
        return Ok(Moved::Nothing);
    }
    let (new_config, section) = backup::cut_section(&config).map_err(|e| {
        ToolError::new(format!("{}: {e}", env.tilde(&config_path)))
            .hint("move the [backup] section into backup.toml by hand")
    })?;
    let old = read(&path)?;
    let (new, moved) = match &old {
        Some(t) if backup::config_has_section(t) => {
            if backup::parse_file(t).ok() != backup::parse_file(&section).ok() {
                ctx.ui.say(format!(
                    "{} has [backup] already; the config's differs:",
                    env.tilde(&path)
                ));
                ctx.ui.say(crate::system::line_diff(t, &section).trim_end());
                if !ctx.ui.dry_run && !ctx.ui.ask_strict("Drop the config's [backup]?") {
                    return Err(ToolError::new("nothing changed").hint(format!(
                        "merge the config's [backup] into {} by hand",
                        env.tilde(&path)
                    )));
                }
            }
            (t.clone(), Moved::Dropped)
        }
        Some(t) if t.trim().is_empty() => (format!("{FILE_HEADER}\n{section}"), Moved::Moved),
        Some(t) => (format!("{}\n\n{section}", t.trim_end()), Moved::Moved),
        None => (format!("{FILE_HEADER}\n{section}"), Moved::Moved),
    };
    if let Err(e) = backup::parse_file(&new) {
        ctx.ui.warn(format!(
            "the moved [backup] has an error, fix it in {}: {e}",
            env.tilde(&path)
        ));
    }
    if ctx.ui.dry_run {
        ctx.ui
            .say(format!("Would change {}:", env.tilde(&config_path)));
        ctx.ui
            .say(crate::system::line_diff(&config, &new_config).trim_end());
        if moved == Moved::Moved {
            ctx.ui.say(format!("Would write {}:", env.tilde(&path)));
            let before = old.as_deref().unwrap_or_default();
            ctx.ui
                .say(crate::system::line_diff(before, &new).trim_end());
        }
        return Ok(moved);
    }
    if moved == Moved::Moved {
        files::write_file(&path, new.as_bytes(), false)?;
    }
    if let Err(e) = files::write_file(&config_path, new_config.as_bytes(), false) {
        if moved == Moved::Moved {
            let undo = match &old {
                Some(t) => files::write_file(&path, t.as_bytes(), false),
                None => std::fs::remove_file(&path).map_err(|e| ToolError::io("remove", &path, &e)),
            };
            if let Err(u) = undo {
                ctx.ui
                    .warn(format!("putting {} back failed: {u}", env.tilde(&path)));
            }
        }
        return Err(e);
    }
    Ok(moved)
}

/// The host file, when it has a `[backup]` section; `ri3-tool` never
/// reads it there.
pub fn host_file_with_section(env: &Env) -> Option<std::path::PathBuf> {
    let h = env.host_path()?;
    let text = std::fs::read_to_string(&h).ok()?;
    backup::config_has_section(&text).then_some(h)
}
