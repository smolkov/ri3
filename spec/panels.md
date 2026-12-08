# Panels

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

## Application runner

`ri3-run`, built in [RFC 0004](../rfcs/0004-application-runner.md).

```
┌────────────────────────────────────────────────┐
│ fire▏                                          │
├────────────────────────────────────────────────┤
│ Firefox                Web Browser             │  ← selected
│ Firefly                Note taking             │
└────────────────────────────────────────────────┘
```

```toml
[runner]
terminal = "foot"     # put before a Terminal=true program; default "foot"
```

**Opening and closing**

- The `runner` command starts `ri3-run`, found next to the `ri3` binary,
  then in `PATH`; bound to `Mod+d` by default. While it runs, `runner`
  stops it, so the same key opens and closes it. If it cannot start:
  ``runner`: cannot start ri3-run: <why>``.
- A layer surface, namespace `ri3-runner`, on the `overlay` layer of the
  focused output, with the keyboard. Anchored to the top, centred, a
  fifth of the output's height from the top; 600 pixels wide, or the
  output's width less 32 when narrower. As tall as the query and up to
  10 rows; with none it shows `No match`.
- Closes on `Escape`, after starting an application, when it loses the
  keyboard (a click outside), and when `ri3` goes away.
- Colours as [the theme](theme.md) says for the runner; the bar's font.

**Applications**

- From the `.desktop` files in `$XDG_DATA_HOME/applications` (default
  `~/.local/share`), then each `$XDG_DATA_DIRS` entry's `applications`
  (default `/usr/local/share:/usr/share`), with subdirectories, read
  each time it opens. The desktop id is the path below `applications/`
  with `/` as `-`; the first directory with an id wins, so a user's
  file hides the system's.
- Only `Type=Application` entries with `Name` and `Exec`. Left out:
  `NoDisplay=true`, `Hidden=true`, `OnlyShowIn` without `ri3` or
  `NotShowIn` with it, a `TryExec` program that is not found, and a file
  that cannot be read or parsed (logged).
- `Name`, `GenericName`, `Comment` and `Keywords` in the language of
  `LC_ALL`, `LC_MESSAGES` or `LANG`.
- A row shows `Name`, then `GenericName` (or `Comment`) in
  `text-muted`, each cut with "…".

**Filtering and keys**

- Empty query: recently started applications, most recent first, then
  the rest by name.
- Typing filters: every word of the query must match, fuzzily and
  smart-case, the name, generic name, a keyword or the program's file
  name; the name counts double. Recent matches first, then by score.
- `Backspace` deletes a character, `Ctrl+w` and `Ctrl+Backspace` a
  word, `Ctrl+u` all. `Up`/`Down`, `Ctrl+p`/`Ctrl+n` and
  `Shift+Tab`/`Tab` move the selection, wrapping; `Page Up`/`Page Down`
  by 10. The mouse wheel scrolls; a click on a row starts it.
- `Enter` starts the selected application. When nothing matches, the
  only row is `Run "<query>"`, which runs the query as a shell command
  through `exec`, like `dmenu_run`.

**Starting**

- `Exec` is split and its field codes replaced as the Desktop Entry
  Specification says; `%i` becomes `--icon <Icon>`, `%c` the name, `%k`
  the file, and file and URL codes are removed. `Terminal=true` apps run
  after `[runner] terminal`, a command such as `"alacritty -e"`; an
  empty one is a config error. `Path` is the working directory.
- The runner sends one `exec` command to `ri3`, so the application gets
  the session's environment and outlives the runner.
- If the program is not found, the runner stays open and shows
  `<program>: not found` in `urgent` under the query.
- Started applications go to the top of
  `$XDG_STATE_HOME/ri3/runner-history` (default `~/.local/state`): one
  desktop id per line, at most 20.
- `ri3-run --launch <id>` starts one application without the window,
  like `gtk-launch`, and counts as a start. `ri3-run --list` prints the
  ids and names the runner lists.

## Command panel

Part of `ri3-status`, built in
[RFC 0005](../rfcs/0005-command-panel.md).

```
┌────────────────────────────────────────────────────────┐
│ workspace › ▏                                          │
├────────────────────────────────────────────────────────┤
│ 1                                             Super+1  │  ← selected
│ 2                                             Super+2  │
└────────────────────────────────────────────────────────┘
```

**Opening and closing**

- The `command-panel` command opens it on the focused output, or closes
  it; bound to `Mod+Shift+p` by default. `ri3` passes it to
  `ri3-status` as a `ui` event, like the quick panels' commands, so it
  works with `[bar] enabled = false` and fails with
  `no ri3-status is running` without `ri3-status`.
- One panel at a time: it replaces an open quick panel, and
  `wifi-panel` or `sound-panel` replaces it. Hovering over a bar block
  does not.
- A layer surface, namespace `ri3-commands`, placed and sized like the
  [runner](#application-runner), in the bar's font, with the keyboard.
- Closes on `Escape`, after running a command, and when it loses the
  keyboard (a click outside, or the runner opening).

**Rows**

- With an empty query: recently run command lines, then every command
  from the command registry in its order, so a new command appears
  without extra work.
- A row shows the command, its description in `text-muted`, and on the
  right the key bound to it in the current mode, read with
  `get_bindings` each time the panel opens. A row and a binding match
  when both parse to the same command, so spacing and aliases do not
  matter; a binding to a chain matches none. A command that takes
  arguments shows a key only when the rest needs no choice.
- Typing filters as the runner does: every word must match the name
  (counts double) or the description; recent lines first, then by
  score, a match at the start of the name counting more, then in
  registry order. The keys are the runner's.

**Arguments**

- `Enter` on a command that takes arguments asks for them, one step
  each: the command and the words chosen so far stand muted before the
  query as `name ›`, and the rows are the step's choices, each with
  the key bound to the line it completes.
- Choices: directions and other fixed words; `1` to `10`, `next`,
  `prev` and `back-and-forth` for workspaces; `default` and the
  config's modes for `mode`; `(no follow)` and `follow` for
  `move container to workspace`. `exec` takes the program as typed,
  showing `Type the program` until something is typed.
- `Enter` on a choice goes to the next step, or runs the line after the
  last. A query that matches no choice is used as the word itself
  (`Run "workspace 11"`).
- `Backspace` with an empty query goes back one step; from the first,
  back to the list with the query it had.

**Running**

- The panel sends the line to `ri3`. On success it closes and puts the
  line at the top of `$XDG_STATE_HOME/ri3/command-history` (default
  `~/.local/state`; at most 20, lines that no longer parse dropped). On
  an error it stays open on the same step, with `ri3`'s error in
  `urgent` under the query.
- A line that opens a surface with the keyboard (`runner`,
  `wifi-panel`, `sound-panel`) is sent after the panel has closed, so
  the new surface gets the keyboard; its error is only logged. So
  `Super+Shift+P`, `wifi`, `Enter` opens the Wi-Fi panel without the
  mouse. `command-panel` from the panel closes it.
- Commands act on the window focused before the panel opened: the panel
  takes the keyboard, not the tree's focus.
- A query that matches no command offers `Run "<query>"`, which sends
  the query to `ri3` as typed, chains with `;` included.

## Theme panel

A quick picker for themes, like the command panel.

- Opened with `Super+Shift+T` by default, by the `theme-panel` command,
  from the command panel, or from the settings window's Appearance page.
- Lists every theme (see [Theme](theme.md)) with its name, whether it is
  light or dark, and a strip of its eight palette colours. The current
  theme is marked and selected when the panel opens.
- Typing filters the list by fuzzy match on the name.
- **Live preview:** moving the selection with the arrow keys or by
  typing applies that theme at once to borders, the bar and the panel
  itself, so the user sees it on the real desktop. **(later)** The same
  for the mouse moving over a row.
- `Enter`, or a click on a row, keeps that theme and saves it to the
  config, like `theme <name> save`. `Escape`, or clicking outside the
  panel, goes back to the theme that was active before the panel
  opened. The theme kept is marked ✓.
- A theme that fails to load is shown greyed out with its error, and
  cannot be selected.
- Opens on the focused output, above all windows, and takes keyboard
  focus. Built with iced and `iced_layershell` in `ri3-status`, beside
  the command panel, sharing the list widget with it and the runner.
  `theme-panel` again closes it.
