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

- Opened with `Super+Shift+P` by default, or by the `command-panel`
  command. The key can be rebound in the config.
- Lists every `ri3` command, with its description and its key binding,
  if any. The list is built from the command registry, so a new command
  appears in the panel without extra work.
- Typing filters the list by fuzzy match on name and description.
  Recently run commands are listed first.
- Arrow keys move the selection. `Enter` runs the selected command;
  `Escape` closes the panel.
- A command that needs arguments asks for them in the panel before it
  runs, offering choices where they are known, such as workspace names
  or `left`, `right`, `up`, `down`.
- If a command fails, the panel stays open and shows the error.
- **Opening other panels:** commands that open a panel or window, such
  as `wifi-panel`, `sound-panel`, `theme-panel` or `settings`, are
  listed like any other command. Running one closes the command panel
  first, then opens the other panel, which takes keyboard focus. So
  `Super+Shift+P`, typing `wifi` and pressing `Enter` opens the Wi-Fi
  quick panel without the mouse.
- Opens on the focused output, above all windows, and takes keyboard
  focus. Built with iced and `iced_layershell`. See
  [UI toolkit](architecture.md#ui-toolkit).

## Theme panel

A quick picker for themes, like the command panel.

- Opened with `Super+Shift+T` by default, by the `theme-panel` command,
  from the command panel, or from the settings window's Appearance page.
- Lists every theme (see [Theme](theme.md)) with its name, whether it is
  light or dark, and a strip of its eight palette colours. The current
  theme is marked and selected when the panel opens.
- Typing filters the list by fuzzy match on the name.
- **Live preview:** moving the selection with the arrow keys or the
  mouse applies that theme at once to borders, the bar and the panel
  itself, so the user sees it on the real desktop.
- `Enter` keeps the selected theme and saves it to the config, like
  `theme <name> save`. `Escape`, or clicking outside the panel, goes
  back to the theme that was active before the panel opened.
- A theme that fails to load is shown greyed out with its error, and
  cannot be selected.
- Opens on the focused output, above all windows, and takes keyboard
  focus. Built with iced and `iced_layershell`, sharing the list
  widget with the command panel and the runner.
