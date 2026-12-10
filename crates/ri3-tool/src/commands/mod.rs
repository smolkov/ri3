//! The commands, and what several of them share.

pub mod add;
pub mod backup;
pub mod completions;
pub mod diff;
pub mod init;
pub mod list;
pub mod log;
pub mod login;
pub mod remote;
pub mod restore;
pub mod setup;
pub mod status;
pub mod sync;

use std::io::Write as _;
use std::path::{Path, PathBuf};

use ri3_core::config::{Backup, Config, ConfigError};

use crate::ctx::{Ctx, Env};
use crate::error::{Result, ToolError};
use crate::files::{self, Entry};
use crate::repo::{FILES, MANIFEST, Repo};

/// The backup settings from `backup.toml`; an error when it has one, or
/// when the config still has a `[backup]` section.
pub fn backup_settings(ctx: &Ctx) -> Result<Backup> {
    crate::backup_file::load(&ctx.env).map(|(b, _)| b)
}

/// The repository's directory.
pub fn repo_dir(env: &Env, backup: &Backup) -> PathBuf {
    match &backup.repository {
        Some(r) => env.expand(r),
        None => env.data_home.join("ri3").join("backup"),
    }
}

/// The repository, which must exist.
pub fn open_repo(ctx: &Ctx, backup: &Backup) -> Result<Repo> {
    if !crate::repo::git_installed(&ctx.env) {
        return Err(ToolError::new("git is not installed")
            .hint("install git with the package manager, such as `sudo apt install git`"));
    }
    let mut repo = Repo::new(repo_dir(&ctx.env, backup), &ctx.env, ctx.ui.interactive);
    if !repo.exists() {
        return Err(ToolError::new(format!(
            "there is no backup repository at {}",
            ctx.env.tilde(&repo.dir)
        ))
        .hint("`ri3-tool init` creates it, `ri3-tool setup <remote>` clones one"));
    }
    repo.ensure_identity()?;
    Ok(repo)
}

/// The paths taken with `backup --allow`, kept in the manifest.
pub fn allowed(repo: &Repo) -> Vec<String> {
    let text = std::fs::read_to_string(repo.dir.join(MANIFEST)).unwrap_or_default();
    let Ok(v) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    v.get("allow")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Gives `repo` the stored token when `url` is HTTPS on GitHub or the
/// GitLab server, so git can push without asking.
pub fn credentials(ctx: &Ctx, settings: &Backup, repo: &mut Repo, url: &str) {
    use crate::cli::ForgeKind;
    let gitlab = format!("{}/", crate::forge::gitlab_url(settings));
    let (kind, user) = if url.starts_with("https://github.com/") {
        (ForgeKind::Github, "x-access-token")
    } else if url.starts_with(&gitlab) {
        (ForgeKind::Gitlab, "oauth2")
    } else {
        return;
    };
    if let Ok(Some(t)) = crate::forge::token(&ctx.env, settings, kind) {
        repo.set_token(user, t);
    }
}

/// The config with this machine's host file, as `reload` checks it.
pub fn check_config(env: &Env) -> Result<Config, ConfigError> {
    Config::load_for_host(&env.config_path(), env.host.as_deref())
}

/// The date and time now, local: `2026-12-08 14:03`.
pub fn now() -> String {
    let mut c = std::process::Command::new("date");
    c.arg("+%Y-%m-%d %H:%M");
    match crate::proc::run(&mut c, None, std::time::Duration::from_secs(5)) {
        Ok(o) if o.ok() => o.stdout().trim().to_owned(),
        _ => utc_now(),
    }
}

/// The date now, for file names: `2026-12-08`.
pub fn today() -> String {
    now().split(' ').next().unwrap_or_default().to_owned()
}

fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let (y, m, d) = civil(days);
    let rem = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60
    )
}

/// Days since 1970-01-01 to a date (Howard Hinnant's algorithm).
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Appends a line to `$XDG_STATE_HOME/ri3/tool.log`. Failing to is not
/// an error.
pub fn log_action(env: &Env, text: &str) {
    let dir = env.state_home.join("ri3");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("tool.log"))
    {
        let _ = writeln!(f, "{} {text}", now());
    }
}

/// Sends `reload` to `ri3` when its socket exists. `None` when no session
/// runs.
pub fn reload(env: &Env) -> Option<Result<()>> {
    let sock = env.ipc_socket()?;
    Some(crate::ipc::command(&sock, "reload"))
}

/// Checks the config; when valid and the session runs, reloads it.
/// Says what happened.
pub fn check_and_reload(ctx: &Ctx) {
    match check_config(&ctx.env) {
        Err(e) => ctx.ui.warn(format!(
            "the ri3 config has an error, so ri3 was not reloaded: {e}\n  \
             fix it, or `ri3-tool restore` an older backup"
        )),
        Ok(_) => match reload(&ctx.env) {
            None => {}
            Some(Ok(())) => ctx.ui.say("ri3 reloaded the config."),
            Some(Err(e)) => ctx.ui.warn(format!("ri3 did not reload: {e}")),
        },
    }
}

/// A directory removed when dropped.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(what: &str) -> Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ri3-tool-{what}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| ToolError::io("create", &dir, &e))?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One file that differs.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Change {
    /// `M`, `A` (live, not in the backup) or `D` (in the backup, not live).
    pub kind: char,
    /// Under `$HOME`.
    pub rel: String,
}

/// The files under `dir/files/`, as rels.
pub fn files_in(dir: &Path) -> Vec<String> {
    let base = dir.join(FILES);
    let mut out = Vec::new();
    walk_rel(&base, &base, &mut out);
    out.sort();
    out
}

fn walk_rel(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk_rel(base, &p, out);
        } else if let Some(rel) = p.strip_prefix(base).ok().and_then(|r| r.to_str()) {
            out.push(rel.to_owned());
        }
    }
}

/// Whether the live file and the backed-up one differ, in content or
/// executable bit.
pub fn differs(live: &Path, backed: &Path) -> bool {
    match (std::fs::read(live), std::fs::read(backed)) {
        (Ok(a), Ok(b)) => a != b || files::executable(live) != files::executable(backed),
        _ => true,
    }
}

/// What differs between the selected live files and the files under
/// `base/files/` (a working tree or an export).
pub fn plan(env: &Env, selected: &[Entry], base: &Path) -> Vec<Change> {
    let mut out = Vec::new();
    let backed = files_in(base);
    for e in selected {
        let b = base.join(FILES).join(&e.rel);
        if !b.exists() {
            out.push(Change {
                kind: 'A',
                rel: e.rel.clone(),
            });
        } else if differs(&e.live, &b) {
            out.push(Change {
                kind: 'M',
                rel: e.rel.clone(),
            });
        }
    }
    for rel in backed {
        if files::is_other_host_file(env, &rel) || selected.iter().any(|e| e.rel == rel) {
            continue;
        }
        out.push(Change { kind: 'D', rel });
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

/// Turns what the user typed (`~/.config/ri3/config.toml`, an absolute path,
/// or `.config/ri3/config.toml`) into a rel.
pub fn rel_arg(env: &Env, arg: &str) -> Result<String> {
    let p = if arg.starts_with('~') || arg.starts_with('/') {
        env.expand(arg)
    } else if let Ok(cwd) = std::env::current_dir()
        && cwd.join(arg).exists()
        && cwd.join(arg).starts_with(&env.home)
    {
        cwd.join(arg)
    } else {
        env.home.join(arg)
    };
    let rel = files::rel_of(env, &p)
        .ok_or_else(|| ToolError::new(format!("`{arg}` is not under your home directory")))?;
    Ok(rel.trim_end_matches('/').to_owned())
}

/// Whether `rel` is one of `wanted` or inside one of them.
pub fn wanted(rel: &str, wanted: &[String]) -> bool {
    wanted.is_empty()
        || wanted
            .iter()
            .any(|w| rel == w || rel.starts_with(&format!("{w}/")))
}

/// The letter of a state, in its color.
pub fn letter(ctx: &Ctx, kind: char) -> String {
    use crate::ctx::Color;
    let color = match kind {
        'A' => Color::Green,
        'D' => Color::Red,
        'P' => Color::Cyan,
        _ => Color::Yellow,
    };
    ctx.ui.paint(&kind.to_string(), color)
}

/// Prints `changes` as `M  ~/.config/…` lines.
pub fn print_changes(ctx: &Ctx, changes: &[Change]) {
    for c in changes {
        ctx.ui.say(format!("{}  ~/{}", letter(ctx, c.kind), c.rel));
    }
}
