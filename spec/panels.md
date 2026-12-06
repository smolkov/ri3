# Panels

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

## Application runner

- Opened by the `runner` command, bound to `Mod+d` by default; the
  same key closes it. Lists installed applications from their
  `.desktop` files.
- Typing filters the list by fuzzy match on name and keywords.
- `Enter` starts the selected application; `Escape` closes the runner.
- Recently started applications are listed first.
- A query that matches no application offers to run it as a shell
  command.
- Being built in [RFC 0004](../rfcs/0004-application-runner.md), which
  has the details.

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
