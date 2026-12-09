//! The backup repository, through the `git` program: `git -C <repo> …`
//! with `LC_ALL=C` and a time limit. See `spec/tool.md`, "Files".

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::ctx::Env;
use crate::error::{Result, ToolError};
use crate::proc::{self, Output};

/// Where the backed-up files are in the repository.
pub const FILES: &str = "files";
/// What the backup holds.
pub const MANIFEST: &str = "ri3-backup.toml";
/// The one branch.
pub const BRANCH: &str = "main";
/// The trailer that names the machine of a backup.
pub const HOST_TRAILER: &str = "ri3-host";

const LOCAL: Duration = Duration::from_secs(60);
const NETWORK: Duration = Duration::from_secs(180);

/// A git repository on disk.
#[derive(Clone, Debug)]
pub struct Repo {
    pub dir: PathBuf,
    env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    /// `-c user.name=… -c user.email=…` when the user has no identity.
    identity: Vec<String>,
    /// Questions for credentials may be asked.
    interactive: bool,
    /// An HTTPS token for git's credential helper: user name and token.
    token: Option<(String, String)>,
}

/// One file in a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeFile {
    /// Path under `files/`: `.config/ri3/config.toml`.
    pub rel: String,
    pub executable: bool,
}

/// A backup in the log.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Commit {
    pub id: String,
    pub short: String,
    pub date: String,
    pub message: String,
    pub host: Option<String>,
}

impl Repo {
    pub fn new(dir: PathBuf, env: &Env, interactive: bool) -> Self {
        let mut vars = env.child_env.clone();
        vars.push(("HOME".into(), env.home.clone().into()));
        vars.push(("XDG_CONFIG_HOME".into(), env.config_home.clone().into()));
        Self {
            dir,
            env: vars,
            identity: Vec::new(),
            interactive,
            token: None,
        }
    }

    /// Gives git `token` for HTTPS remotes, through a credential helper
    /// that reads it from the environment, never from a file.
    pub fn set_token(&mut self, user: &str, token: String) {
        self.token = Some((user.to_owned(), token));
    }

    fn command(&self) -> Command {
        let mut c = Command::new("git");
        c.arg("-C").arg(&self.dir);
        for i in &self.identity {
            c.arg("-c").arg(i);
        }
        if let Some((user, token)) = &self.token {
            c.arg("-c").arg("credential.helper=");
            c.arg("-c").arg(format!(
                "credential.helper=!f() {{ test \"$1\" = get && echo username={user} && echo \"password=$RI3_TOOL_TOKEN\"; }}; f"
            ));
            c.env("RI3_TOOL_TOKEN", token);
        }
        c.env("LC_ALL", "C");
        c.env("GIT_PAGER", "cat");
        if !self.interactive {
            c.env("GIT_TERMINAL_PROMPT", "0");
        }
        c.envs(self.env.iter().map(|(k, v)| (k, v)));
        c
    }

    /// Runs `git` with `args`; the output whatever the exit code.
    pub fn raw(&self, args: &[&str], network: bool) -> Result<Output> {
        let mut c = self.command();
        c.args(args);
        proc::run(&mut c, None, if network { NETWORK } else { LOCAL })
    }

    /// Runs `git` with `args` and stdin `input`.
    pub fn raw_input(&self, args: &[&str], input: &[u8]) -> Result<Output> {
        let mut c = self.command();
        c.args(args);
        proc::run(&mut c, Some(input), LOCAL)
    }

    /// Runs `git`; a failure is an error with git's message.
    pub fn git(&self, args: &[&str]) -> Result<String> {
        let out = self.raw(args, false)?;
        check(&out, args)?;
        Ok(out.stdout())
    }

    /// The same for commands that reach the remote.
    pub fn git_net(&self, args: &[&str]) -> Result<String> {
        let out = self.raw(args, true)?;
        check(&out, args)?;
        Ok(out.stdout())
    }

    /// Whether `dir` holds a repository of its own.
    pub fn exists(&self) -> bool {
        self.dir.join(".git").exists()
    }

    /// `git init` on branch `main`, then [`Self::ensure_identity`].
    pub fn init(&mut self) -> Result<()> {
        std::fs::create_dir_all(&self.dir).map_err(|e| ToolError::io("create", &self.dir, &e))?;
        self.git(&["init", "-q"])?;
        self.git(&["symbolic-ref", "HEAD", &format!("refs/heads/{BRANCH}")])?;
        self.ensure_identity()
    }

    /// Without a user name and email in git's config, commits use
    /// `ri3-tool` and the host name, so a first backup never fails.
    pub fn ensure_identity(&mut self) -> Result<()> {
        if !self.exists() {
            return Ok(());
        }
        let email = self.raw(&["config", "--get", "user.email"], false)?;
        let name = self.raw(&["config", "--get", "user.name"], false)?;
        self.identity.clear();
        if !email.ok() || email.stdout().trim().is_empty() {
            self.identity.push("user.email=ri3-tool@localhost".into());
        }
        if !name.ok() || name.stdout().trim().is_empty() {
            self.identity.push("user.name=ri3-tool".into());
        }
        Ok(())
    }

    /// Whether there is a first commit.
    pub fn has_commits(&self) -> bool {
        self.raw(&["rev-parse", "--verify", "-q", "HEAD"], false)
            .is_ok_and(|o| o.ok())
    }

    /// The commit `rev` names, or an error that says so.
    pub fn resolve(&self, rev: &str) -> Result<String> {
        let spec = format!("{rev}^{{commit}}");
        let out = self.raw(&["rev-parse", "--verify", "-q", &spec], false)?;
        if !out.ok() {
            return Err(ToolError::new(format!("`{rev}` is not a backup"))
                .hint("`ri3-tool log` lists them"));
        }
        Ok(out.stdout().trim().to_owned())
    }

    /// The files under `files/` in `rev`.
    pub fn files_at(&self, rev: &str) -> Result<Vec<TreeFile>> {
        let out = self.git(&["ls-tree", "-r", "-z", "--full-tree", rev, "--", FILES])?;
        Ok(out
            .split('\0')
            .filter_map(|entry| {
                let (meta, path) = entry.split_once('\t')?;
                let mode = meta.split(' ').next()?;
                let rel = path.strip_prefix(FILES)?.strip_prefix('/')?;
                Some(TreeFile {
                    rel: rel.to_owned(),
                    executable: mode == "100755",
                })
            })
            .collect())
    }

    /// A file's content in `rev`; `None` when it is not there.
    pub fn show(&self, rev: &str, rel: &str) -> Result<Option<Vec<u8>>> {
        let spec = format!("{rev}:{FILES}/{rel}");
        let out = self.raw(&["cat-file", "blob", &spec], false)?;
        Ok(out.ok().then_some(out.stdout))
    }

    /// Writes the files of `rev` under `dest` (`dest/files/…`) without
    /// touching the repository's index or working tree.
    pub fn export(&self, rev: &str, dest: &Path) -> Result<()> {
        std::fs::create_dir_all(dest).map_err(|e| ToolError::io("create", dest, &e))?;
        let index = dest.join(".index");
        let mut prefix = dest.display().to_string();
        prefix.push('/');
        let run = |args: &[&str]| -> Result<()> {
            let mut c = self.command();
            c.env("GIT_INDEX_FILE", &index).args(args);
            let out = proc::run(&mut c, None, LOCAL)?;
            check(&out, args)
        };
        run(&["read-tree", rev])?;
        run(&["checkout-index", "-a", "-f", &format!("--prefix={prefix}")])?;
        let _ = std::fs::remove_file(&index);
        Ok(())
    }

    /// Stages everything; whether anything is to commit.
    pub fn stage_all(&self) -> Result<bool> {
        self.git(&["add", "-A"])?;
        let status = self.git(&["status", "--porcelain", "-z"])?;
        Ok(!status.is_empty())
    }

    /// Commits what is staged, with the host as a trailer.
    pub fn commit(&self, message: &str, host: Option<&str>) -> Result<()> {
        let mut msg = message.to_owned();
        if let Some(h) = host {
            msg.push_str(&format!("\n\n{HOST_TRAILER}: {h}\n"));
        }
        let out = self.raw_input(&["commit", "-q", "--no-verify", "-F", "-"], msg.as_bytes())?;
        check(&out, &["commit"])
    }

    /// The backups, newest first; `path` limits them to one file.
    pub fn log(
        &self,
        range: Option<&str>,
        path: Option<&str>,
        max: Option<usize>,
    ) -> Result<Vec<Commit>> {
        if !self.has_commits() {
            return Ok(Vec::new());
        }
        let format = format!(
            "--format=%H%x1f%h%x1f%ad%x1f%s%x1f%(trailers:key={HOST_TRAILER},valueonly,separator=%x2C)%x1e"
        );
        let max_arg = max.map(|m| format!("-n{m}"));
        let mut args = vec!["log", "--date=format:%Y-%m-%d %H:%M", &format];
        if let Some(m) = &max_arg {
            args.push(m);
        }
        args.push(range.unwrap_or("HEAD"));
        let file_arg = path.map(|p| format!("{FILES}/{p}"));
        if let Some(f) = &file_arg {
            args.push("--");
            args.push(f);
        }
        let out = self.git(&args)?;
        Ok(out
            .split('\x1e')
            .filter_map(|rec| {
                let mut f = rec.trim_start_matches('\n').split('\x1f');
                let id = f.next()?.to_owned();
                if id.is_empty() {
                    return None;
                }
                Some(Commit {
                    id,
                    short: f.next()?.to_owned(),
                    date: f.next()?.to_owned(),
                    message: f.next()?.to_owned(),
                    host: f
                        .next()
                        .map(|h| h.trim().to_owned())
                        .filter(|h| !h.is_empty()),
                })
            })
            .collect())
    }

    /// Files under `files/` that differ between two commits:
    /// `(status letter, path under files/)`.
    pub fn changed(&self, from: &str, to: &str) -> Result<Vec<(char, String)>> {
        let out = self.git(&[
            "diff",
            "--name-status",
            "--no-renames",
            "-z",
            from,
            to,
            "--",
            FILES,
        ])?;
        let mut parts = out.split('\0');
        let mut list = Vec::new();
        while let (Some(status), Some(path)) = (parts.next(), parts.next()) {
            let Some(c) = status.chars().next() else {
                break;
            };
            if let Some(rel) = path.strip_prefix(FILES).and_then(|p| p.strip_prefix('/')) {
                list.push((c, rel.to_owned()));
            }
        }
        Ok(list)
    }

    /// The URL of `origin`, if set.
    pub fn origin(&self) -> Option<String> {
        let out = self.raw(&["remote", "get-url", "origin"], false).ok()?;
        out.ok().then(|| out.stdout().trim().to_owned())
    }

    /// Makes `origin` be `url`, or removes it for `None`.
    pub fn set_origin(&self, url: Option<&str>) -> Result<()> {
        match (self.origin(), url) {
            (Some(old), Some(new)) if old == new => Ok(()),
            (Some(_), Some(new)) => self.git(&["remote", "set-url", "origin", new]).map(drop),
            (None, Some(new)) => self.git(&["remote", "add", "origin", new]).map(drop),
            (Some(_), None) => self.git(&["remote", "remove", "origin"]).map(drop),
            (None, None) => Ok(()),
        }
    }

    /// Pushes `main` to `origin`.
    pub fn push(&self) -> Result<PushResult> {
        let out = self.raw(&["push", "-q", "-u", "origin", BRANCH], true)?;
        if out.ok() {
            return Ok(PushResult::Pushed);
        }
        let err = out.stderr();
        if err.contains("[rejected]")
            || err.contains("non-fast-forward")
            || err.contains("fetch first")
        {
            Ok(PushResult::Behind)
        } else {
            Ok(PushResult::Failed(first_line(&err)))
        }
    }

    /// Commits not pushed yet; `None` without an upstream.
    pub fn unpushed(&self) -> Option<usize> {
        let out = self
            .raw(&["rev-list", "--count", "@{u}..HEAD"], false)
            .ok()?;
        out.ok().then(|| out.stdout().trim().parse().ok()).flatten()
    }

    /// Commits on the remote not here yet, after a fetch; `None` without
    /// an upstream.
    pub fn waiting(&self) -> Option<Vec<Commit>> {
        let has_upstream = self
            .raw(&["rev-parse", "--verify", "-q", "@{u}"], false)
            .is_ok_and(|o| o.ok());
        if !has_upstream {
            return None;
        }
        self.log(Some("HEAD..@{u}"), None, None).ok()
    }

    /// Whether `path` is inside this repository's directory.
    pub fn contains(&self, path: &Path) -> bool {
        path.starts_with(&self.dir)
    }
}

/// What a push did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushResult {
    Pushed,
    /// Another machine pushed first.
    Behind,
    Failed(String),
}

fn first_line(s: &str) -> String {
    s.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("git failed")
        .trim()
        .to_owned()
}

fn check(out: &Output, args: &[&str]) -> Result<()> {
    if out.ok() {
        return Ok(());
    }
    let what = args.first().copied().unwrap_or("git");
    let err = out.stderr();
    let msg = if err.is_empty() {
        format!("git {what} failed")
    } else {
        format!(
            "git {what}: {}",
            err.lines().take(4).collect::<Vec<_>>().join("\n  ")
        )
    };
    Err(ToolError::new(msg))
}

/// Whether `git` is installed.
pub fn git_installed(env: &Env) -> bool {
    env.which("git").is_some()
}
