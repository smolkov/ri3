//! The command line, with clap's derive API. See `spec/tool.md`,
//! "Command line" and "Commands".

use clap::{Args, Parser, Subcommand, ValueEnum};
use clap_complete::engine::ArgValueCompleter;

use crate::complete;

/// Set up ri3, back up and sync the desktop config, and find what keeps
/// ri3 from working.
#[derive(Debug, Parser)]
#[command(name = "ri3-tool", version, about, max_term_width = 100)]
pub struct Cli {
    #[command(flatten)]
    pub common: Common,
    #[command(subcommand)]
    pub command: Command,
}

/// Options every command takes.
#[derive(Clone, Debug, Default, Args)]
pub struct Common {
    /// Show what would change, and change nothing.
    #[arg(long, global = true)]
    pub dry_run: bool,
    /// Answer questions with yes, for scripts.
    #[arg(long, short = 'y', global = true)]
    pub yes: bool,
    /// Print the result as JSON.
    #[arg(long, global = true)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Write a default config, install and activate the ri3 session, create the backup repository.
    Init(InitArgs),
    /// Turn an i3 or sway config into a ri3 config.
    Import(ImportArgs),
    /// Copy the listed files into the repository and commit; `add` and `remove` change the list.
    Backup(BackupArgs),
    /// List files changed since the last backup, added or gone.
    Status,
    /// Show the changes of the live files against a backup.
    Diff(DiffArgs),
    /// List the backups, newest first.
    Log(LogArgs),
    /// Put files back as they were in a backup.
    Restore(RestoreArgs),
    /// Back up, take the other machines' changes, push.
    Sync(SyncArgs),
    /// Set up this machine from a remote backup.
    Setup(SetupArgs),
    /// Create or set the remote repository of the backups.
    Remote(RemoteArgs),
    /// Store a GitHub or GitLab token in the keyring and check it.
    Login(LoginArgs),
    /// Find what keeps ri3 from working, and repair it.
    Doctor(DoctorArgs),
    /// Print or install the shell completion script.
    Completions(CompletionsArgs),
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Write a new config even if one exists; the old one is kept as config.<date>.bak.
    #[arg(long)]
    pub force: bool,
    /// Skip the system files and making ri3 the session.
    #[arg(long)]
    pub no_system: bool,
    /// Skip creating the backup repository.
    #[arg(long)]
    pub no_backup: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Source {
    I3,
    Sway,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::I3 => "i3",
            Self::Sway => "sway",
        }
    }
}

#[derive(Debug, Args)]
pub struct ImportArgs {
    /// The window manager the config is for.
    pub from: Source,
    /// The config file; else the usual place of that window manager's.
    #[arg(value_hint = clap::ValueHint::FilePath)]
    pub path: Option<std::path::PathBuf>,
    /// Put the import in place of the existing config.
    #[arg(long)]
    pub replace: bool,
    /// Print the imported config instead of writing it.
    #[arg(long)]
    pub stdout: bool,
}

#[derive(Debug, Default, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct BackupArgs {
    /// The commit message; else "backup <host> <date>".
    #[arg(short, long)]
    pub message: Option<String>,
    /// Back up a file that looks like it holds a secret, after you looked at it.
    #[arg(long, value_name = "PATH", add = ArgValueCompleter::new(complete::live_path))]
    pub allow: Vec<String>,
    /// Without one, back up now.
    #[command(subcommand)]
    pub action: Option<BackupAction>,
}

/// What `backup` does besides backing up.
#[derive(Debug, Subcommand)]
pub enum BackupAction {
    /// Back up these files, directories or packages too.
    Add(AddArgs),
    /// Stop backing up these files, directories or packages.
    Remove(RemoveArgs),
    /// List the files and packages in the backup, with their state.
    List(ListArgs),
}

/// What `list` shows; without an option, both.
#[derive(Clone, Debug, Default, Args)]
pub struct ListArgs {
    /// Only the files.
    #[arg(long, conflicts_with = "packages")]
    pub files: bool,
    /// Only the packages.
    #[arg(long)]
    pub packages: bool,
}

/// What `add` and `remove` take.
#[derive(Debug, Args)]
pub struct AddArgs {
    /// Files, directories and packages; each is taken as a package or a path by itself.
    #[arg(required = true, value_name = "PATH|PACKAGE", add = ArgValueCompleter::new(complete::add_item))]
    pub items: Vec<String>,
    /// Every argument is a package, even one apt here does not know.
    #[arg(long, conflicts_with = "path")]
    pub package: bool,
    /// Every argument is a path.
    #[arg(long)]
    pub path: bool,
    /// Back up right after changing the config.
    #[arg(long)]
    pub now: bool,
}

/// `remove`: as `add`, with other candidates.
#[derive(Debug, Args)]
pub struct RemoveArgs {
    /// Files, directories and packages; each is taken as a package or a path by itself.
    #[arg(required = true, value_name = "PATH|PACKAGE", add = ArgValueCompleter::new(complete::remove_item))]
    pub items: Vec<String>,
    /// Every argument is a package.
    #[arg(long, conflicts_with = "path")]
    pub package: bool,
    /// Every argument is a path.
    #[arg(long)]
    pub path: bool,
    /// Back up right after changing the config.
    #[arg(long)]
    pub now: bool,
}

impl From<&RemoveArgs> for AddArgs {
    fn from(a: &RemoveArgs) -> Self {
        Self {
            items: a.items.clone(),
            package: a.package,
            path: a.path,
            now: a.now,
        }
    }
}

#[derive(Debug, Args)]
pub struct DiffArgs {
    /// A backup: anything git takes, or <rev1>..<rev2> for two backups.
    #[arg(add = ArgValueCompleter::new(complete::rev))]
    pub rev: Option<String>,
    /// Only these files.
    #[arg(add = ArgValueCompleter::new(complete::backup_path))]
    pub paths: Vec<String>,
    /// Only the counts per file.
    #[arg(long)]
    pub stat: bool,
    /// Also say whether the running ri3 loaded a different config.
    #[arg(long)]
    pub apply_check: bool,
}

#[derive(Debug, Args)]
pub struct LogArgs {
    /// Only backups that changed this file.
    #[arg(add = ArgValueCompleter::new(complete::backup_path))]
    pub path: Option<String>,
}

#[derive(Debug, Args)]
pub struct RestoreArgs {
    /// The backup to restore; else the last one.
    #[arg(add = ArgValueCompleter::new(complete::rev))]
    pub rev: Option<String>,
    /// Only these files.
    #[arg(add = ArgValueCompleter::new(complete::backup_path))]
    pub paths: Vec<String>,
    /// Also remove live files the backup does not have.
    #[arg(long)]
    pub delete: bool,
    /// Only install the listed packages missing here; restore no file.
    #[arg(long, conflicts_with_all = ["rev", "paths", "delete"])]
    pub packages: bool,
}

#[derive(Debug, Args)]
pub struct SyncArgs {
    /// In a conflict, this machine's version of each file wins.
    #[arg(long, conflicts_with = "theirs")]
    pub ours: bool,
    /// In a conflict, the remote's version of each file wins.
    #[arg(long)]
    pub theirs: bool,
}

#[derive(Debug, Args)]
pub struct SetupArgs {
    /// A git URL, or github:<user>/<repo> or gitlab:<user>/<repo>.
    #[arg(add = ArgValueCompleter::new(complete::remote))]
    pub remote: String,
    /// Skip the system files and making ri3 the session.
    #[arg(long)]
    pub no_system: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ForgeKind {
    Github,
    Gitlab,
}

impl ForgeKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Gitlab => "gitlab",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Gitlab => "GitLab",
        }
    }
}

#[derive(Debug, Args)]
pub struct RemoteArgs {
    #[command(subcommand)]
    pub action: RemoteAction,
}

#[derive(Debug, Subcommand)]
pub enum RemoteAction {
    /// Create a private repository on GitHub and use it as the remote.
    Github(CreateArgs),
    /// Create a private project on GitLab and use it as the remote.
    Gitlab(CreateArgs),
    /// Use an existing remote repository.
    Set {
        /// Its URL, as git takes it.
        url: String,
    },
    /// Use no remote; the backups stay on this machine.
    None,
}

#[derive(Debug, Args)]
pub struct CreateArgs {
    /// The repository's name.
    #[arg(default_value = "desktop-config")]
    pub name: String,
    /// Make it public: every backed-up file becomes readable by anyone.
    #[arg(long)]
    pub public: bool,
}

#[derive(Debug, Args)]
pub struct LoginArgs {
    /// Where the token is for.
    pub forge: ForgeKind,
}

#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Only these checks.
    #[arg(value_parser = clap::builder::PossibleValuesParser::new(crate::doctor::NAMES))]
    pub checks: Vec<String>,
    /// Repair what can be repaired, asking first.
    #[arg(long)]
    pub fix: bool,
    /// List the checks.
    #[arg(long)]
    pub list: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
    Elvish,
    Powershell,
}

impl Shell {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Fish => "fish",
            Self::Elvish => "elvish",
            Self::Powershell => "powershell",
        }
    }
}

#[derive(Debug, Args)]
pub struct CompletionsArgs {
    /// The shell; else the one in $SHELL.
    pub shell: Option<Shell>,
    /// Write the script where the shell finds it.
    #[arg(long)]
    pub install: bool,
}
