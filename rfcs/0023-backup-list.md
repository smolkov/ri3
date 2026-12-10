# List the files and packages in the backup

- RFC: 0023
- Status: draft
- Spec: [tool](../spec/tool.md) (Command line, Commands, backup add and
  backup remove, diff and status)

## Summary

A new command, `ri3-tool backup list`, shows everything that is backed
up: every file and every package, each with its state. It changes
nothing.

## Motivation

- No command answers "what is backed up?". `status` shows only what
  changed. The full list takes `git ls-files` in the repository for the
  files and reading `backup.toml` for the packages.
- `backup.toml` names sets and directories, not files. So a file that
  is in the backup by accident, such as a shell history inside a listed
  directory, goes unnoticed until it is pushed.
- A file that is left out (a secret, too large) or a listed path that
  does not exist is easy to miss. `backup` warns about the first only
  while it runs, and about the second never.

## Scope

In: `backup list` with `--files`, `--packages` and `--json`; the fix of
`status` for files taken with `--allow`, as both use the same code.

Out: listing an older backup (`backup list <rev>`); file sizes and
dates; listing all packages installed on the machine; a page in the
settings window.

## Guide-level explanation

```sh
ri3-tool backup list               # files and packages
ri3-tool backup list --files       # only the files
ri3-tool backup list --packages    # only the packages
```

```
Files (5)
   ~/.bashrc
A  ~/.config/fish/functions/fish_prompt.fish
M  ~/.config/ri3/backup.toml
   ~/.config/ri3/config.toml
D  ~/.zsh/old.zsh

Left out (2)
   ~/.config/fish/secrets.fish    line 3 looks like a key or password
   ~/.config/kanshi/config        does not exist

Packages (2)
   alacritty
P  ripgrep    not installed here
```

A file without a letter is backed up and unchanged. The letters are
those of `status`: `A` is taken by the next backup, `M` has changed
since the last one, `D` is dropped by the next one, `P` is a package
that is not installed here.

To find a file: `ri3-tool backup list --files | grep fish`.

## Reference-level explanation

All of this is **(proposal)**.

**Place.** A subcommand of `backup`, next to `add` and `remove`, which
change the same list. Like them, it does not go with `-m` and
`--allow` of `backup`.

**Files.** The files in the repository's `files/` and the live files
the next `backup` would take, each once, as `~/…`, sorted by path. The
state is the one `status` finds (`M`, `A`, `D`), else none. Host files
of other machines are in the backup and listed without a state.

**Left out.** With the reason:
- a file skipped as a secret or as larger than `max-size`, with the
  reason `backup` gives;
- an entry of `paths` that does not exist: "does not exist". A missing
  path of a set is not listed, as sets name files most machines lack.

Files matching `exclude` are not listed: the user left them out. The
section is missing when it is empty.

**Packages.** The names in `[backup.packages] debian`, in the order of
the file; `P` and "not installed here" for a missing one. Off Debian the
names are listed without a state, followed by the usual line "packages:
only Debian is supported, skipped". No packages listed: the section is
`Packages (0)`.

**Options.** `--files` prints only Files and Left out, `--packages`
only Packages; they exclude each other. With `--files`, the headings
and Left out are printed only on a terminal, so a pipe gets file lines
alone. `--packages` does the same with its heading.

**JSON.** `--json` prints one object. `--files` and `--packages` leave
out the keys of the other part.

```json
{
  "files": [{ "path": "~/.bashrc", "state": null },
            { "path": "~/.config/ri3/backup.toml", "state": "M" }],
  "left_out": [{ "path": "~/.config/kanshi/config", "reason": "does not exist" }],
  "packages": [{ "name": "ripgrep", "system": "debian", "installed": false }]
}
```

`installed` is `null` off Debian.

**Errors and exit code.** 0 when the list was printed, also with
changes: unlike `status`, it is not a check. An invalid `backup.toml`,
or `[backup]` still in the config, is the usual error. No repository is
the usual error too, except with `--packages`, which does not need one.

**No network.** It never fetches, so it is fast and works offline;
`status` stays the command that looks at the remote.

**Files taken with `--allow`.** `backup` remembers them in
`ri3-backup.toml`, but `status` does not read that, so it shows such a
file as `D` although the next backup keeps it. The reading moves to a
function that `backup`, `status` and `backup list` share.

## Testing

- Integration tests in a temp home, as in `tests/repo.rs`: each state;
  a secret, a too large file and a missing path under Left out; an
  excluded file not listed; another machine's host file; `--json`.
- Packages with the fake `dpkg-query` of `tests/packages.rs`:
  installed, missing, none listed, not Debian, no repository.
- `status` and `backup list` show a file taken with `--allow` as
  unchanged.

## Implementation plan

1. **Files taken with `--allow` in `status`**
   - Status: todo
   - Files: `ri3-tool/src/commands/backup.rs`, `commands/mod.rs`,
     `commands/status.rs`, `tests/repo.rs`
   - Result: `status` no longer shows them as `D`.
   - Tests: `status` after `backup --allow`.
2. **`backup list`**
   - Status: todo
   - Files: `ri3-tool/src/cli.rs`, `commands/list.rs`,
     `commands/backup.rs`, `spec/tool.md`, `readme.md`, `todo.md`
   - Result: the command with its options and `--json`; its completion
     and help come from clap.
   - Tests: all others above.

## Open questions

1. **All files or a summary?** A real backup has 244 files, most of
   them from one theme directory. Proposed: print all, as asked for. The
   other way is one line per entry of `backup.toml` with its number of
   files, and all files with `--all`.
