//! A home in a temp directory, and running commands in it.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use clap::Parser;
use ri3_tool::cli::Cli;
use ri3_tool::ctx::{Ctx, Env, Ui};

pub struct Home {
    pub dir: PathBuf,
    pub host: String,
}

impl Home {
    pub fn new(name: &str, host: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ri3-tool-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".gitconfig"), "").unwrap();
        Self {
            dir,
            host: host.into(),
        }
    }

    /// Another machine's home next to this one.
    pub fn sibling(&self, name: &str, host: &str) -> Self {
        let dir = self.dir.with_file_name(format!(
            "{}-{name}",
            self.dir.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".gitconfig"), "").unwrap();
        Self {
            dir,
            host: host.into(),
        }
    }

    /// The environment, with a `ri3` program in `~/bin` first on `$PATH`.
    pub fn env(&self) -> Env {
        let mut env = Env::for_test(&self.dir, &self.host);
        let bin = self.dir.join("bin");
        let ri3 = bin.join("ri3");
        if !ri3.exists() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(&ri3, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&ri3, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        env.path.insert(0, bin);
        env
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    pub fn write(&self, rel: &str, text: &str) {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.path(rel)).unwrap_or_default()
    }

    /// Runs `ri3-tool <args>` with `answers` to its questions; the exit
    /// code (or the error) and the output.
    pub fn run_with(&self, args: &str, answers: &[bool], env: Env) -> (Result<u8, String>, String) {
        let mut argv = vec!["ri3-tool"];
        argv.extend(args.split_whitespace());
        let cli = Cli::try_parse_from(argv).unwrap();
        let ctx = Ctx::new(env, Ui::for_test(&cli.common, answers));
        let r = ri3_tool::run(&cli, &ctx).map_err(|e| e.to_string());
        (r, ctx.ui.output())
    }

    /// Runs; the result, the output and the commands it would have run as root.
    pub fn run_recorded(
        &self,
        args: &str,
        answers: &[bool],
    ) -> (Result<u8, String>, String, Vec<String>) {
        let mut argv = vec!["ri3-tool"];
        argv.extend(args.split_whitespace());
        let cli = Cli::try_parse_from(argv).unwrap();
        let ctx = Ctx::new(self.env(), Ui::for_test(&cli.common, answers));
        let r = ri3_tool::run(&cli, &ctx).map_err(|e| e.to_string());
        let recorded = ctx.recorded.borrow().clone();
        (r, ctx.ui.output(), recorded)
    }

    /// Runs as on a terminal, and expects success.
    pub fn ok_tty(&self, args: &str) -> String {
        let mut argv = vec!["ri3-tool"];
        argv.extend(args.split_whitespace());
        let cli = Cli::try_parse_from(argv).unwrap();
        let mut ui = Ui::for_test(&cli.common, &[]);
        ui.tty = true;
        let ctx = Ctx::new(self.env(), ui);
        let r = ri3_tool::run(&cli, &ctx).map_err(|e| e.to_string());
        assert!(r.is_ok(), "`{args}` failed: {r:?}");
        ctx.ui.output()
    }

    pub fn run(&self, args: &str) -> (Result<u8, String>, String) {
        self.run_with(args, &[], self.env())
    }

    /// Runs and expects success.
    pub fn ok(&self, args: &str) -> String {
        let (r, out) = self.run(args);
        assert!(r.is_ok(), "`{args}` failed: {r:?}\n{out}");
        out
    }

    /// `git` in the backup repository.
    pub fn git(&self, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(self.path(".local/share/ri3/backup"))
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.path(".gitconfig"))
            .env("HOME", &self.dir)
            // A CI runner has no name git could commit under.
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@localhost")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@localhost")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A bare repository to push to.
pub fn bare(home: &Home) -> PathBuf {
    let p = home.dir.with_file_name(format!(
        "{}-remote.git",
        home.dir.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_dir_all(&p);
    let ok = std::process::Command::new("git")
        .args(["init", "-q", "--bare", "-b", "main"])
        .arg(&p)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    p
}

pub fn exists(p: &Path) -> bool {
    p.exists()
}
