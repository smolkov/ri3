# A config file of its own for backups

- RFC: 0021
- Status: done
- Spec: [tool.md, Configuration](../spec/tool.md#configuration),
  [tool.md, Files](../spec/tool.md#files),
  [tool.md, backup add and backup remove](../spec/tool.md#backup-add-and-backup-remove),
  [configuration.md](../spec/configuration.md)

## Summary

The settings of `ri3-tool`, today the `[backup]` section with
`[backup.github]`, `[backup.gitlab]` and `[backup.packages]`, move out of
the `ri3` config into their own file next to it:
`$XDG_CONFIG_HOME/ri3/backup.toml`. `ri3` no longer reads them, and
`ri3-tool` reads only the new file: there is no fallback to the old
place. A config that still has `[backup]` stops the backup commands
until `doctor --fix` has moved it.

## Motivation

- **A tool setting can break the session.** `ri3` checks `[backup]`
  although it never uses it. A wrong `paths` entry or package name
  rejects the whole config on `reload`, so a change of the backup list
  keeps a new key binding from loading.
- **Two writers, one file.** `backup add`, `backup remove`, `remote`
  and `setup` rewrite the session config, which the settings window also
  writes. Each `backup add` is checked like a `reload`, theme included,
  for a list `ri3` ignores.
- **Clear ownership.** The config is what the session does; the backup
  list is what one program copies. A user who shares a config does not
  always want to share the backup remote and token settings with it.
- The default config written by `init` gets shorter.

## Scope

In:

- The file `backup.toml`, its place and its content.
- `ri3` stops reading `[backup]`; a `[backup]` left in the config is a
  warning, not an error.
- `ri3-tool` reads and writes only `backup.toml`; a `[backup]` left in
  the config is an error for the commands that need it.
- Moving the section: `doctor config --fix`, and `restore` of an old backup.
- `init` writes a default `backup.toml`.

Out:

- New settings for the tool; the keys of `[backup]` stay as they are.
- A host file for `backup.toml`: there is one file, shared by every
  machine (decided).
- A fallback to `[backup]` in the config (decided: none).

## Guide-level explanation

```toml
# ~/.config/ri3/backup.toml — settings of ri3-tool; ri3 does not read it
[backup]
remote = "git@github.com:alice/desktop-config.git"
sets   = ["ri3", "terminal", "gtk"]
paths  = ["~/.config/nvim/"]

[backup.packages]
debian = ["alacritty", "ripgrep"]
```

The keys are those of [tool.md, Configuration](../spec/tool.md#configuration);
only the file changes. `ri3-tool backup add` and `remote` now write here.
`backup.toml` is under `~/.config/ri3/`, so the always-on `ri3` set backs
it up and `sync` carries it to the other machines.

A config with `[backup]` from before:

```
$ ri3-tool backup
error: the config still has [backup]; run `ri3-tool doctor config --fix`
       to move it to backup.toml
$ ri3-tool doctor
config     error    [backup] belongs in ~/.config/ri3/backup.toml now
                    fix: ri3-tool doctor config --fix
$ ri3-tool doctor config --fix
moved [backup] from ~/.config/ri3/config to ~/.config/ri3/backup.toml
```

## Reference-level explanation

Built; the behaviour is in the spec:

- The file, its content and who writes it:
  [tool.md, Configuration](../spec/tool.md#configuration).
- `ri3` skipping `[backup]`, the stop in `ri3-tool`, the move, host
  files and older machines:
  [tool.md, Backup settings in the config](../spec/tool.md#backup-settings-in-the-config).
- The default file from `init`: [tool.md, init](../spec/tool.md#init).
- `backup add` and `remove`:
  [tool.md, backup add and backup remove](../spec/tool.md#backup-add-and-backup-remove).
- The `config` check: [tool.md, doctor](../spec/tool.md#doctor).

**Decisions while building**

- **`restore` and `setup` move the section.** Restoring a backup made
  before this change brings `[backup]` back into the config, and
  `restore` re-reads the settings for its last backup; the stop would
  end it half done. So `restore`, and `setup` through it, move the
  section as `doctor config --fix` does, and say so. The other writers
  still only stop.
- **The cut is checked for exactness**, not with the checks of
  `reload`: the config without the section and the cut section must
  parse to exactly what the whole config held. A config with an error
  elsewhere can still be moved, and the stop would trap the user
  otherwise. The cut goes by header lines, so comments stay where they
  belong; dotted `backup.*` keys at the top fall back to `toml_edit`.
- **`init --force` keeps `backup.toml`** instead of moving it aside: it
  holds no values `init` would set from the machine.
- **`login`** needs the settings (the GitLab server) and stops too.
- **Code.** The module stays `ri3_core::config::backup`, with
  `parse_file`, `path`, `config_has_section`, `cut_section` and
  `MOVED_WARNING`; `ri3_core::config::backup_defaults_toml` is the
  default file. `ri3-tool` reads, writes and moves it in
  `crates/ri3-tool/src/backup_file.rs`.

## Testing

- `ri3-core`: `backup.toml` parses as `[backup]` did (the existing backup
  tests move over); an unknown key is rejected with its line; a config
  with an invalid `[backup]` loads, with the warning.
- `ri3-tool`, against temporary homes: settings come only from
  `backup.toml`; with `[backup]` in the config each guarded command
  stops and changes no file; `backup add` writes `backup.toml` and
  leaves the config byte for byte unchanged; the move
  keeps comments, refuses to overwrite a different `[backup]`, and puts
  `backup.toml` back when the config cannot be written; `init` writes a
  `backup.toml` that parses; `doctor config` reports the old place.

## Implementation plan

1. **The file in `ri3-core`**
   - Status: done
   - Files: `crates/ri3-core/src/config/{backup,mod,defaults}.rs`
   - Result: `backup.toml` parses; `ri3` skips `[backup]` with a
     warning; the section can be cut out of a config.
   - Tests: parsing, the warning, editing.
2. **`ri3-tool` reads and writes `backup.toml`**
   - Status: done
   - Files: `crates/ri3-tool/src/backup_file.rs`, `commands/*.rs`,
     `tests/backup_file.rs` and the tests that wrote `[backup]`
   - Result: settings read from `backup.toml` only, the guard, writers
     write `backup.toml`.
   - Tests: reading, the guard, writers.
3. **`init` and `doctor`**
   - Status: done
   - Files: `commands/init.rs`, `commands/restore.rs`,
     `doctor/{config,mod,backup}.rs`
   - Result: a default `backup.toml`; `doctor config` reports and moves
     the old section.
   - Tests: `init` output, `doctor config --fix`, `setup` from a backup
     made before.
4. **Spec and docs**
   - Status: done
   - Files: `spec/tool.md`, `spec/configuration.md`, `readme.md`,
     `todo.md`
   - Result: the spec describes `backup.toml`; this RFC keeps links.

## Open questions

None.
