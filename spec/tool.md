# Tool

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

Built by [RFC 0011](../rfcs/0011-ri3-tool.md), except where marked
**(later)**. Packages, `backup add` and `backup remove` by
[RFC 0014](../rfcs/0014-backup-packages-add-remove.md). The settings
in `backup.toml` by [RFC 0021](../rfcs/0021-backup-config-file.md).
`backup list` by [RFC 0023](../rfcs/0023-backup-list.md).

`ri3-tool` is a command-line program that keeps the user's desktop
configuration safe and portable. It sets `ri3` up on a machine:
writes a default config, or turns an i3 or sway config into one, and
makes `ri3` a session the login screen offers. It backs up the `ri3` config, its
themes and the configs of the tools around it (terminal, editor,
other window managers) into a git repository, shows what changed, puts
an old state back, sets up a new machine from a backup, and finds and
repairs what keeps `ri3` from working. It also keeps a list of the
packages the config needs, and installs them on a new machine. The
repository can live only on the machine, or be pushed to GitHub or
GitLab.

## Goals and limits

- **One command per job.** `init`, `import`, `backup`, `diff`,
  `restore`, `setup`, `doctor`. A
  user who knows none of git can use them; a user who knows git can
  open the repository and work in it.
- **Plain git.** The backup is an ordinary git repository with the
  files at readable paths. No own format, no database. Any git tool
  can read, clone or repair it.
- **Safe.** `restore` and `setup` never lose a file: what they replace
  is committed first. Secrets are never backed up. A remote repository
  is private unless the user says otherwise.
- **Works without the session.** `ri3-tool` does not need `ri3` to
  run. When `ri3` runs, it is told to `reload` after a restore.
- **Not a dotfile manager for everything.** It backs up the files the
  user lists, and offers the usual desktop ones. It installs only the
  [packages](#packages) the user listed, after asking. Outside `$HOME`
  it writes only the few [system files](#system-files) `ri3` needs to
  be a session, and only after asking.

## Process

- Its own program, `ri3-tool`, in its own crate `crates/ri3-tool`. It
  reads the config with `ri3-core`, so the same file and the same
  checks are used.
- It talks to `ri3` only over [IPC](architecture.md#ipc) (`reload`),
  and only when the socket exists.
- Git work runs the `git` program. Reason: it uses the
  user's SSH keys, credential helpers, signing and `~/.gitconfig` as
  they are, and needs no C library (`libgit2`) or `unsafe`. A missing
  `git` is an error that says to install it.
- GitHub and GitLab are reached over their HTTPS APIs, only to create a
  repository and to check a token. Pushing and pulling is plain git.
- Every commit `ri3-tool` makes carries the trailer
  `ri3-host: <hostname>`, so `log`, `status` and `sync` can name the
  machine a backup came from.
- It is a short-lived program, but the [never crash](../AGENTS.md)
  rules apply as everywhere: every failure is an error message and a
  non-zero exit code.

## Command line

**Parser.** Arguments are parsed with [clap](https://docs.rs/clap)
(derive API): one `Cli` struct, one enum variant per command, one
struct per command's options. Help (`-h`, `--help`, `help <command>`),
`--version` and the error for a wrong argument come from clap. Every
option and argument has a one-line doc comment, which is its help
text. A wrong argument exits with code 2, as clap does.

**Completion.** Shell completion comes from
[clap_complete](https://docs.rs/clap_complete) with its unstable
dynamic completion (feature `unstable-dynamic`, `CompleteEnv`):

- The shell asks `ri3-tool` itself for the candidates, so they are
  always the ones of the installed version, and values can be
  completed from the live state, not only from fixed lists.
- `main` calls `CompleteEnv::with_factory(Cli::command).complete()`
  first. It does nothing unless the `COMPLETE` environment variable is
  set; when it is, it prints the candidates or the shell script and
  exits, before any other work.
- All shells `clap_complete` supports: bash, zsh, fish, elvish and
  PowerShell. Their scripts are printed by
  `COMPLETE=<shell> ri3-tool`, and by the `completions <shell>`
  command, which does the same so users need not know the variable.
  `completions` with no shell takes it from `$SHELL`.
- `completions --install` writes the script where the user's shell
  finds it, under `$HOME`: bash
  `$XDG_DATA_HOME/bash-completion/completions/ri3-tool`, zsh a
  `_ri3-tool` file in the first writable directory of `fpath` under
  `$HOME` (else it prints the line for `.zshrc`), fish
  `$XDG_CONFIG_HOME/fish/completions/ri3-tool.fish`. Elvish and
  PowerShell: it prints the line to add.
- Values completed from live state, through `ArgValueCompleter`:

  | Argument | Candidates |
  |----------|------------|
  | `<rev>` | Backups from `log`: short commit, date and message as help; `HEAD~N`; branches. |
  | `<path\|package>…` of `backup add` | Files and directories, one level at a time, a directory with its `/`; hidden ones once the word starts with `.`. A word without `/`, `~` or `.` also gets the installed packages (`dpkg-query`). |
  | `<path\|package>…` of `backup remove` | The listed packages; the `paths` entries; the backed-up files as `~/…`, one directory level at a time (a `paths` entry that is a directory only once, with its `/`). A word that starts with `.` or has a `/` without `~` gets the live files, as for `add`. |
  | `<path>…` of `diff`, `restore`, `log` | Paths in the backup at the `<rev>` already typed, else at `HEAD`. |
    | `<remote>` of `setup` | `github:` and `gitlab:` prefixes, then the user's repositories when a token is stored. |
  | `<check>` of `doctor` | The check names. |
  | `<shell>` of `completions` | The supported shells. |

- A completer never fails loudly: an error (no repository, no network)
  gives no candidates. A completer does no network call unless a token
  is stored, and gives up after one second.
- The API is unstable, so `clap_complete` is pinned to one exact
  version (`=x.y.z`) in `Cargo.toml`, and an update is a change of its
  own, with the completion tests run again.

## Files

| Path | Holds |
|------|-------|
| `$XDG_CONFIG_HOME/ri3/backup.toml` | The backup settings, see [Configuration](#configuration). |
| `$XDG_DATA_HOME/ri3/backup/` | The backup repository (default; `[backup] repository`). |
| `<repository>/files/` | The backed-up files, by their path under `$HOME`: `files/.config/ri3/config.toml`. |
| `<repository>/ri3-backup.toml` | What the backup holds: the list of paths, the `ri3` version, the host that last wrote it, and its package system (`packages-system = "debian"`, on a Debian machine). |
| `$XDG_STATE_HOME/ri3/tool.log` | One line per `backup`, `sync`, `restore` and `setup`. |

Files are **copied**, not linked. The live files stay ordinary files,
so a broken or missing repository never breaks the desktop.

## Configuration

The file `backup.toml` next to the [config](configuration.md):
`$XDG_CONFIG_HOME/ri3/backup.toml`. `ri3` does not read it. It is under
`~/.config/ri3/`, so the `ri3` set always backs it up and `sync` carries
it to the other machines. There is one file for all machines: no host
file of its own.

```toml
# ~/.config/ri3/backup.toml
[backup]
repository = "~/.local/share/ri3/backup"   # the default
remote     = "git@github.com:alice/desktop-config.git"  # optional
push       = true            # push after every backup when a remote is set
sets       = ["ri3", "terminal", "gtk"]    # built-in sets, see below
paths      = [               # more files or directories under $HOME
  "~/.config/kanshi/config",
  "~/.config/nvim/",
]
exclude    = ["~/.config/nvim/plugin/packer_compiled.lua"]
max-size   = "1MiB"          # a larger file is skipped with a warning

[backup.github]               # or [backup.gitlab]
token = "keyring"             # "keyring", "env:GITHUB_TOKEN", or a file path
# url = "https://gitlab.example.org"   # GitLab only: a self-hosted server

[backup.packages]             # see Packages
debian = ["alacritty", "ripgrep"]
```

- **Sets** are named lists of usual desktop files that exist on the
  machine. A path of a set that does not exist is skipped silently.

  | Set | Paths |
  |-----|-------|
  | `ri3` (always on) | `~/.config/ri3/` (config and `themes/`) |
  | `terminal` | `foot`, `alacritty`, `kitty`, `wezterm` configs |
  | `shell` | `~/.bashrc`, `~/.zshrc`, `~/.config/fish/` |
  | `gtk` | `~/.config/gtk-3.0/settings.ini`, `~/.config/gtk-4.0/settings.ini` |
  | `wm` | `~/.config/i3/`, `~/.config/sway/`, `~/.config/hypr/`, `~/.config/waybar/` |
  | `autostart` | `~/.config/autostart/` |

- **Paths** must be under `$HOME`; another path rejects the config
  with the line and the reason. A directory ends in `/` and is taken
  whole, without `.git` directories.
- **Exclude** takes paths and `*` patterns.
- **Packages** are in [Packages](#packages).
- **The file** holds only `[backup]` and its tables; another top-level
  key or table rejects it with its line. A missing or empty file is the
  defaults. An invalid file is an error, with path, line and reason, of
  every command that needs it; `import` and the other `doctor` checks
  still run. An invalid `ri3` config does not stop reading it.
- **Written** by `backup add`, `backup remove`, `remote` and `setup`,
  through `ri3_core::config::edit` (comments and order kept, the result
  checked with the checks of this file). `ri3` is not told to reload.

### Backup settings in the config

Before [RFC 0021](../rfcs/0021-backup-config-file.md) the `[backup]`
section was in the config. There is no fallback to it:

- **`ri3`** skips a `[backup]` in the config or a host file, with a
  warning in the log and the `reload` notice, so its content can never
  reject the config.
- **`ri3-tool`** stops every command that needs the backup settings
  (`backup` and its subcommands, `status`, `diff`, `log`, `restore`,
  `sync`, `setup`, `remote`, `login`, `init` step 5), before it changes
  anything, while the config still has `[backup]`: "the config still
  has [backup]; …", with the hint `ri3-tool doctor config --fix`. Using
  the defaults instead would back up less, and `backup` drops from
  `files/` what is no longer listed.
- **Moving.** `doctor config --fix` cuts the `[backup]` table and its
  sub-tables out of the config, with the comments directly above and
  inside them, and checks that the two parts hold exactly what the
  config held. A missing `backup.toml` is created with a first comment
  line, one without `[backup]` gets the section appended. One that has
  its own `[backup]` keeps it: the config's is only removed, after the
  question "Drop the config's [backup]?" when the two differ, which
  `--yes` does not answer. `backup.toml` is written first, then the
  config; when the config cannot be written, `backup.toml` is put back.
  Then `ri3` reloads. `--dry-run` shows both changes.
- **Restoring an old backup.** [`restore`](#restore), and so
  [`setup`](#setup), move a `[backup]` that came back with the restored
  config the same way, and say so.
- **A host file** with `[backup]`: `doctor config` names it; its
  entries belong to one machine, so they are moved by hand.
- **Older `ri3-tool`** on another machine reads `[backup]` only from
  the config. After a `sync` it finds none and backs up with the
  defaults. Update `ri3-tool` on every machine before moving.

## Packages

The config lists the packages the user's setup needs, so `setup`
installs the programs on a new machine, not only their config files.

- **Names only**, no versions and no source, so the list does not
  depend on the apt repository or the release a machine runs. It is in
  `backup.toml`, which is always backed up.
- `[backup.packages]` is a table of package systems. Only `debian` is
  read: a list of names. Another key loads with a warning ("not
  supported yet"), so a config shared with a machine of another
  distribution still loads. A name must match Debian's rule
  `[a-z0-9][a-z0-9+.-]+`, with an optional `:<arch>`; anything else
  rejects `backup.toml` with the line, so no name can reach `apt-get` as
  an option. A name listed twice is a warning.
- **Debian** is a machine whose `/etc/os-release` has `ID=debian`, or
  `debian` in `ID_LIKE` (Ubuntu and other derivatives), with
  `dpkg-query` and `apt-get` on `PATH`. Elsewhere every package step is
  skipped with one line, "packages: only Debian is supported, skipped";
  files work as before.
- **Installed** means `dpkg-query` reports the status `installed`.
  **Known to apt** means installed, or `apt-cache policy` has a
  candidate.
- **Installing** (`restore --packages`, `setup`, `doctor --fix`):
  1. The missing packages: listed and not installed.
  2. Those apt here does not know are named as "not in this machine's
     apt sources" and left out; the rest go on.
  3. Shows the exact command, `sudo apt-get install -- <names>`, and
     asks once; `--yes` answers it.
  4. Runs it through `sudo`, else `pkexec`; with neither, or without a
     terminal, prints it, as for [System files](#system-files). Its
     output goes to the terminal. A failure is reported with apt's exit
     code; files restored before stay restored.
- Out of scope: other distributions, apt sources, keys and PPAs (a
  package from a source the machine lacks is reported, not fixed),
  versions and pinning, and removing packages from a machine.

## Secrets

Never in a backup, whatever the config says:

- Files under `~/.ssh/`, `~/.gnupg/`, `~/.password-store/`, the
  keyring, and NetworkManager connections.
- Files whose name looks like a secret: `*.pem`, `*.key`, `id_*`,
  `.env`, `*token*`, `*secret*`, `credentials*`.
- Lines in a backed-up file that look like a key (`api-key = "sk-…"`,
  a long random value after `token`, `password` or `secret`). The file
  is skipped and the line number reported; `--allow <path>` takes it
  once the user has looked. The allowed paths are kept in
  `ri3-backup.toml`, so later backups take the file too; a file under a
  secret place or with a secret name is never taken, even allowed.

Tokens for GitHub and GitLab are kept in the desktop keyring (Secret
Service), as the [agent's API keys](agent.md#providers-and-models)
are, or in an environment variable or a file readable only by the
user. They are never written into the config or the repository.

## Commands

| Command | Does |
|---------|------|
| `ri3-tool init` | Write a default config, install and activate the `ri3` session, create the backup repository. |
| `ri3-tool import i3\|sway [<path>]` | Turn an i3 or sway config into a `ri3` config. |
| `ri3-tool backup [-m <text>]` | Copy the listed files into the repository and commit. |
| `ri3-tool backup add <path\|package>…` | Back up these files, directories or packages too. |
| `ri3-tool backup remove <path\|package>…` | Stop backing them up. |
| `ri3-tool backup list [--files\|--packages]` | List the files and packages in the backup, with their state. |
| `ri3-tool status` | List files changed since the last backup, added or gone. |
| `ri3-tool diff [<rev>] [<path>…]` | Show the changes of the live files against a backup. |
| `ri3-tool log [<path>]` | List the backups, newest first. |
| `ri3-tool restore [<rev>] [<path>…]` | Put files back as they were in a backup. |
| `ri3-tool restore --packages` | Install the listed packages missing here. |
| `ri3-tool sync [--ours\|--theirs]` | Back up, take the other machines' changes, push. |
| `ri3-tool setup <remote>` | Set up this machine from a remote backup: restore it, install and activate the `ri3` session. |
| `ri3-tool remote github\|gitlab [<name>]` | Create a private repository there and use it as the remote. |
| `ri3-tool remote set <url>` / `remote none` | Use an existing remote, or none. |
| `ri3-tool login github\|gitlab` | Store a token in the keyring and check it. |
| `ri3-tool doctor [<check>…] [--fix]` | Find what keeps `ri3` from working, and repair it. |
| `ri3-tool completions [<shell>] [--install]` | Print or install the shell completion script. |

Common options: `--dry-run` shows what would change and changes
nothing; `--yes` answers questions with yes, for scripts; `--json`
prints the result as JSON. `<rev>` is anything git takes (`HEAD~2`, a
commit, a date as `@{2026-11-01}`); without it, the last backup.

### init

Makes a machine ready to log in to `ri3`. It first shows every step it
will take, files with their paths, and asks once; then it runs them in
this order. A step that is already done is skipped, so `init` can run
again at any time and only does what is missing.

1. **Default config.** With no file at `$XDG_CONFIG_HOME/ri3/config.toml`,
   writes one:
   - Generated from the defaults in `ri3-core`, the same values `ri3`
     uses with an empty file, so it never goes out of date. Every
     section and key is there with its default value, commented out,
     with a one-line comment, so the user sees what can be set.
   - Set (not commented) from the machine: `[keyboard] layout` and
     `variant` from the system keyboard (`localectl`, else
     `/etc/default/keyboard`); `[runner] terminal` and the `Mod+Return`
     binding from the first terminal found on `PATH` (`foot`,
     `alacritty`, `kitty`, `wezterm`, `gnome-terminal`, `konsole`,
     `xterm`).
   - Checked with the checks of `reload` before it is written. A
     generated config that fails is a bug: `init` stops and writes
     nothing.
   - An existing config is never changed. `--force` writes a new one
     after moving the old one to `config.<date>.bak` next to it.
     A user who logged in to `ri3` before `init` already has the default
     config, written at
     [first start](configuration.md#first-start), without the machine
     values; `init --force` writes it again with them.
   - When an i3 or sway config is found, `init` asks whether to
     [import](#import) it instead; yes writes the imported config in
     place of the default one.
   - With no `backup.toml`, writes the default one: every key with its
     default, commented out. An existing file is kept, also with
     `--force`. Not written while the config still has `[backup]`
     ([`doctor --fix`](#backup-settings-in-the-config) moves it there).
2. **User files**, under `$HOME`:
   `$XDG_CONFIG_HOME/xdg-desktop-portal/ri3-portals.conf`, so screen
   sharing and file dialogs work, and the shell completion as
   `completions --install` writes it. Each is skipped when the package
   or `ci/install.sh` installed it (see
   [installation](installation.md#files)).
3. **System files**: the session file and the PAM file, see
   [System files](#system-files). `--no-system` skips this step.
   With the Debian package installed, `init` writes none and does not
   ask for `sudo`.
4. **Activate.** Makes `ri3` the user's session:
   - With a display manager running (`display-manager.service` is
     active), sets `ri3` as the user's default session through
     AccountsService on D-Bus (`SetSession`), which GDM and LightDM
     read. Other display managers, such as SDDM, remember the last
     session chosen; `init` says to pick `ri3` once at the login
     screen.
   - With no display manager, asks whether to start `ri3` on login on
     the first TTY, and then adds to `~/.profile`, between two marked
     comment lines that `init` finds again:
     `[ "$(tty)" = /dev/tty1 ] && [ -z "$WAYLAND_DISPLAY" ] && exec ri3`.
     Without yes, it prints the line.
5. **Backup repository.** Creates it with `git init`, writes
   `ri3-backup.toml` and a `.gitattributes` with `* text=auto`, and
   runs a first `backup`. An existing repository is used as it is and
   only checked. `--no-backup` skips this step.
6. **Check.** Runs [`doctor`](#doctor) and prints its summary, then
   what to do next: log out and choose `ri3`, or log in on TTY 1.

Options: `--dry-run` shows the steps and the files with their content,
and changes nothing; `--yes` skips the question (sudo may still ask for
the password); `--force`, `--no-system`, `--no-backup` as above.

### import

Turns an i3 or sway config into a `ri3` config, so a user can switch
without writing it again.

- **Source.** `import i3` reads the first of `~/.config/i3/config`,
  `~/.i3/config`; `import sway` reads `~/.config/sway/config`. A
  `<path>` reads that file. `include` lines (i3 4.20 and sway) are
  followed, relative to the file, with globs; a loop of includes is an
  error.
- **Reading.** Lines are joined at a trailing `\`, comments dropped,
  and `set $name value` replaces `$name` everywhere after it, as i3
  does. `set_from_resource` takes its fallback value.
- **Mapping.**

  | i3 / sway | `ri3` |
  |-----------|-------|
  | `set $mod Mod4` used in bindings | `[keys] mod`: `Mod4` is `Super`, `Mod1` is `Alt`; the bindings use `Mod`. |
  | `bindsym <keys> <command>` | `[keys.bindings]`. Modifiers renamed: `Mod4` `Super`, `Mod1` `Alt`, `Control`/`Ctrl` `Ctrl`, `Shift`. `--release`, `--locked` and the other flags are dropped with a note. |
  | `bindcode` | Reported. **(later)** Turned into the key symbol of the code in the user's current XKB layout. |
  | `mode "<name>" { … }` | `[keys.modes.<name>]`. `mode "default"` stays. |
  | `exec <cmd>` | `[[startup]]` with `command`. `--no-startup-id` dropped. |
  | `exec_always <cmd>` | `[[startup]]` with `on-reload = true`. |
  | `workspace <n> output <out>…` | `[workspace] output`, the first output named. |
  | Named workspaces: `set $ws2 "2: web"` used in `workspace $ws2`, `move container to workspace $ws2` or `workspace $ws2 output …` | `[workspace.2] name = "web"`; a leading icon character (not a letter, digit or ASCII sign, such as a Nerd Font glyph) becomes `icon`. The commands use the number: `workspace 2`. A name without a number 1 to 10 in front, then `:` or a space, does not convert. |
  | `focus_wrapping` | `focus.wrap`. |
  | `font pango:<font>` | `[theme] font`. |
  | `client.focused` and the other `client.*` colours | `[theme.windows]`: border, title and title text of focused, unfocused and urgent. |
  | `default_border pixel <n>` | `[theme.windows] border-width`. |
  | sway `output <name> mode\|scale\|pos\|transform\|disable` | `[output."<name>"]`, in the [host file](configuration.md#host-file). `bg` is reported (no background yet). |
  | sway `input <id> <setting>` | `[input."<name>"]` for the settings `ri3` has, in the host file for a device name, in the config for `type:` identifiers (kept as they are); `xkb_layout`, `xkb_variant`, `xkb_options`, `repeat_delay`, `repeat_rate` go to `[keyboard]`. |
  | `bar { … }` | Dropped with a note: `ri3` has its own bar. A `status_command` is named, as a program the user may want in the bar later. |

- **Commands** in bindings and `exec` lines are checked with the
  command parser of `ri3-core`:
  - one `ri3` knows is copied as it is;
  - known spellings are rewritten: `workspace number 3` to
    `workspace 3`, `move container to workspace number 3` to
    `move container to workspace 3`, a named workspace such as
    `workspace 2: web` to `workspace 2`, `exec --no-startup-id x` to
    `exec x`, `reload`/`restart` to `reload`, `exit` and
    `exec i3-msg exit` / `swaymsg exit` to `exit`;
  - `i3-msg` and `swaymsg` in `exec` become `ri3msg`;
  - a binding whose command `ri3` does not have is written commented
    out, with the reason.
- **Not converted**, reported with their line: window rules
  (`for_window`, `assign`, `no_focus`) and criteria such as
  `[class="Firefox"] focus`, until `ri3` has window rules; gaps,
  `smart_borders`, `floating_modifier`, `popup_during_fullscreen`,
  `default_orientation`, `workspace_layout`; sway `seat`, `swaybg`,
  `output * bg`, and anything else `ri3` has no setting for.
- **Where the result goes.**
  - No `ri3` config yet: written to `$XDG_CONFIG_HOME/ri3/config.toml`.
  - A config exists: the import is written to `config.imported` next
    to it, and the diff against the current one shown. `--replace`
    puts it in place of the config, after a [backup](#backup) when a
    repository exists, else after moving the old one to
    `config.<date>.bak`.
  - `--stdout` prints it instead, and `--dry-run` prints only the
    report.
- **The file written** starts with a comment naming the source file
  and the date. Each converted entry has the source line as a comment
  (`# i3:42 bindsym $mod+Return exec alacritty`), so the user can
  follow what came from where. Bindings `ri3` has by default and that
  the source did not set stay as defaults.
- **Checked** with the checks of `reload` before it is written. A
  result that fails is not written: the report names the entry and
  the reason. With the session running and the config replaced, `ri3`
  is sent `reload`.
- **Report**, at the end: counts of converted, rewritten, commented
  out and dropped entries, then each one that was not converted as
  `<file>:<line>: <what>: <why>`. `--json` prints it as a list.
- The i3 or sway config is only read, never changed.

### System files

The files outside `$HOME` that `ri3` needs, written by `init` and by
`doctor --fix`. Their content is built into `ri3-tool`, the same as
in the repository, so `init` works from an installed binary alone.

| File | Why | Content |
|------|-----|---------|
| `/usr/local/share/wayland-sessions/ri3.desktop` | Display managers list `ri3` as a session. | `Name=ri3`, `Comment=Tiling Wayland compositor`, `Exec=<path of ri3>`, `Type=Application`, `DesktopNames=ri3`. |
| `/etc/pam.d/ri3-lock` | The lock screen checks passwords with its own PAM service. | As `crates/ri3-lock/pam.d/ri3-lock`. |

- **Under `/usr/local`**, not `/usr`, so it never clashes with a
  distribution package. When a package already installed
  `/usr/share/wayland-sessions/ri3.desktop`, the session file is not
  written, and the PAM file is not written either when it exists: it
  is the package's conffile, kept by `dpkg`. See
  [installation](installation.md).
- **`Exec`** is the absolute path of the `ri3` found on `PATH`: a
  display manager does not have the user's `PATH`, so `~/.cargo/bin`
  would not be found. A path under a home directory gets a warning:
  only this user can then start the session.
- **How.** Each file is written to
  `$XDG_STATE_HOME/ri3/system/` first, then put in place with
  `sudo install -m 0644 <file> <path>`; with no `sudo`, `pkexec`; with
  neither, or without a terminal, the commands are printed for the user
  to run, and the staged files stay until they ran. The exact commands are shown before
  they run.
- **A file that exists with other content** is shown as a diff, and
  replaced only after its own question; `--yes` does not answer it.
  The old one is kept as `<path>.bak`.
- `ri3-tool` never runs as root itself. Started as root, it refuses
  and says to run it as the user.

### backup

- Copies every listed file that exists into `files/`, removes from
  `files/` what is no longer listed or no longer exists, and commits
  with the message `backup <host> <date>`, or the `-m` text.
- Nothing changed: no commit, exit code 0, "nothing to back up".
- Checks the `ri3` config first. An invalid config is still backed up,
  with a warning, so a broken state can be found later.
- Keeps file modes (executable or not); owners and times are not kept.
- Never touches the host files of other machines in `files/`; see
  [Machines](#machines).
- With a remote and `push = true`, pushes. A failed push keeps the
  commit and says so; the next `backup` pushes again. When the push is
  refused because another machine pushed first, it says to run
  [`sync`](#sync). `backup` never pulls: a pull changes the repository
  without changing the live files, and the next backup would then undo
  the other machine's changes.

### backup add and backup remove

Change what is backed up without editing the config by hand. They are
subcommands of `backup`, because they change what it takes; `backup`
without a subcommand backs up, and its own options (`-m`, `--allow`) do not go
with them.

```sh
ri3-tool backup add ~/.config/nvim/ ~/.config/kanshi/config alacritty ripgrep
ri3-tool backup remove ~/.config/nvim/lazy-lock.json ripgrep
```

Paths and packages can be mixed in one call. Below, `add` and `remove`
are short for them.

**What an argument is.** Each argument is looked at in this order; the
first rule that matches decides:

1. It has a `/`, or starts with `~` or `.`: a **path**. So `./alacritty`
   or `~/notes` is always a file, never a package.
2. On a Debian machine, it is a valid package name and apt knows it
   (see [Packages](#packages)): a **package**. For `remove`, a name in
   the package list is a package too.
3. A file or directory of that name exists in the current directory: a
   **path**.
4. Else an error for that argument: "`<arg>` is neither a package apt
   knows nor a file here".

When rules 2 and 3 both match, it is a package, with a note: "`foo` is a
package; for the file, write `./foo`". Off Debian, rule 2 never
matches. `--package` takes every argument as a package, even one apt
here does not know (it may come from another machine's sources), and
`--path` every argument as a path; they exclude each other. Off Debian,
`--package` is an "unsupported" error.

**`add` of a path.**
- Made absolute and must be under `$HOME`, as for `paths`. A directory
  is written with a trailing `/`.
- Already covered (in a set, listed, or under a listed directory): "is
  backed up already", no change. Listed in `exclude`: taken out of
  there instead of added to `paths`. Left out by another `exclude`
  entry, such as a pattern: an error that names the entry.
- A secret place or name ([Secrets](#secrets)) is refused with the
  reason; `--allow` does not change that.
- The path must exist; a missing one is an error for that argument. To
  back up a file of another machine, add it there.

**`add` of a package.** Appends the name to `debian`. A package apt
knows but that is not installed here is added with a note; a name apt
does not know comes only through `--package`, with a note.

**`remove` of a path.** A path in `paths` is taken out of there. A path
that is still covered by a set or a listed directory is added to
`exclude`. A path not backed up: "is not backed up". Missing paths are
taken, so a file deleted live can still be taken off the list. The file
stays in the older backups; the next `backup` drops it from `files/`.
`remove` of `~/.config/ri3/config.toml` or `~/.config/ri3/` is refused: the
`ri3` set is always on.

**`remove` of a package.** Takes the name out of the list. It never
uninstalls anything.

**Errors** for one argument are shown, the other arguments are still
handled, and the exit code is 1. A note (already listed, not backed up)
is not an error.

**Writing `backup.toml`.** Through `ri3_core::config::edit`: comments
and the order of the lists stay, a new item is laid out like the last
one, and the result is checked with the checks of `backup.toml`. `add`
and `remove` change `backup.toml` only; `--now` runs `backup` after.
`--dry-run` prints what each argument was taken as and the change of
`backup.toml` as a diff.

### backup list

Shows everything that is backed up, files and packages, each with its
state. It changes nothing and never uses the network. Like `add` and
`remove`, it does not go with `-m` and `--allow` of `backup`.

```
Files (3)
   ~/.bashrc
M  ~/.config/ri3/backup.toml
D  ~/.zsh/old.zsh

Left out (1)
   ~/.config/kanshi/config    does not exist

Packages (2)
   alacritty
P  ripgrep    not installed here
```

- **Files:** those in `files/` and those the next `backup` would take,
  each once, as `~/…`, sorted by path, with the letter
  [`status`](#diff-and-status) gives: `A` is taken by the next backup,
  `M` changed, `D` is dropped by the next one. No letter: unchanged.
  Host files of other machines are listed without a letter.
- **Left out:** files skipped as a secret or as too large, with the
  reason `backup` gives, and entries of `paths` that do not exist. Not
  named are missing paths of a set and files `exclude` matches. The
  section is missing when it is empty.
- **Packages:** the listed names, in the order of the file; `P` for one
  not installed here. Off Debian the names have no state, and the line
  "packages: only Debian is supported, skipped" follows.
- `--files` shows only Files and Left out, `--packages` only Packages;
  they exclude each other. With one of them and stdout not a terminal,
  only the file or package lines are printed, for pipes: no heading, no
  Left out, no line about Debian.
- `--json` prints an object with `files` (`path`; `state`: `"M"`, `"A"`,
  `"D"` or `null`), `left_out` (`path`, `reason`) and `packages`
  (`name`, `system`; `installed`: `true`, `false`, or `null` off
  Debian). `--files` and `--packages` leave out the keys of the other.
- Exit code 0 also with changes: unlike `status`, it is not a check. No
  repository is an error, except with `--packages`.

### diff and status

- `diff` compares the live files with `files/` at `<rev>`, as a
  unified diff, coloured on a terminal. It also lists files that are
  new or gone. `--stat` shows only the counts per file.
- `status` is the short form: one line per file with `M`, `A` or `D`.
  With a remote, it fetches first and also says how many backups of
  other machines wait for `sync` (`3 to sync from desktop`).
- `status` counts files taken with `backup --allow` as backed up.
- `status` also prints one `P` line per listed package not installed on
  this machine (`P  ripgrep  listed, not installed here`). It does not
  change the exit code: packages are not files. `--json` has them in a
  `packages` array.
- `diff <rev1>..<rev2>` compares two backups.
- With the `ri3` session running, `diff --apply-check` also says
  whether the live `ri3` config differs from what `ri3` has loaded
  (`get_config`). **(later)** Until then the flag is an "unsupported"
  error.

### restore

1. Shows the files that would change, with `diff --stat`, and asks.
2. Runs a `backup` with the message `before restore of <rev>`, without
   the push, so the current state is never lost.
3. Copies the files from `<rev>` to their places, creating directories.
   A file that exists live but not in `<rev>` is left alone, unless
   `--delete`. A restored config with a `[backup]` section has it
   moved to `backup.toml`, see
   [Backup settings in the config](#backup-settings-in-the-config).
   Then backs up again with the message
   `restore of <rev> (<short commit>)`, and pushes as `backup` does, so
   the repository's newest backup is the live state and
   `restore HEAD~1` undoes the restore.
4. Checks the restored `ri3` config. If it is invalid, it says so and
   does not reload; the user can fix it or `restore` again.
5. Sends `reload` to `ri3` when the session runs.

`<path>…` restores only those files, such as
`ri3-tool restore HEAD~3 ~/.config/ri3/config.toml`.

`restore --packages` restores no file: it installs the listed packages
missing here, as [Packages](#packages) says. `restore` without it
installs nothing.

### setup

For a new machine, or a new user account: one command, and the
machine is ready to log in to `ri3` with the user's own config.

1. Clones `<remote>` into the repository path. An existing repository
   there is an error, unless it has the same remote; then it pulls.
2. Shows which files would be written and which live files would be
   replaced, then the [init](#init) steps it will run, and asks once.
3. Runs `restore` of the newest backup, with the same safety backup of
   what is replaced. A backup without a `ri3` config gets the default
   config of `init` step 1.
4. Sets `[backup] remote` in `backup.toml` if it was not there,
   and writes an empty [host file](configuration.md#host-file) for this
   machine when the backup has none.
5. Installs the listed packages missing here, as `restore --packages`
   does, with its own question. A failure is reported and `setup` goes
   on.
6. Runs the `init` steps that follow a config: user files, system
   files, activate and check (steps 2, 3, 4 and 6), each skipped when
   already done. The system files ask their own questions as in
   `init`. Step 5 (the repository) is not needed: it was cloned.

`--no-system` skips the system files and activate steps, as in `init`;
`--dry-run` and `--yes` work as there. A failed `init` step or package
install does not undo the restore: `setup` reports it, and `init` or `doctor --fix`
finishes it later.

`<remote>` takes a URL, or `github:<user>/<repo>` and
`gitlab:<user>/<repo>` as short forms.

### sync

Keeps several machines on the same config, through the remote. One
branch, `main`, holds everything; what belongs to one machine is in its
[host file](configuration.md#host-file).

1. Without a remote: an error that says to add one (`remote`).
2. **Back up** this machine's changes, as [`backup`](#backup) does,
   without the push. After it the live files are the same as the last
   commit, so step 4 can never overwrite an unsaved change.
3. **Pull**: `git fetch`, then `git rebase` onto `origin/main`. This
   machine's backups go on top of the remote's. `ri3-backup.toml`,
   which every backup rewrites, takes the remote's side in a conflict
   by itself.
4. **Apply**: every file the pull changed is copied to its live place,
   and one the pull removed is removed (it stays in the history, for
   `restore`). Host files of other machines are not copied.
5. **Push.**
6. **Check and reload**: the `ri3` config, with this machine's host
   file, is checked like `reload` does. When it is valid and the
   session runs, `ri3` gets `reload`. When it is not, `sync` says so
   and reloads nothing: the session keeps the config it has.
7. **Report**: the files that came in, with `diff --stat`, and from
   which machine (the host in the commit messages). Packages that the
   pulled config added and that are missing here are named, with the
   advice to run `ri3-tool restore --packages`; `sync` never runs
   `sudo` itself.

**Conflicts.** Two machines changed the same file between two syncs,
and git cannot merge the lines. `sync` then aborts the rebase, so the
repository and the live files are as after step 2, and shows the
conflicting files with both sides. The user picks:

- `sync --ours`: this machine's version of each conflicting file wins;
- `sync --theirs`: the remote's version wins. The rebase keeps this
  machine's version, and a commit after it, `sync: the remote's <files>`,
  puts the remote's back, so both stay in the history;
- or opens the repository with git and merges by hand, then runs
  `sync` again.

The choice is per file, never per line. The version that loses stays
in the history. Host files never conflict: each machine writes only its
own.

**When.** `sync` runs when the user runs it. **(later)** The
backup timer runs it too, and the Backup page shows a *Sync* button.

### remote and login

- `remote github [<name>]` creates a repository under the user's
  account through the API, named `desktop-config` unless given,
  **private**, without README. It adds it as `origin` and pushes.
  `--public` makes it public, after a warning that every backed-up
  file becomes readable by anyone.
- `remote gitlab` does the same on `gitlab.com`, or on `url` from
  `[backup.gitlab]`, as a private project.
- The remote URL uses SSH when the user has an SSH key loaded in the
  agent or in `~/.ssh/`, else HTTPS with the token through git's
  credential helper: `ri3-tool` gives git the token for that one call
  (`credential.helper` reading it from the environment), and stores
  nothing in git's config.
- `login` asks for a token, checks it with one API call (the user
  name), and stores it in the keyring. The scopes it needs are named in
  the prompt: GitHub `repo` (or a fine-grained token with
  *Administration* and *Contents* write); GitLab `api`.
- API errors (bad token, name taken, rate limit, network down) are
  shown in plain words with what to do next.

### doctor

Checks the `ri3` installation and the user's setup, says what is wrong
in plain words, and repairs what it safely can. Without `--fix` it
changes nothing.

Each check has a name, a result (`ok`, `warn` or `fail`), a message,
and a fix: one `ri3-tool` can do, or a command for the user to run.
`doctor <check>…` runs only those; `doctor --list` lists them.

| Check | Looks at | Fix with `--fix` |
|-------|----------|------------------|
| `config` | The config parses and passes the checks `reload` makes; line and reason of each error. A `[backup]` section still in the config fails; one in the host file warns. | Offers the newest backup whose config is valid: shows its `diff` and restores the config only, after the safety backup of [restore](#restore). Moves a `[backup]` section to `backup.toml` (see [Backup settings in the config](#backup-settings-in-the-config)). |
| `themes` | Every file in `themes/` loads; names that clash with built-in themes. | None; names the file and the error. |
| `bindings` | Key bindings that run an unknown command, or `exec` a program not on `PATH`. | None; lists them. |
| `programs` | `ri3`, `ri3msg` and each built-in UI is on `PATH` and of the same version as `ri3-tool`. | None; prints the install command: `sudo apt install ./ri3_<version>-1_<arch>.deb` when a package installed `ri3` (its `/usr/share/wayland-sessions/ri3.desktop` is there), else `ci/install.sh`. |
| `startup` | Each `[[startup]]` command is found on `PATH`. | None; lists them. |
| `session` | A `ri3.desktop` file in `/usr/share/wayland-sessions/` or `/usr/local/share/wayland-sessions/`, so display managers offer `ri3`; `warn` when both exist, as the login screen then lists `ri3` twice. | Installs it, as [System files](#system-files) says; of two, removes the `/usr/local` one (`sudo rm`). |
| `pam` | The PAM service `ri3-lock` or `login` exists, for the lock screen. | Installs `/etc/pam.d/ri3-lock`, as [System files](#system-files) says. |
| `runtime` | `$XDG_RUNTIME_DIR` exists and is owned by the user with mode `0700`. | None; explains how the login sets it. |
| `socket` | `$XDG_RUNTIME_DIR/ri3/ipc.sock`: a socket left by a dead `ri3` (it exists, nothing answers, no `ri3` process). | Removes the stale socket. |
| `session-env` | Inside a session: `WAYLAND_DISPLAY`, `XDG_CURRENT_DESKTOP=ri3` and `RI3_SOCK` reach the systemd user session and D-Bus. | Imports them again (`systemctl --user import-environment`, `dbus-update-activation-environment`). |
| `portals` | An `xdg-desktop-portal` backend for screen sharing and file dialogs is installed, and a `ri3-portals.conf` picks it: the user's, or the one in `/usr/share/xdg-desktop-portal/` or `/usr/local/share/xdg-desktop-portal/`. | Writes `$XDG_CONFIG_HOME/xdg-desktop-portal/ri3-portals.conf` if missing. |
| `xwayland` | `Xwayland` is installed. | None; prints the package to install. |
| `gpu` | A DRM device the user may open (group `video` or a seat through logind), and whether a UI fell back to software drawing (the log line of [UI toolkit](architecture.md#ui-toolkit)). | None; explains. |
| `services` | NetworkManager, BlueZ and the sound server answer on D-Bus, for the Wi-Fi, Bluetooth and Sound pages. | None; a missing one is `warn`, not `fail`. |
| `backup` | `git` is installed; the repository exists and passes `git fsck`; the remote answers; the stored token works; the last backup is not older than 30 days; other machines' backups waiting for `sync`. | Pushes commits that were not pushed; for waiting backups, says to run `sync`. |
| `packages` | Every listed package is installed here; `warn` names the missing ones. Skipped off Debian. | Installs them, as `restore --packages` does. |

- **Order.** Checks run in the order of the table; a check whose
  ground is missing is skipped with a note (no `socket` check without
  `runtime`).
- **Asks first.** `--fix` asks before each repair, with what it will
  do; `--yes` answers yes. A repair touches files under `$HOME` and
  `$XDG_RUNTIME_DIR`, and the [system files](#system-files), which are
  written the way `init` writes them.
- **After a repair** the check runs again and its new result is shown.
  When a repaired file is one `ri3` reads, and the session runs,
  `doctor` sends `reload`.
- **Output.** One line per check: `ok`, `warn` or `fail` in colour on a
  terminal, the name, the message, then the fix indented below. A
  summary line ends it. `--json` prints the checks as a list of objects
  with `name`, `result`, `message` and `fix`.
- **Works when `ri3` does not start.** `doctor` needs no running
  session and no valid config; it is the first thing to run from a TTY
  when the desktop does not come up. The error `ri3` prints on a failed
  start points to it.

## Machines

One repository holds the config of all the user's machines, on one
branch, `main`.

- **Shared:** everything listed, including the `ri3` config.
- **Per machine:** the [host file](configuration.md#host-file),
  `files/.config/ri3/hosts/<hostname>.toml`. `ri3` reads only its
  own, so all of them can be in the repository. `backup` writes only
  this machine's host file and never removes another's; `restore` and
  `sync` copy only this machine's to its live place.
- **A new machine:** `setup` writes an empty host file for it, so
  `ri3` starts with default displays and inputs until the user sets
  them.
- **Moving a setting** between the shared config and the host file is
  done in the files, by hand or by the settings window; the next
  `backup` or `sync` takes it.
- `import` of a sway config writes its `output` and device `input`
  lines into the host file, the rest into the config.
- Two machines with the same host name share a host file. `doctor`
  warns when the repository's history shows two machines with the same
  name. **(later)**

## Exit codes

| Code | Meaning |
|------|---------|
| 0 | Done, or nothing to do. |
| 1 | Error: the message says what failed and what to do. |
| 2 | Wrong arguments. |
| 3 | `diff` or `status` found changes (like `git diff --exit-code`); `doctor` found a `fail` that is still there. |

## Later

- A **Backup page** in the [settings window](settings.md): last
  backup, changed files, *Back up now*, the list of backups with
  *Restore*.
- `ri3` commands `backup` and `backup restore <rev>`, so a key or the
  command panel can run them.
- A timer: back up once a day when something changed, through a
  systemd user timer that `ri3-tool init --timer` installs.
- Other forges (Gitea, Codeberg) through the same API shape.

## Open questions

None at the moment.
