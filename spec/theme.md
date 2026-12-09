# Theme

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

One theme sets the colours of everything `ri3` draws: window borders
and title bars, the status bar, the settings window, and every internal
panel (runner, command panel, lock screen, sound, Wi-Fi and Bluetooth
UIs). Changing the theme changes all of them at once.

Built in [RFC 0010](../rfcs/0010-themes.md), except the desktop
background, `title-bar = false` and switching light and dark by the
time of day. Urgent windows do not exist yet, so `urgent-border` is
resolved but not drawn.

```toml
[theme]
name  = "ri3-dark"          # built-in or a file in themes/
light = "ri3-light"         # what `theme toggle` switches between
dark  = "ri3-dark"
font  = "sans 10"           # every UI; `[bar] font` wins for the bar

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
border-width       = 2      # pixels, 0 to 20
focused-border     = "accent 60%"   # 60 % accent, 40 % background
unfocused-border   = "surface"
urgent-border      = "urgent"
focused-title      = "accent"
focused-title-text = "background"
title              = "surface"
title-text         = "text-muted"

[theme.bar]                 # optional: overrides for the status bar
background = "#15171b"
```

**Colour roles.** The palette holds eight base colours. Each part of
`ri3` takes its colours from these roles, so a theme only has to set
the palette. A palette colour is a hex colour (`#rrggbb` or
`#rrggbbaa`). An override is a hex colour, the name of a palette
role, as in `focused-border = "accent"`, or a role and a percent, as in
`"accent 60%"`; a role means the palette's colour. A percent mixes that
role with the palette's `background`: `n` % of the role, per channel in
sRGB, rounded, alpha alike; `n` is 0 to 100, and `background` itself
cannot be mixed. Built in [RFC 0017](../rfcs/0017-focus-border-and-mouse-warping.md).
Anything else rejects the config with the line and the reason.

| Part | Colours it uses |
|------|-----------------|
| Window borders | `accent 60%` focused (softer than the full accent), `surface` unfocused, `urgent` urgent. |
| Title bars (tabbed, stacked) | `accent` background and `background` text focused; `surface` and `text-muted` otherwise. |
| Status bar | `background`; workspaces in `surface`, focused one in `accent`, urgent one in `urgent`; block text in `text`, a block's warning state in `warning`, critical in `urgent`. |
| Settings, sound, Wi-Fi, Bluetooth | `background` window, `surface` rows and fields, `accent` buttons, switches and sliders, `urgent` errors, `success` connected states. |
| Runner, command panel | `background` panel, `accent` selected row, `text-muted` descriptions and key bindings. |
| Lock screen | `background`; the password field is `accent` while typing, `urgent` after a wrong password, `success` on unlock. |

**Overrides.** `[theme.windows]` takes the keys above; each defaults to
the role shown. `[theme.bar]`, `[theme.panels]` and `[theme.lock]` take
any of the eight role names: a palette of that part's own, for users
who want a part to differ. *Panels* are every UI but the bar and the
lock screen: the runner, the command, theme and quick panels, and the
settings window. `title-bar = false`, to hide title bars in tabbed and
stacked layouts, comes later; it loads with a warning.

**Font.** `[theme] font` is the font of every UI, `sans 10` by default.
`[bar] font` sets the bar's alone; without it the bar takes the
theme's.

**Light or dark.** A theme is light when its `background` has a
relative luminance above 0.5, else dark. `theme toggle`, the theme
panel and the settings window go by it.

**Background (proposal).** The desktop background (a colour, by
default the palette's `background`, or an image) is set in `[background]`
and on the [Appearance page](settings.md) of the settings window.

**Built-in themes.** `ri3-dark` (the default) and `ri3-light`, then, by
name: `atom-one-dark`, `flexoki-dark`, `flexoki-light`,
`material-oceanic`, `monokai`, `nightfox`, `nord`, `one-light`,
`solarized-dark` and `tokyo-night`, after the editor colour schemes of
those names. `flexoki-light`, `one-light` and `ri3-light` are light.
Each meets WCAG AA contrast (4.5:1) for `text` on `background` and
`surface`, and for `text-muted` on `background`. A role a theme does
not set comes from `ri3-dark`.

**Theme files.** A file at `$XDG_CONFIG_HOME/ri3/themes/<name>.toml`
(next to the config) holds the `[theme.*]` tables above and is used
with `name = "<name>"`. `name`, `light`, `dark` and `font` in a theme
file are ignored with a warning: they belong in the config. A name is
letters, digits, `-` and `_`; other files are skipped. A file with the
name of a built-in theme is listed with that error. The directory is
read again at `reload`, by every `theme` command and for every list,
so a new file shows up at once.

Values in the main config win over the theme, whichever theme is
applied, so a user can take a theme and change one colour.

**Behaviour.**

- `reload` and the theme commands below apply a theme to the
  compositor and to every running UI at once, without restarting them.
  The core sends the resolved colours to the UIs as the `theme` event;
  `get_theme` gives the theme in use and `get_themes` the list (see
  [IPC](architecture.md#ipc)). A UI started without `ri3` uses
  `ri3-dark`.

**Commands.**

| Command | Does |
|---------|------|
| `theme <name>` | Apply theme `<name>` for this session. |
| `theme <name> save` | Apply it and write `theme.name` to the config, so it stays after a restart. |
| `theme next` / `theme prev` | Apply the next or previous theme in the list, by name. |
| `theme toggle` | Switch between `theme.light` and `theme.dark` (default `ri3-light` and `ri3-dark`). |
| `theme list` | Print the available themes, one per line, `*` before the current one, a broken one with its error. For scripts and `ri3msg`. |
| `theme-panel` | Open the [theme panel](panels.md#theme-panel). |

- The list of themes is the built-in themes followed by the files in
  `themes/`, sorted by name. A theme file that fails to load is listed
  with its error and cannot be applied.
- `next` and `prev` skip themes that fail to load and wrap around.
  `toggle` goes to `dark` from a light theme and to `light` otherwise.
- `save` writes `[theme] name` (or removes it for `ri3-dark`), keeping
  the rest of the file, and reloads.
- A theme applied with `theme <name>` (without `save`) lasts until the
  next `reload` or restart, which go back to the config's theme.
- An invalid colour, an unknown role name, or a missing theme file
  rejects the config with the line and the reason, and the old theme
  stays.
- The shared UI crate turns the resolved colours into an iced `Theme`
  and the styles of `iced_audio` widgets, so every UI follows the
  theme with no colours of its own. See [UI toolkit](architecture.md#ui-toolkit).
- Apps that read the colour scheme preference (light or dark) through
  the XDG desktop portal get the one that matches the current theme:
  `ri3` runs `gsettings set org.gnome.desktop.interface color-scheme`
  with `prefer-dark` or `default` at the start of a session and when
  the theme turns light or dark, and `xdg-desktop-portal-gtk` or
  `-gnome` pass it on. Without `gsettings` nothing happens. A nested or
  headless `ri3` leaves it alone.
