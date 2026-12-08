# Packages in the backup, add and remove

- RFC: 0014
- Status: done
- Spec: [tool](../spec/tool.md) (Goals and limits, Configuration,
  Commands, backup, status, restore, setup, sync, doctor, Command line)

## Summary

`ri3-tool` backs up a list of installed **packages** besides files, so
`setup` on a new machine installs the programs the config needs, not
only their config files. The list holds package names only, not
versions or where they came from, so it is independent of the apt
repository and of the release a machine runs. First only Debian
(`apt`, `dpkg`).

Two new commands change what is backed up without editing the config
by hand: `ri3-tool add` and `ri3-tool remove`, for files, directories
and packages. They find out by themselves whether an argument is a
package or a path, so no option is needed.

## Motivation

- `setup` restores `~/.config/alacritty/` on a new machine, but
  `alacritty` is not installed there; the binding `Mod+Return` then
  starts nothing. The user has to remember and install every program
  by hand.
- Adding a file to the backup means finding `[backup] paths` in the
  config and writing TOML. `ri3-tool add ~/.config/nvim` is what a user
  expects; `remove` is the way back.
- The spec says `ri3-tool` "does not install packages". This RFC
  changes that limit: it installs packages the user listed, through the
  system's package manager, only after asking.

## Scope

In: a `[backup.packages]` list for Debian; `add` and `remove` for
paths and packages; packages in `status`, `restore`, `setup`, `sync`
and `doctor`; completion of package names.

Out: other distributions (Fedora, Arch, Flatpak, `cargo install`) —
the config shape leaves room for them; apt sources, keys and PPAs
(a package from a source the new machine lacks is reported, not
fixed); package versions and pinning; removing packages from a
machine.

## Guide-level explanation

```sh
ri3-tool add ~/.config/nvim/ ~/.config/kanshi/config alacritty ripgrep fd-find
ri3-tool remove ~/.config/nvim/lazy-lock.json fd-find
ri3-tool status
```

```
Added to the backup: ~/.config/nvim/, ~/.config/kanshi/config
Added packages (debian): alacritty, ripgrep, fd-find
The next `ri3-tool backup` takes them.
```

Paths and packages can be mixed in one call.

`status` shows packages too:

```
M  .config/ri3/config
A  .config/nvim/init.lua
P  ripgrep    listed, not installed here
```

The config after the commands above:

```toml
[backup]
paths   = ["~/.config/nvim/", "~/.config/kanshi/config"]
exclude = ["~/.config/nvim/lazy-lock.json"]

[backup.packages]
debian = ["alacritty", "ripgrep"]
```

On a new machine, `ri3-tool setup github:me/desktop-config` restores
the files, then shows the packages that are missing and asks once:

```
Install 2 packages with apt? alacritty ripgrep
  sudo apt-get install -- alacritty ripgrep
[y/N]
```

`ri3-tool restore --packages` does only that step, at any time.

## Reference-level explanation

**Config.** `[backup.packages]` is a table of package systems; this RFC
reads only `debian`, a list of package names. Another key is a warning
("not supported yet"), not an error, so a config shared with a future
Fedora machine still loads. A name must match Debian's rule
`[a-z0-9][a-z0-9+.-]+`, with an optional `:<arch>`; anything else
rejects the config with the line, so no name can reach `apt-get` as an
option. Duplicates are a warning.

**Debian detection.** `/etc/os-release` with `ID=debian`, or `debian`
in `ID_LIKE` (Ubuntu and other derivatives count), and
`dpkg-query` and `apt-get` on `PATH`. Elsewhere every package step is
skipped with one line: "packages: only Debian is supported, skipped";
files work as before. There, `add` takes every argument as a path
(rule 2 never matches), and `--package` is an "unsupported" error.

**What an argument is.** `add` and `remove` look at each argument in
this order; the first rule that matches decides:

1. It has a `/`, or starts with `~` or `.`: a **path**. So `./alacritty`
   or `~/notes` is always a file, never a package.
2. On a Debian machine, it is a valid package name (rule above) and
   `dpkg-query` knows it as installed, or `apt-cache policy` has a
   candidate: a **package**. For `remove`, a name in the package list
   is a package too.
3. A file or directory of that name exists in the current directory: a
   **path**.
4. Else an error for that argument: "`<arg>` is neither a package apt
   knows nor a file here". The other arguments are still handled; the
   exit code is 1.

When rules 2 and 3 both match (a package `foo` and a file `./foo`), it
is a package, with a note: "`foo` is a package; for the file, write
`./foo`". `--dry-run` prints what each argument was taken as.

Two options force the kind, for the rare case the rules guess wrong:
`--package` (every argument is a package, even one apt here does not
know, as it may come from another machine's sources) and `--path`.
They exclude each other.

**`add` of a path.**
- Each path is made absolute and must be under `$HOME`, as for
  `paths`. A directory is written with a trailing `/`.
- Already covered (listed, in a set, or under a listed directory): "is
  backed up already", no change. In `exclude`: removed from there
  instead of added to `paths`.
- A secret place or name ([Secrets](../spec/tool.md#secrets)) is refused
  with the reason; `--allow` does not change that.
- The path must exist. A missing one is an error for that argument:
  "`<path>` does not exist", and it is not added; the other arguments
  are still handled, and the exit code is 1. To back up a file of
  another machine, add it there. `remove` takes missing paths, so a
  file deleted live can still be taken off the list.

**`add` of a package.** Adds the name to `debian`, after the names
there. A package apt knows but that is not installed here (`dpkg-query
-W -f '${db:Status-Status}'` is not `installed`) is added with a note.
A name apt does not know comes only through `--package`, with a
warning.

**`remove` of a path.** A path in `paths` is removed from there. A path
that is covered only by a set or a listed directory is added to
`exclude`. A path not backed up: "is not backed up", exit code 0. The
file stays in the older backups; the next `backup` drops it from
`files/`, as now. `remove` of `~/.config/ri3/config` is refused: the
`ri3` set is always on.

**`remove` of a package.** Removes the name from the list. It never
uninstalls anything.

**Writing the config.** `add` and `remove` write through
`ri3_core::config::edit`, so comments and order stay, the result is
checked like `reload`, and the host file is never touched. They change
the config only; they do not back up. `--now` runs `backup` after.
`--dry-run` prints the change as a diff.

**`backup`.** Packages need nothing new: the list is in the config,
which is always backed up. `ri3-backup.toml` gets `packages-system =
"debian"` of the host that wrote it, for `log` and `status`.

**`status`.** One `P` line per listed package not installed on this
machine. It does not change the exit code (packages are not files).
`--json` has a `packages` array.

**`restore --packages`, and the step in `setup`.**
1. Missing packages: listed and not installed.
2. Unknown to apt here: listed separately as "not in this machine's apt
   sources", and left out. The rest go on.
3. Shows the exact command and asks once; `--yes` answers it.
4. Runs `sudo apt-get install -- <names>`, through `sudo`, else
   `pkexec`, else prints the command, as for
   [System files](../spec/tool.md#system-files). Output goes to the
   terminal. A failure is reported with apt's exit code; files restored
   before stay restored.

`setup` runs it after its `restore` step and before the `init` steps.
`restore` without `--packages` installs nothing.

**`sync`.** After the apply step, lists packages that a pulled config
added and that are missing here, and says to run `ri3-tool restore
--packages`. It never runs `sudo` itself.

**`doctor packages`.** `warn` for each missing listed package; `--fix`
runs the install of `restore --packages`.

**Completion.** `add` completes files and directories, and, once a word
has no `/`, also the installed packages (`dpkg-query -W -f
'${Package}\n'`). `remove` completes the listed packages, `paths` and
the backed-up files.

**Spec.** The step that builds the config moves these rules into
`spec/tool.md` and changes "It does not install packages" in Goals and
limits to "It installs only the packages the user listed, after
asking".

## Testing

- `ri3-core`: parsing `[backup.packages]`, name check, unknown systems.
- `ri3-tool` unit tests: `add` and `remove` edits on a config with
  comments (exact text after), the covered/exclude/secret cases; the
  kind of each argument for every rule, the package-and-file case, a
  missing path,
  `--package` and `--path`.
- Integration tests with fake `dpkg-query`, `apt-cache`, `apt-get` and
  `sudo` scripts on `PATH` and a fake `/etc/os-release` (through
  `Env::sys`, as the other tests do): `status`, `restore --packages`,
  `setup`, `doctor packages`, a non-Debian machine.
- Manual: `setup` on a fresh trixie VM installs the listed packages.

## Implementation plan

1. **Config**
   - Status: done
   - Files: `ri3-core/src/config/backup.rs`, `defaults.rs`, `spec/tool.md`
   - Result: `[backup.packages] debian` loads and is checked; the
     default config shows it commented.
   - Tests: parsing, names, warnings.
2. **add and remove of paths**
   - Status: done
   - Files: `ri3-tool/src/cli.rs`, `commands/add.rs`, `complete.rs`, `readme.md`
   - Result: `add`, `remove`, `--now`, `--dry-run` for paths.
   - Tests: edits keep comments; covered, exclude, secret, missing.
3. **Packages: detection, add and remove, status**
   - Status: done
   - Files: `ri3-tool/src/packages.rs`, `commands/add.rs`, `commands/status.rs`
   - Result: `add` and `remove` tell packages from paths; `--package`
     and `--path`; `P` lines in `status`.
   - Tests: fake `dpkg-query` and `apt-cache`; non-Debian machine.
4. **Install: restore --packages, setup, sync, doctor**
   - Status: done
   - Files: `commands/restore.rs`, `setup.rs`, `sync.rs`, `doctor/`
   - Result: missing packages installed after one question.
   - Tests: fake `apt-get` and `sudo`; unknown packages; apt failing.

## Decisions

Answered before the build (2026-12-08):

- The list is in the config (`[backup.packages]`), not a file of its
  own in the backup repository: names only, backed up with the config,
  no git remote needed.
- `add` takes only the names the user types; no import of
  `apt-mark showmanual`.
- Debian derivatives count: `debian` in `ID_LIKE` is enough.

Built with small additions: `add` of a path left out by an `exclude`
pattern (not an exact entry) is an error naming the entry; `remove` of
`~/.config/ri3/` is refused like the config file; with `--package` a
name apt does not know is a note.

Changed after the build (2026-12-08): `add` and `remove` are
subcommands of `backup`, `ri3-tool backup add` and `ri3-tool backup
remove`, as they change what `backup` takes. `backup` alone still backs
up.
