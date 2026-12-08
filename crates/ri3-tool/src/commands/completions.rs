//! `completions`: print or install the shell completion script, the same
//! one `COMPLETE=<shell> ri3-tool` prints.

use std::path::PathBuf;

use clap::CommandFactory;
use clap_complete::env::{EnvCompleter, Shells};

use crate::cli::{Cli, CompletionsArgs, Shell};
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};

const BIN: &str = "ri3-tool";

/// The shell named by `$SHELL`.
pub fn from_env(ctx: &Ctx) -> Option<Shell> {
    let name = ctx.env.shell.as_deref()?.rsplit('/').next()?.to_owned();
    match name.as_str() {
        "bash" => Some(Shell::Bash),
        "zsh" => Some(Shell::Zsh),
        "fish" => Some(Shell::Fish),
        "elvish" => Some(Shell::Elvish),
        "pwsh" | "powershell" => Some(Shell::Powershell),
        _ => None,
    }
}

/// The registration script for `shell`.
pub fn script(shell: Shell) -> Result<String> {
    let shells = Shells::builtins();
    let completer: &dyn EnvCompleter = shells
        .completer(shell.name())
        .ok_or_else(|| ToolError::new(format!("no completion for {}", shell.name())))?;
    let cmd = Cli::command();
    let mut buf = Vec::new();
    completer
        .write_registration("COMPLETE", cmd.get_name(), BIN, BIN, &mut buf)
        .map_err(|e| ToolError::new(format!("cannot write the script: {e}")))?;
    String::from_utf8(buf).map_err(|e| ToolError::new(e.to_string()))
}

/// Where the package and `ci/install.sh` put the script for `shell`, in
/// that order. Each is a directory the shell reads by itself.
pub fn system_paths(shell: Shell) -> &'static [&'static str] {
    match shell {
        Shell::Bash => &[
            "/usr/share/bash-completion/completions/ri3-tool",
            "/usr/local/share/bash-completion/completions/ri3-tool",
        ],
        Shell::Zsh => &[
            "/usr/share/zsh/vendor-completions/_ri3-tool",
            "/usr/local/share/zsh/site-functions/_ri3-tool",
        ],
        Shell::Fish => &[
            "/usr/share/fish/vendor_completions.d/ri3-tool.fish",
            "/usr/local/share/fish/vendor_completions.d/ri3-tool.fish",
        ],
        Shell::Elvish | Shell::Powershell => &[],
    }
}

/// The script a package or `ci/install.sh` installed for `shell`.
pub fn system_script(ctx: &Ctx, shell: Shell) -> Option<&'static str> {
    system_paths(shell)
        .iter()
        .copied()
        .find(|p| ctx.env.sys(p).exists())
}

/// Where `--install` writes the script, or the line to add by hand.
pub enum Place {
    File(PathBuf),
    Line(String),
}

pub fn place(ctx: &Ctx, shell: Shell) -> Place {
    let env = &ctx.env;
    match shell {
        Shell::Bash => Place::File(env.data_home.join("bash-completion/completions").join(BIN)),
        Shell::Fish => Place::File(env.config_home.join("fish/completions/ri3-tool.fish")),
        Shell::Zsh => {
            // The first directory of `fpath` under $HOME that is writable.
            let fpath = std::env::var("FPATH").unwrap_or_default();
            let dir = fpath
                .split(':')
                .map(PathBuf::from)
                .find(|d| d.starts_with(&env.home) && writable(d));
            match dir {
                Some(d) => Place::File(d.join("_ri3-tool")),
                None => Place::Line("source <(COMPLETE=zsh ri3-tool)   # in ~/.zshrc".into()),
            }
        }
        Shell::Elvish => Place::Line(
            "eval (E:COMPLETE=elvish ri3-tool | slurp)   # in ~/.config/elvish/rc.elv".into(),
        ),
        Shell::Powershell => Place::Line(
            "$env:COMPLETE = \"powershell\"; ri3-tool | Out-String | Invoke-Expression; \
             Remove-Item Env:\\COMPLETE   # in $PROFILE"
                .into(),
        ),
    }
}

fn writable(d: &std::path::Path) -> bool {
    std::fs::metadata(d).is_ok_and(|m| m.is_dir() && !m.permissions().readonly())
}

/// Installs the script for `shell`; whether a file was written.
pub fn install(ctx: &Ctx, shell: Shell) -> Result<bool> {
    match place(ctx, shell) {
        Place::Line(l) => {
            ctx.ui
                .say(format!("Add this line for {}:\n  {l}", shell.name()));
            Ok(false)
        }
        Place::File(p) => {
            let text = script(shell)?;
            if std::fs::read_to_string(&p).is_ok_and(|t| t == text) {
                return Ok(false);
            }
            if ctx.ui.dry_run {
                ctx.ui.say(format!("Would write {}", ctx.env.tilde(&p)));
                return Ok(false);
            }
            crate::files::write_file(&p, text.as_bytes(), false)?;
            ctx.ui.say(format!(
                "Wrote {}; new {} shells complete ri3-tool.",
                ctx.env.tilde(&p),
                shell.name()
            ));
            Ok(true)
        }
    }
}

pub fn run(ctx: &Ctx, args: &CompletionsArgs) -> Result<u8> {
    let shell = match args.shell.or_else(|| from_env(ctx)) {
        Some(s) => s,
        None => {
            return Err(ToolError::new("cannot tell the shell from $SHELL")
                .hint("name it: `ri3-tool completions bash`"));
        }
    };
    if args.install {
        install(ctx, shell)?;
    } else {
        ctx.ui.print(script(shell)?.trim_end());
    }
    Ok(0)
}
