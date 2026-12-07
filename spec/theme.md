# Theme

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

One theme sets the colours of everything `ri3` draws: window borders
and title bars, the status bar, the settings window, and every internal
panel (runner, command panel, lock screen, sound, Wi-Fi and Bluetooth
UIs). Changing the theme changes all of them at once.

```toml
[theme]
name = "ri3-dark"           # built-in or a file in themes/
font = "sans 10"

[theme.palette]             # base colours; everything else derives from them
background = "#1c1f24"      # window, bar and panel backgrounds
surface    = "#2a2e35"      # cards, list rows, input fields
text       = "#d8dee9"
text-muted = "#8a919c"      # descriptions, hints, inactive text
accent     = "#5e9ee6"      # focus, selection, active workspace, sliders
urgent     = "#e06c75"      # urgent windows, errors
warning    = "#e5c07b"
success    = "#98c379"

[theme.windows]             # optional: overrides for window decorations
border-width = 2
focused-border   = "accent"
unfocused-border = "surface"
urgent-border    = "urgent"
title-bar        = true     # title bars in tabbed and stacked layouts

[theme.bar]                 # optional: overrides for the status bar
background = "#15171b"
```

**Colour roles.** The palette holds eight base colours. Each part of
`ri3` takes its colours from these roles, so a theme only has to set
the palette. A value can be a hex colour (`#rrggbb` or `#rrggbbaa`) or
the name of a palette role, as in `focused-border = "accent"`.

| Part | Colours it uses |
|------|-----------------|
| Window borders | `accent` focused, `surface` unfocused, `urgent` urgent. |
| Title bars (tabbed, stacked) | `accent` background and `background` text focused; `surface` and `text-muted` otherwise. |
| Status bar | `background`; workspaces in `surface`, focused one in `accent`, urgent one in `urgent`; block text in `text`, a block's warning state in `warning`, critical in `urgent`. |
| Settings, sound, Wi-Fi, Bluetooth | `background` window, `surface` rows and fields, `accent` buttons, switches and sliders, `urgent` errors, `success` connected states. |
| Runner, command panel | `background` panel, `accent` selected row, `text-muted` descriptions and key bindings. |
| Lock screen | `background`; the password field is `accent` while typing, `urgent` after a wrong password, `success` on unlock. |

**Overrides.** `[theme.windows]`, `[theme.bar]`, `[theme.panels]` and
`[theme.lock]` can set any of their colours directly, for users who
want a part to differ from the palette.

**Background (proposal).** The desktop background (a colour, by
default the palette's `background`, or an image) is set in `[background]`
and on the [Appearance page](settings.md) of the settings window.

**Built-in themes.** `ri3-dark` (the default) and `ri3-light`. Both
meet WCAG AA contrast (4.5:1) for text on its background.

**Theme files.** A file at `$XDG_CONFIG_HOME/ri3/themes/<name>.toml`
holds the same tables as above and is used with `name = "<name>"`.
Values in the main config win over the theme file, so a user can take
a theme and change one colour.

**Behaviour.**

- `reload` and the theme commands below apply a theme to the
  compositor and to every running UI at once, without restarting them.
  The core sends the resolved colours to the UIs over IPC.

**Commands.**

| Command | Does |
|---------|------|
| `theme <name>` | Apply theme `<name>` for this session. |
| `theme <name> save` | Apply it and write `theme.name` to the config, so it stays after a restart. |
| `theme next` / `theme prev` | Apply the next or previous theme in the list, by name. |
| `theme toggle` | Switch between `theme.light` and `theme.dark` (default `ri3-light` and `ri3-dark`). |
| `theme list` | Print the available themes, one per line, marking the current one. For scripts and `ri3msg`. |
| `theme-panel` | Open the [theme panel](panels.md#theme-panel). |

- The list of themes is the built-in themes followed by the files in
  `themes/`, sorted by name. A theme file that fails to load is listed
  with its error and cannot be applied.
- A theme applied with `theme <name>` (without `save`) lasts until the
  next `reload` or restart, which go back to the config's theme.
- An invalid colour, an unknown role name, or a missing theme file
  rejects the config with the line and the reason, and the old theme
  stays.
- The shared UI crate turns the resolved colours into an iced `Theme`
  and the styles of `iced_audio` widgets, so every UI follows the
  theme with no colours of its own. See [UI toolkit](architecture.md#ui-toolkit).
- Apps that read the colour scheme preference (light or dark) through
  the XDG desktop portal get the one that matches the current theme.
