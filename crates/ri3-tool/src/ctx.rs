//! What a command works with: the user's directories, the questions and
//! output, and how system commands run. Tests build one on a temp home.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::cli::Common;
use crate::error::{Result, ToolError};

/// How commands outside `$HOME` run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemMode {
    /// They run.
    Real,
    /// They are recorded and never run (tests).
    Record,
}

/// The user's directories and the machine.
#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    pub config_home: PathBuf,
    pub data_home: PathBuf,
    pub state_home: PathBuf,
    pub runtime_dir: Option<PathBuf>,
    /// `$PATH`, split.
    pub path: Vec<PathBuf>,
    /// The host name, as `ri3` takes it.
    pub host: Option<String>,
    pub shell: Option<String>,
    /// `$RI3_SOCK`.
    pub socket: Option<PathBuf>,
    /// `/`, or a test's directory holding `etc/` and `usr/`.
    pub root: PathBuf,
    /// The current directory, for relative paths the user types.
    pub cwd: PathBuf,
    pub uid: Option<u32>,
    pub system: SystemMode,
    /// Environment for child processes, such as `git`.
    pub child_env: Vec<(OsString, OsString)>,
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

impl Env {
    /// The environment of this process.
    pub fn from_process() -> Result<Self> {
        let home = var("HOME").ok_or_else(|| ToolError::new("$HOME is not set"))?;
        let path = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        Ok(Self {
            config_home: var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            data_home: var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")),
            state_home: var("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local/state")),
            runtime_dir: var("XDG_RUNTIME_DIR"),
            path,
            host: ri3_core::config::host::host_name(),
            shell: std::env::var("SHELL").ok().filter(|s| !s.is_empty()),
            socket: var(ri3_core::ipc::SOCKET_ENV),
            root: PathBuf::from("/"),
            cwd: std::env::current_dir().unwrap_or_else(|_| home.clone()),
            uid: current_uid(),
            system: SystemMode::Real,
            child_env: Vec::new(),
            home,
        })
    }

    /// A home at `home` for tests: everything inside it, no system.
    pub fn for_test(home: &Path, host: &str) -> Self {
        let path = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        Self {
            home: home.to_owned(),
            config_home: home.join(".config"),
            data_home: home.join(".local/share"),
            state_home: home.join(".local/state"),
            runtime_dir: Some(home.join("run")),
            path,
            host: Some(host.to_owned()),
            shell: Some("/bin/bash".into()),
            socket: None,
            root: home.join("root"),
            cwd: home.to_owned(),
            uid: current_uid(),
            system: SystemMode::Record,
            child_env: vec![
                ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
                ("GIT_CONFIG_GLOBAL".into(), home.join(".gitconfig").into()),
            ],
        }
    }

    /// `$XDG_CONFIG_HOME/ri3/config.toml`.
    pub fn config_path(&self) -> PathBuf {
        self.config_home
            .join("ri3")
            .join(ri3_core::config::FILE_NAME)
    }

    /// `backup.toml`, next to the config.
    pub fn backup_path(&self) -> PathBuf {
        ri3_core::config::backup::path(&self.config_path())
    }

    /// This machine's host file; `None` without a host name.
    pub fn host_path(&self) -> Option<PathBuf> {
        let h = self.host.as_deref()?;
        Some(ri3_core::config::host::host_path(&self.config_path(), h))
    }

    /// `path` under the test root, or itself.
    pub fn sys(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    /// `~/…` expanded; other paths as they are.
    pub fn expand(&self, path: &str) -> PathBuf {
        match path.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None if path == "~" => self.home.clone(),
            None => PathBuf::from(path),
        }
    }

    /// `path` as `~/…` when it is under `$HOME`.
    pub fn tilde(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }

    /// The first executable `name` on `$PATH`.
    pub fn which(&self, name: &str) -> Option<PathBuf> {
        if name.contains('/') {
            let p = self.expand(name);
            return is_executable(&p).then_some(p);
        }
        self.path
            .iter()
            .map(|d| d.join(name))
            .find(|p| is_executable(p))
    }

    /// The `ri3` IPC socket, if one exists.
    pub fn ipc_socket(&self) -> Option<PathBuf> {
        let p = self.socket.clone().or_else(|| {
            self.runtime_dir
                .as_ref()
                .map(|d| d.join("ri3").join(ri3_core::ipc::SOCKET_NAME))
        })?;
        p.exists().then_some(p)
    }
}

pub fn is_executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The real user id, from `/proc/self/status`.
pub fn current_uid() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("Uid:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// Questions and output.
pub struct Ui {
    pub yes: bool,
    pub dry_run: bool,
    pub json: bool,
    pub color: bool,
    /// Stdout is a terminal.
    pub tty: bool,
    /// Questions can be asked: stdin and stderr are terminals.
    pub interactive: bool,
    /// Output kept for tests instead of printed.
    out: Option<RefCell<String>>,
    /// Answers for tests, in order.
    answers: RefCell<VecDeque<bool>>,
}

impl Ui {
    pub fn new(common: &Common) -> Self {
        let tty = std::io::stdout().is_terminal();
        Self {
            yes: common.yes,
            dry_run: common.dry_run,
            json: common.json,
            color: tty && std::env::var_os("NO_COLOR").is_none(),
            tty,
            interactive: std::io::stdin().is_terminal() && std::io::stderr().is_terminal(),
            out: None,
            answers: RefCell::new(VecDeque::new()),
        }
    }

    /// Output kept, questions answered from `answers`, then no.
    pub fn for_test(common: &Common, answers: &[bool]) -> Self {
        Self {
            yes: common.yes,
            dry_run: common.dry_run,
            json: common.json,
            color: false,
            tty: false,
            interactive: false,
            out: Some(RefCell::new(String::new())),
            answers: RefCell::new(answers.iter().copied().collect()),
        }
    }

    /// A line of output; none with `--json`, where only the result is
    /// printed.
    pub fn say(&self, text: impl AsRef<str>) {
        if self.json {
            return;
        }
        self.print(text.as_ref());
    }

    /// The result: printed also with `--json`.
    pub fn print(&self, text: &str) {
        match &self.out {
            Some(o) => {
                let mut o = o.borrow_mut();
                o.push_str(text);
                o.push('\n');
            }
            None => {
                let mut out = std::io::stdout().lock();
                // A closed pipe (`| head`) is not an error worth a crash.
                let _ = writeln!(out, "{text}");
            }
        }
    }

    /// A warning, on stderr.
    pub fn warn(&self, text: impl AsRef<str>) {
        let text = format!(
            "{}: {}",
            self.paint("warning", Color::Yellow),
            text.as_ref()
        );
        match &self.out {
            Some(o) => {
                let mut o = o.borrow_mut();
                o.push_str(&text);
                o.push('\n');
            }
            None => eprintln!("{text}"),
        }
    }

    /// An error that does not stop the command, on stderr.
    pub fn error(&self, text: impl AsRef<str>) {
        let text = format!("{}: {}", self.paint("error", Color::Red), text.as_ref());
        match &self.out {
            Some(o) => {
                let mut o = o.borrow_mut();
                o.push_str(&text);
                o.push('\n');
            }
            None => eprintln!("{text}"),
        }
    }

    /// What tests captured.
    pub fn output(&self) -> String {
        self.out
            .as_ref()
            .map(|o| o.borrow().clone())
            .unwrap_or_default()
    }

    pub fn paint(&self, text: &str, color: Color) -> String {
        if self.color {
            format!("\x1b[{}m{text}\x1b[0m", color as u8)
        } else {
            text.to_owned()
        }
    }

    /// Asks a yes/no question; `--yes` answers yes, no terminal answers no.
    pub fn ask(&self, question: &str) -> bool {
        if self.yes {
            return true;
        }
        self.ask_strict(question)
    }

    /// Asks a question `--yes` does not answer, such as replacing a
    /// system file. No terminal answers no.
    pub fn ask_strict(&self, question: &str) -> bool {
        if let Some(a) = self.answers.borrow_mut().pop_front() {
            self.say(format!("{question} [Y/n] {}", if a { "y" } else { "n" }));
            return a;
        }
        if !self.interactive || self.out.is_some() {
            return false;
        }
        eprint!("{question} [Y/n] ");
        let _ = std::io::stderr().flush();
        let mut line = String::new();
        if std::io::stdin().lock().read_line(&mut line).is_err() {
            return false;
        }
        matches!(line.trim().to_ascii_lowercase().as_str(), "" | "y" | "yes")
    }

    /// Reads a line from the terminal without showing it, for tokens.
    pub fn read_secret(&self, prompt: &str) -> Result<String> {
        if !self.interactive {
            return Err(ToolError::new("no terminal to read the token from")
                .hint("pipe it in: `ri3-tool login github < token-file`"));
        }
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
        let echo_off = std::process::Command::new("stty")
            .arg("-echo")
            .stdin(std::process::Stdio::inherit())
            .status()
            .is_ok_and(|s| s.success());
        let mut line = String::new();
        let read = std::io::stdin().lock().read_line(&mut line);
        if echo_off {
            let _ = std::process::Command::new("stty")
                .arg("echo")
                .stdin(std::process::Stdio::inherit())
                .status();
            eprintln!();
        }
        read.map_err(|e| ToolError::new(format!("cannot read the token: {e}")))?;
        Ok(line.trim().to_owned())
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Color {
    Red = 31,
    Green = 32,
    Yellow = 33,
    Cyan = 36,
}

/// Everything a command needs.
pub struct Ctx {
    pub env: Env,
    pub ui: Ui,
    /// System commands that would have run, in [`SystemMode::Record`].
    pub recorded: RefCell<Vec<String>>,
}

impl Ctx {
    pub fn new(env: Env, ui: Ui) -> Self {
        Self {
            env,
            ui,
            recorded: RefCell::new(Vec::new()),
        }
    }
}
