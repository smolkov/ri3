# ri3-tool

- RFC: 0011
- Status: done
- Spec: [tool](../spec/tool.md),
  [host file](../spec/configuration.md#host-file),
  [settings](../spec/settings.md) (Display, Input and Appearance pages
  write the host file), [architecture](../spec/architecture.md#cargo-workspace)

## Summary

Build `ri3-tool`, the command-line program of [Tool](../spec/tool.md),
and the [host file](../spec/configuration.md#host-file) in `ri3` that its
`sync` needs. `ri3-tool` sets `ri3` up on a machine (`init`, `import`),
keeps the desktop config in a git repository (`backup`, `status`,
`diff`, `log`, `restore`), shares it between machines through GitHub or
GitLab (`remote`, `login`, `sync`, `setup`), and finds and repairs what
keeps `ri3` from working (`doctor`). Arguments are parsed with clap;
shell completion uses `clap_complete`'s dynamic completion.

## Motivation

- Getting `ri3` running takes steps the user has to find in the readme:
  a session file, a PAM file, a config. One command should do it.
- i3 and sway users are the users `ri3` is for. Writing their config
  again by hand is the largest cost of switching.
- A user with a laptop and a desktop wants the same keys and theme on
  both, and different displays. Without a host file the one config
  cannot be shared.
- When the desktop does not start, the user is in a TTY with no
  settings window. `doctor` is what they can run there.

## Scope

In: everything in [Tool](../spec/tool.md) except its
[Later](../spec/tool.md#later) section, the host file, and the settings
window writing to it.

Out: the Backup settings page, `backup` as a `ri3` command, the backup
timer, forges other than GitHub and GitLab, window rules (so `import`
reports `for_window` and `assign`).

## Guide-level explanation

```console
$ ri3-tool init
Found ~/.config/sway/config. Import it instead of the default config? [Y/n]
Will:
  write   ~/.config/ri3/config            (imported from sway, 112 entries)
  write   ~/.config/ri3/hosts/laptop.toml (2 outputs, 1 touchpad)
  write   ~/.config/xdg-desktop-portal/ri3-portals.conf
  install /usr/local/share/wayland-sessions/ri3.desktop   (sudo)
  install /etc/pam.d/ri3-lock                              (sudo)
  set     ri3 as your session (GDM)
  create  ~/.local/share/ri3/backup
Go on? [Y/n]
...
doctor: 14 ok, 1 warn (services: BlueZ not running)
Log out and choose ri3.

$ ri3-tool remote github         # private repository desktop-config
$ ri3-tool backup -m "new theme"

# on the desktop
$ ri3-tool setup github:alice/desktop-config
$ ri3-tool sync                  # later, on either machine
3 files from laptop: config, themes/dusk.toml, .config/foot/foot.ini
```

The readme gets a `ri3-tool` section when the first step is built, and
a line for each command as it is built.

## Reference-level explanation

The behaviour is in [Tool](../spec/tool.md) and
[Host file](../spec/configuration.md#host-file). This section names what
the spec leaves to the build.

**Crate.** `crates/ri3-tool`, one binary. Modules: `cli` (clap types),
`complete` (value completers), `repo` (git through `std::process::Command`),
`files` (the list of paths, sets, secrets), `commands/<name>.rs`, `doctor/`
(one file per group of checks), `import/` (`lexer`, `i3`, `map`),
`forge` (GitHub, GitLab), `system` (sudo, AccountsService, profile), and
`ui` (questions, colours, `--json`). One error type, `ToolError`, with a
message and what to do next; `main` prints it and maps it to an exit code.

**Never crash.** The rules of [`AGENTS.md`](../AGENTS.md) apply. The
`COMPLETE` path must not panic either: a completer returns no candidates
on any error.

**In `ri3-core`.**

- `[backup]` is a known section: parsed and checked, unused by `ri3`.
- The host file: `config::load` takes the config path and the host
  name, reads both, and merges the TOML tables before checking, so
  errors carry the right file and line. `get_config` returns both paths.
- `config::defaults_toml()` writes the commented default config from
  the same default values the loader uses, for `init`.
- `config::edit` gets a target (config or host file) for the keys the
  settings window writes, and removes a moved key from the config.

**Host name**: read `/proc/sys/kernel/hostname`, cut at
the first `.`, so no `unsafe` and no new crate. Its absence (not
Linux) means no host file.

**Git.** Every call is `git -C <repo> …` with `LC_ALL=C` and a timeout,
its output parsed only where `--porcelain` or `-z` forms exist.
`diff` of live files uses `git diff --no-index`, so no diff crate is
needed. `pull --rebase` with `--autostash` off; a conflict runs
`git rebase --abort`.

**Questions.** Every question goes through `ui::ask`, which answers
no without a terminal unless `--yes` is given, so scripts never hang.
The questions `--yes` does not answer (replacing a system file) answer
no without a terminal.

**Forges.** One trait with `user()`, `create_repo(name, private)` and
`list_repos()`; GitHub REST v3 and GitLab REST v4. Timeouts of 10
seconds, one second in completers.

## Dependencies

| Crate | Why |
|-------|-----|
| `clap` (derive) | Arguments, help, errors. |
| `clap_complete` (`unstable-dynamic`), pinned `=x.y.z` | Dynamic completion for every shell. Pinned because the API is unstable. |
| `ureq` with `rustls` (ring) | Blocking HTTPS for the two forge APIs; small, no async runtime in a short-lived CLI. |
| `zbus` (workspace) | The Secret Service (keyring), AccountsService `SetSession`, and the `services` check of `doctor`. |

No git library: `git` is run as a program (see Decisions).

## Testing

- **CLI:** every command parses; `--help` of each is snapshot-tested;
  wrong arguments exit 2.
- **Completion:** the completers called directly on a test repository;
  `clap_complete`'s engine run for a few command lines (`restore <TAB>`,
  `diff HEAD~1 <TAB>`, `doctor <TAB>`) for bash and fish.
- **Host file:** merging of every section kind, `[[startup]]` order,
  errors naming the host file and line, missing file, bad host name.
- **Default config:** `defaults_toml()` parses, passes every check, and
  loads to the same `Config` as an empty file. This test keeps it from
  going out of date.
- **Repository:** in a temp `$HOME` with a bare repository as the
  remote: `init`, `backup` (nothing changed, removed file, file modes),
  `restore` (safety backup, `HEAD~1` undoes it), `diff`, `status`.
- **Sync:** two temp homes on one bare remote, host names `a` and `b`:
  changes in both, a conflict, `--ours`, `--theirs`; each host file
  stays with its machine; a refused `backup` push says to sync.
- **Secrets:** each pattern of [Secrets](../spec/tool.md#secrets) is
  skipped; `--allow` takes one.
- **Import:** i3's own default config and a sway config with outputs,
  inputs, modes and includes, as fixtures, against expected TOML and an
  expected report. Every rewritten command parses in `ri3-core`.
- **Doctor:** each check against a temp home and a fake `PATH`; the
  `socket` repair on a stale socket.
- **System:** the commands that would run, never run in tests. The
  `.desktop` and PAM content against the files in the repository.
- **Forges:** the trait with a fake; a manual test against real GitHub
  and GitLab accounts, listed in `todo.md`.

## Implementation plan

1. **Crate and command line**
   - Status: done
   - Files: `crates/ri3-tool` (new), `Cargo.toml`, `spec/architecture.md`
   - Result: `ri3-tool --help`, `completions [<shell>] [--install]`,
     dynamic completion of command names, exit codes, `ToolError`.
   - Tests: CLI and completion tests.
2. **Host file**
   - Status: done
   - Files: `ri3-core` `config/`, `ipc`, `ri3-wm` reload
   - Result: `ri3` reads `hosts/<hostname>.toml`; `[backup]` is
     accepted; `get_config` gives both paths.
   - Tests: host file tests.
3. **Settings window writes the host file**
   - Status: done
   - Files: `ri3-core` `config/edit.rs`, `ri3-settings` Display, Input
     and Appearance pages
   - Result: machine settings go to the host file and leave the config.
   - Tests: edit tests for each key moved.
4. **Default config and `init` without system**
   - Status: done
   - Files: `ri3-core` `config/defaults.rs` (new), `ri3-tool` `init`
   - Result: `init --no-system --no-backup` writes the config, the host
     file and the user files.
   - Tests: default config test; `init` in a temp home, twice.
5. **Backup repository**
   - Status: done
   - Files: `ri3-tool` `repo`, `files`, `backup`, `status`, `diff`, `log`,
     `restore`
   - Result: local backups work; `init` creates the repository.
   - Tests: repository and secrets tests; completion of `<rev>`, `<path>`.
6. **Doctor**
   - Status: done
   - Files: `ri3-tool` `doctor/`, `ri3-wm` (the start error names it)
   - Result: every check; the repairs that stay under `$HOME` and
     `$XDG_RUNTIME_DIR`.
   - Tests: doctor tests.
7. **System files and activate**
   - Status: done
   - Files: `ri3-tool` `system`, `init`, `doctor`
   - Result: `init` installs the session and PAM files and activates the
     session; `doctor --fix` installs them too.
   - Tests: system tests; manual test with GDM, SDDM and a TTY.
8. **Import**
   - Status: done
   - Files: `ri3-tool` `import/`
   - Result: `import i3|sway`; `init` offers it.
   - Tests: import tests.
9. **Remotes**
   - Status: done
   - Files: `ri3-tool` `forge`, `remote`, `login`, `backup` (push)
   - Result: `login`, `remote github|gitlab|set|none`, push after backup.
   - Tests: forge fake; manual test with real accounts.
10. **Sync and setup**
    - Status: done
    - Files: `ri3-tool` `sync`, `setup`
    - Result: several machines share one config; a new machine is
      ready with one command.
    - Tests: sync tests; `setup` in a temp home from a bare remote.

Each step updates `readme.md` for what it builds, moves its spec text
out of **(later)**, and updates `todo.md`.

## Decisions

- **`git` as a program, not a library.** It uses the user's SSH keys,
  credential helpers, signing and `~/.gitconfig` as they are. `git2`
  binds a C library; `gix` cannot push over every transport yet.
- **One branch and a host file**, not a branch per machine. Per-machine
  branches would merge the one config file between branches and
  conflict on every display change; users would have to decide what to
  share for each change.
- **`backup` never pulls.** Pulling without updating the live files
  would let the next backup undo another machine's changes; `sync` does
  both.
- **Root through `sudo install`**, after showing the commands, and only
  for the two system files. `ri3-tool` never runs as root.
- **Files under `/usr/local`**, so a distribution package can ship its
  own without a clash.
- **Copies, not symlinks**, so a broken repository never breaks the
  desktop.

- **The keyring through `zbus`, not `oo7`.** Found while building: the
  few Secret Service calls (`OpenSession` with the `plain` session,
  `SearchItems`, `GetSecrets`, `CreateItem`) are short with the `zbus`
  the workspace has; `oo7` would add its own crypto and async stack for
  them.
- **`restore` commits after copying** (`restore of <rev> (<short>)`),
  besides the safety backup before it, so `restore HEAD~1` undoes a
  restore and the newest backup is always the live state.
- **`sync --theirs` keeps this machine's version in the history**: the
  rebase keeps it, and a commit after it puts the remote's back.
- **Not built, marked (later) in the spec:** `bindcode` conversion
  through the XKB layout, `diff --apply-check`, and the `doctor`
  warning for two machines with the same host name.

## Open questions

None.
