# Application runner

- RFC: 0004
- Status: done
- Spec: [application runner](../spec/panels.md#application-runner),
  [theme](../spec/theme.md) (runner colours),
  [architecture](../spec/architecture.md#cargo-workspace) (`ri3-run`),
  [keys](../spec/configuration.md#keys)

## Summary

Build `ri3-run`, the application runner: a list of the installed
applications from their `.desktop` files, filtered as you type, recently
started ones first; `Enter` starts the selected one. A new `runner`
command opens and closes it, bound to `Mod+d` by default. The query
field and the filtered list go into `ri3-ui`, for the command panel and
the theme panel to use later.

## Motivation

Today the only way to start a program is a key bound to `exec`, or a
terminal. i3 users press `Mod+d` for dmenu and expect something there.
The runner is one of the two UIs the spec needs for a session without
extra tools (the other is the lock screen).

## Scope

In:

- Crate `ri3-run` (the binary) and the shared list in `ri3-ui`.
- Finding and reading `.desktop` files as the freedesktop specs say:
  directories, desktop ids, localized names, the entries to hide.
- Fuzzy filtering on name, generic name, keywords and program name;
  recent applications first.
- Starting through `ri3`, with field codes removed and `Terminal=true`
  apps in a terminal.
- Command `runner`, default binding `Mod+d`, config `[runner]`.
- `ri3-run --launch <id>`: starts an application by desktop id without
  the window, like `gtk-launch`.

Out, for later RFCs:

- Icons: they need icon theme lookup and an SVG renderer.
- Desktop actions, such as Firefox's *New Private Window*.
- D-Bus activation (`DBusActivatable`): `Exec` is used.
- Calculator, file search, window switching.
- The command panel and the theme panel themselves.

## Guide-level explanation

`Mod+d` opens the runner at the top of the focused output:

```
┌────────────────────────────────────────────────┐
│ fire▏                                          │
├────────────────────────────────────────────────┤
│ Firefox                Web Browser             │  ← selected
│ Firefly                Note taking             │
└────────────────────────────────────────────────┘
```

Type to filter, move with the arrow keys, `Enter` to start, `Escape`
to close. The application opens on the workspace that was focused.

```toml
[runner]
terminal = "foot"        # runs apps marked Terminal=true: `foot htop`

[keys.bindings]
"Mod+d" = "runner"       # the default; "exec fuzzel" to use fuzzel
```

`ri3-run --launch org.gnome.Calculator` starts one application from a
key binding or a script, and counts as a start for the recent list.

## Reference-level explanation

**Program and surface**

- `runner` starts `ri3-run`, found like the bar's program: next to the
  `ri3` binary, then in `PATH`. While one runs, `runner` stops it
  (SIGTERM), so the same key opens and closes it. If it cannot start:
  ``runner`: cannot start ri3-run: <why>``.
- A layer-shell surface, namespace `ri3-runner`, on the `overlay`
  layer, keyboard `on_demand`, exclusive zone 0, on the focused output
  (asked over IPC). `ri3` gives it the keyboard when it maps (RFC 0003).
- Anchored to the top, centred, a fifth of the output's height from the
  top. 600 pixels wide, or the output's width less 32
  when narrower. As tall as the query row and up to 10 rows; with
  fewer matches it shrinks; with none it shows `No match`.
- Exits on `Escape`, after starting an application, when it loses the
  keyboard (a click outside), and when the IPC connection closes.
- Colours as [the theme](../spec/theme.md) says for the runner. Font:
  the bar's font until `[theme] font` is built.

**Applications**

- Directories: `$XDG_DATA_HOME/applications` (default
  `~/.local/share`), then each `$XDG_DATA_DIRS` entry's `applications`
  (default `/usr/local/share:/usr/share`), with subdirectories. The
  desktop id is the path below `applications/` with `/` as `-`. The
  first directory with an id wins, so a user's file hides the system's.
- From the `[Desktop Entry]` group: only `Type=Application` with `Name`
  and `Exec`. Left out: `NoDisplay=true`, `Hidden=true`, `OnlyShowIn`
  without `ri3` or `NotShowIn` with it (`XDG_CURRENT_DESKTOP=ri3`), and
  a `TryExec` program that is not in `PATH` or not executable.
- Localized `Name`, `GenericName`, `Comment` and `Keywords` are chosen
  from `LC_ALL`, `LC_MESSAGES` or `LANG`: `ll_CC@m`, `ll_CC`, `ll@m`,
  `ll`, then the plain key.
- A file that cannot be read or parsed is left out and logged; it never
  stops the runner. The files are read each time it opens; no cache.
- A row shows `Name`, then `GenericName` (or `Comment`) in
  `text-muted`, each cut with "…".

**Filtering and order**

- Empty query: recent applications, most recent first, then the rest
  by `Name`, ignoring case.
- A query is split at spaces; every part must match. Matching is fuzzy
  and smart-case, against `Name`, `GenericName`, `Keywords` and the file
  name of the `Exec` program; the best field counts, `Name` double
 .
- Matches: recent ones first, in recent order; then the rest by score,
  then by `Name`. The selection goes back to the first row on every
  change of the query.

**Keys and mouse**

- Typing adds to the query; `Backspace` deletes a character, `Ctrl+w`
  and `Ctrl+Backspace` a word, `Ctrl+u` all. The cursor stays at the
  end. The field is drawn by the runner, as in the
  Wi-Fi panel.
- `Up`/`Down`, `Ctrl+p`/`Ctrl+n` and `Shift+Tab`/`Tab` move the
  selection, wrapping; `Page Up`/`Page Down` move by 10. The list
  scrolls to keep the selection in view.
- `Enter` starts the selected application; `Escape` closes.
- When a query matches no application, the only row is
  `Run "<query>"`: `Enter` runs the query as a shell command through
  `exec`, like `dmenu_run`. It is not added to the history.
- The mouse wheel scrolls; a click on a row starts it.

**Starting**

- `Exec` is split as the Desktop Entry spec says (quoting, `\"`, `` \` ``,
  `\$`, `\\`). Field codes: `%f %F %u %U` removed, `%i` becomes
  `--icon <Icon>` when there is an `Icon`, `%c` the name, `%k` the
  file's path, `%%` a `%`; the deprecated ones are removed. An `Exec`
  that cannot be split hides the entry, logged.
- `Terminal=true`: the `[runner] terminal` command, then the program and
  its arguments.
- The words are quoted for `sh` and sent as one `exec` command over
  IPC, with `cd '<Path>' &&` first when `Path` is set. So `ri3` starts
  the application with the session's environment, and it outlives the
  runner.
- If the program is not in `PATH`, the runner stays open and shows
  `<program>: not found` in `urgent` under the query.
- After a start, the history is written, then the runner exits.

**History**

- `$XDG_STATE_HOME/ri3/runner-history` (default `~/.local/state`): one
  desktop id per line, most recent first, at most 20.
  Ids of applications that are gone are dropped when it is written. A
  file that cannot be written gives a warning; the runner still works.

**Config, command and IPC**

```toml
[runner]
terminal = "foot"     # put before a Terminal=true program; default "foot"
```

- `terminal` is a command run through `sh -c` with the program and its
  arguments after it, so `"alacritty -e"` works too. An empty value is
  an error with its line.
- `runner`: in the command registry, "Opens or closes the application
  runner". Default binding `Mod+d`.
- IPC `get_runner_config`: `{"terminal": …, "font": …}`.

## Dependencies

- `nucleo-matcher`: fuzzy matching from the Helix editor; fast,
  Unicode-aware, smart case. No other new crates: the desktop entry
  parser and the `sh` quoting are small and written here.

## Testing

- **`ri3-core`:** the `runner` command, `[runner]`, `get_runner_config`.
- **`ri3-run` unit tests:** desktop entry parsing (groups, escapes,
  localized keys, the entries left out), desktop ids and which
  directory wins, `Exec` splitting and field codes (the spec's
  examples), `sh` quoting checked by running `sh -c` on the result,
  order with and without a query, history (to the top, at most 20,
  unknown ids dropped).
- **`ri3-ui` unit tests:** the list's keys, query editing, selection
  and scrolling.
- **Smoke tests:** headless `ri3`: `ri3msg runner` maps a surface that
  takes the keyboard (`layer_focus` is `ri3-runner`); `runner` again
  removes it. `ri3-run --launch` with a test `XDG_DATA_HOME` starts an
  entry whose `Exec` writes a file, through `ri3`.
- **Manual:** in `ri3 --nested`, with this machine's applications:
  open, filter, start, recent first, `Terminal=true`, click outside.

## Implementation plan

1. **Command, config and IPC**
   - Status: done
   - Files: `ri3-core/src/command.rs`, `ri3-core/src/config/`,
     `ri3-core/src/ipc/`, `ri3-wm/src/runner.rs`
   - Result: `runner` starts and stops `ri3-run`; `Mod+d`;
     `[runner] terminal`; `get_runner_config`.
     Built with one addition: a `;` inside quotes, read as `sh` reads
     them, no longer splits a command chain, so the quoted `exec` line
     stays one command.
   - Tests: core unit tests; a unit test of the toggle.
2. **Desktop entries and starting**
   - Status: done
   - Files: `ri3-run/src/apps/`
   - Result: `ri3-run --launch <id>` and `ri3-run --list` (id and
     name, one per line, to check what the runner sees).
   - Tests: unit tests; smoke test of `--launch`.
3. **Shared list**
   - Status: done
   - Files: `ri3-ui/src/list.rs`; the panels' `Key` moves into `ri3-ui`
   - Result: query, filtering, order, selection and keys, without a
     window.
   - Tests: unit tests.
4. **Runner window**
   - Status: done
   - Files: `ri3-run/src/`
   - Result: the runner as above, with history and `Run "<query>"`.
     The time to the first frame is measured and noted here: 21 to
     25 ms from the start of the process to its first view (release
     build, headless `ri3`, 113 applications), so it stays a new
     process each time. The guide
     moves into
     `readme.md`, the behaviour into `spec/panels.md`.
   - Tests: unit tests; smoke test of open and close; manual.

## Open questions

Answered when the RFC was accepted, with its proposals:

1. A query that matches no application offers `Run "<query>"`.
2. Icons come later, with the icon theme lookup and `resvg`.
3. A new process each time the runner opens. If step 4 measures more
   than 150 ms to the first frame, a later RFC keeps it running.
4. `Mod+d` is the default binding.
