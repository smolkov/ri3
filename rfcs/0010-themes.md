# Themes

- RFC: 0010
- Status: done
- Spec: [theme](../spec/theme.md), [theme panel](../spec/panels.md#theme-panel),
  [settings](../spec/settings.md) (Appearance page),
  [status bar](../spec/status-bar.md) (`font`),
  [architecture](../spec/architecture.md#ui-toolkit)

## Summary

Build what [Theme](../spec/theme.md) describes. Every part of `ri3` draws in
`ri3-dark` today, and `[theme]` is ignored with a warning. This RFC covers:

- `[theme]` in the config, and twelve built-in themes: `ri3-dark` and
  `ri3-light`, and ten well-known editor colour schemes from Nord to
  Solarized.
- Theme files in `themes/`.
- Applying a theme live to the compositor and every UI.
- The `theme` commands.
- The theme panel.
- The Theme and Colours parts of the settings window's Appearance page.

## Motivation

- A theme is the most visible thing a user changes, and the only thing
  still fixed in code.
- Every UI already takes its colours from `ri3_core::theme::Theme`, so
  the colours have a single source. The only missing piece is where they
  come from.
- The Appearance page is the last page of the settings window from
  RFC 0008 that is still missing.

## Scope

In:

- The palette, role names as values, and the overrides.
- `[theme] font`, `light` and `dark`.
- Theme files, the theme list and errors.
- `theme <name> [save]`, `next`, `prev`, `toggle`, `list` and
  `theme-panel`.
- Live apply over IPC.
- The theme panel.
- The Appearance page's Theme and Colours sections, and the colour
  scheme preference for apps.

Out, left for later:

- The desktop background (`[background]`, colour or image) and the
  Background section of the Appearance page.
- Switching between light and dark automatically by time or sunset.
- Importing a theme through a file dialog.
- `[theme.windows] title-bar = false`.

## Guide-level explanation

```toml
[theme]
name  = "nord"             # built in; or a file in themes/
light = "flexoki-light"    # what `theme toggle` switches between
dark  = "nord"
font  = "Inter 10"         # every UI; `[bar] font` still wins for the bar

[theme.palette]
accent = "#81a1c1"         # one colour changed on top of nord

[theme.windows]
border-width = 3
```

- `Super+Shift+T` opens the theme panel.
  - The arrow keys preview each theme on the real desktop.
  - `Enter` keeps the selected theme; `Escape` goes back to the one from
    before.
- `ri3msg theme toggle` switches between light and dark.
- `ri3msg theme list` prints the themes and marks the current one with
  `*`:

  ```
    ri3-dark
    ri3-light
    atom-one-dark
    flexoki-dark
    flexoki-light
    material-oceanic
    monokai
  * nord
    nightfox
    one-light
    solarized-dark
    tokyo-night
    broken (line 3: `acent` is not a palette role)
  ```

- `settings appearance` shows every theme as a small preview. Its
  Colours section edits the palette with a live preview.

## Reference-level explanation

**Built-in themes.** The list starts with `ri3-dark` (the default) and
`ri3-light`, then the others sorted by name. Theme files come after.
The colours of the source schemes are kept wherever they can be. Where
a source has no muted text colour that meets 4.5:1 (its comment colour
is usually darker), a lighter tone of its grey takes that role.

| Name | background | surface | text | text-muted | accent | urgent | warning | success |
|------|------------|---------|------|------------|--------|--------|---------|---------|
| `ri3-dark` | `#1c1f24` | `#2a2e35` | `#d8dee9` | `#8a919c` | `#5e9ee6` | `#e06c75` | `#e5c07b` | `#98c379` |
| `ri3-light` | `#f5f6f8` | `#e6e8ec` | `#24292f` | `#57606a` | `#0969da` | `#cf222e` | `#9a6700` | `#1a7f37` |
| `atom-one-dark` | `#282c34` | `#323842` | `#abb2bf` | `#9198a3` | `#61afef` | `#e06c75` | `#e5c07b` | `#98c379` |
| `flexoki-dark` | `#100f0f` | `#1c1b1a` | `#cecdc3` | `#878580` | `#4385be` | `#d14d41` | `#d0a215` | `#879a39` |
| `flexoki-light` | `#fffcf0` | `#f2f0e5` | `#100f0f` | `#6f6e69` | `#205ea6` | `#af3029` | `#ad8301` | `#66800b` |
| `material-oceanic` | `#263238` | `#2e3c43` | `#b0bec5` | `#8fa1aa` | `#80cbc4` | `#f07178` | `#ffcb6b` | `#c3e88d` |
| `monokai` | `#272822` | `#3e3d32` | `#f8f8f2` | `#a59f85` | `#66d9ef` | `#f92672` | `#e6db74` | `#a6e22e` |
| `nightfox` | `#192330` | `#29394f` | `#cdcecf` | `#aeafb0` | `#719cd6` | `#c94f6d` | `#dbc074` | `#81b29a` |
| `nord` | `#2e3440` | `#3b4252` | `#eceff4` | `#a3abba` | `#88c0d0` | `#bf616a` | `#ebcb8b` | `#a3be8c` |
| `one-light` | `#fafafa` | `#ebebec` | `#383a42` | `#62656f` | `#4078f2` | `#e45649` | `#c18401` | `#50a14f` |
| `solarized-dark` | `#002b36` | `#073642` | `#93a1a1` | `#839496` | `#268bd2` | `#dc322f` | `#b58900` | `#859900` |
| `tokyo-night` | `#1a1b26` | `#24283b` | `#c0caf5` | `#8189b4` | `#7aa2f7` | `#f7768e` | `#e0af68` | `#9ece6a` |

- `flexoki-light`, `one-light` and `ri3-light` are light, and the rest
  are dark (see *Resolution*).
- Each built-in theme is a TOML file in `ri3-core`, included with
  `include_str!` and parsed by the same code as theme files. A test
  checks that each one loads.
- The defaults of `[theme] light` and `dark` stay `ri3-light` and
  `ri3-dark`.
- **Credits:** the schemes are MIT-licensed, apart from Monokai, a
  colour scheme with no licence file whose colours are widely reused.
  `readme.md` names each source and its author. The names are those of
  the schemes, so users find them.

**Values.** A colour is written `#rrggbb` or `#rrggbbaa`, or as one of
the eight role names of [Theme](../spec/theme.md#theme), written in
kebab case. A role used as a value means the palette's colour for that
role. A role may not name itself or another role. Anything else is an
error with the line and the reason.

**Overrides** **(proposal)**, with their keys defined here since the
spec does not list them:

- `[theme.windows]`:
  - `border-width`: 0 to 20 pixels, default 2.
  - `focused-border`, `unfocused-border` and `urgent-border`.
  - `focused-title` and `focused-title-text`.
  - `title` and `title-text`.
  - The defaults are the roles in the spec's table.
- `[theme.bar]`, `[theme.panels]` and `[theme.lock]` hold any of the
  eight role names, a partial palette for that part.
  - "Panels" means every UI other than the bar and the lock screen: the
    runner, the command panel, the quick panels, the theme panel and the
    settings window.

**Resolution.** These steps run in order, and a later step wins:

1. The built-in theme, or the theme file `name` points to.
2. The tables in the main config.
3. The roles used as values are filled in.

The result is a `Resolved` theme with these parts:

- `name`
- `variant`: `light` when the relative luminance of `background` is
  above 0.5, otherwise `dark` **(proposal)**. This avoids a new key.
- `palette`
- `windows`
- `bar`, `panels` and `lock`: one full palette each.
- `font`

**Font** **(proposal)**: `[theme] font` is the font of every UI and
defaults to `sans 10`. `[bar] font` sets the bar's font only, and when
it is unset the bar takes the theme's font.

**Theme files.**

- A file is `$XDG_CONFIG_HOME/ri3/themes/<name>.toml` and holds the
  `[theme.*]` tables above.
- Its `name`, `light`, `dark` and `font` keys are ignored, with a
  warning.
- The directory is read fresh at `reload`, at every `theme` command and
  whenever a UI asks for the list. A new file therefore shows up without
  a restart.
- A file name that is not a valid name (letters, digits, `-` and `_`)
  is skipped.
- A built-in name wins over a file with the same name, and the list
  marks that file as shadowed.

**Session theme.**

- `theme <name>` sets a session theme in the compositor. `reload` and a
  restart drop it and go back to the config's theme.
- `save` writes `[theme] name` and then reloads. A theme file must not
  change the config's other values, so it doesn't.
- For this, the config writer of `ri3-settings` (`config_file.rs`)
  moves to `ri3_core::config::edit`. The compositor and the settings
  window then share it.

**IPC.**

- `get_theme` returns the resolved theme as JSON: colours as `#rrggbbaa`
  strings, plus `name`, `variant`, `font`, `windows`, `bar`, `panels`
  and `lock`.
- `get_themes` returns the list. Each entry has `name`, `variant`,
  `palette`, `current`, `builtin` and `error`.
- The new event `theme` carries the same data as `get_theme`. It is
  sent whenever the applied theme changes: a theme command, a `reload`
  that changes it, or the colour editor's *Apply*.
- `theme list` replies with the text shown above. Its command reply
  gains an optional `output` string **(proposal)**.

**Applying.**

- The compositor redraws borders, title bars and its clear colour from
  `windows` and `palette.background`.
- `ri3-ui` gets a `theme_stream()` that subscribes to the `theme`
  event and yields `Resolved`.
  - `ri3-status`, `ri3-run`, `ri3-lock` and `ri3-settings` read
    `get_theme` at start and then follow the stream. They swap the iced
    `Theme` without reopening a surface.
  - A UI started without `ri3` running keeps `ri3-dark`.

**Commands.** See [Theme](../spec/theme.md#theme).

- `next` and `prev` move through the list in its sort order, skip
  broken files and wrap around.
- `toggle` switches to `dark` when the current variant is light, and
  to `light` otherwise.
- An unknown or broken theme gives an error and the theme stays.
- There is one command registry entry each for `theme`, `theme toggle`
  and `theme-panel`, so the command panel finds them.

**Theme panel.** It is built as [the spec](../spec/panels.md#theme-panel)
says, in `ri3-status` next to the command panel, and uses `list_view`.

- A new `UiAction::ThemePanel` opens it. `Super+Shift+T` is bound to
  `theme-panel` by default.
- **Preview:** moving the selection sends `theme <name>`.
- **Escape:** sends the theme that was current when the panel opened.
- **Enter:** sends `theme <name> save`.

**Appearance page** in `ri3-settings`, with the Theme and Colours
sections of [Settings](../spec/settings.md):

- **Previews:** each theme in the grid is drawn by one shared
  `preview(&Resolved)` widget. It shows a window with a focused border
  and a title, a bar strip and a panel row. The Colours editor uses the
  same widget.
- **Manage themes:**
  - *Duplicate* writes `themes/<name>-copy.toml` from the resolved
    palette.
  - *Rename* and *Delete* act on files only.
  - *Open folder* runs `xdg-open`. Import is out of scope.
- **Colour picker** **(proposal)**: iced has none. Each role has a hex
  field, a swatch, and sliders for hue, saturation and lightness.
  - Changes show in the preview only.
  - *Apply* writes the changed roles to `[theme.palette]` and reloads.
  - *Revert* drops them.
  - *Reset* on one role removes its key.
- **Overrides:** a collapsed section for the overrides. Each key is a
  role picked from a list, or a colour of its own.
- **Contrast:** a role whose contrast with its background falls below
  4.5:1 is marked with a warning, for `text` and `text-muted` on
  `background` and `surface`. The warning does not block saving.

**Colour scheme for apps** **(proposal)**: when the variant changes, the
compositor runs
`gsettings set org.gnome.desktop.interface color-scheme prefer-dark`
(or `default`), if `gsettings` exists. `xdg-desktop-portal-gtk` and
`-gnome` pass this to apps as the portal's `color-scheme`. A failure is
logged and does nothing else.

## Dependencies

None new. `toml_edit` moves from `ri3-settings` into `ri3-core`.

## Testing

- **Unit tests** in `ri3-core`:
  - Parsing values and roles, and each error with its line.
  - The resolution order.
  - Light or dark from luminance.
  - The theme list, with broken and shadowed files.
  - `next`, `prev` and `toggle`.
  - Every built-in theme loads, and meets 4.5:1 for `text` on
    `background` and `surface`, and for `text-muted` on `background`.
- **IPC tests:** `get_theme` and `get_themes`, and the `theme` event
  after `theme <name>` and after `reload`.
- **Smoke test** against a headless `ri3`:
  - `theme ri3-light` changes the border colour that `get_tree` reports
    as drawn.
  - `theme ri3-light save` writes the key.
- **Page and panel tests:** the editor's apply, revert and reset; the
  panel's preview, then `Escape`.

## Implementation plan

1. **Theme model and config**
   - Status: done
   - Files: `ri3-core` `theme.rs`, `themes/*.toml` (new),
     `config/theme.rs` (new), `config/mod.rs`, `readme.md` (credits)
   - Result: `[theme]` loads and is checked. Theme files and the list
     work. The twelve built-in themes exist. Nothing draws with them yet.
   - Tests: unit tests above.
2. **Apply everywhere**
   - Status: done
   - Files: `ri3-core` `ipc`, `ri3-wm` render and state, `ri3-ui`, and
     the apps of `ri3-status`, `ri3-run`, `ri3-lock` and `ri3-settings`
   - Result: the config's theme and font are used everywhere and follow
     `reload` live.
   - Tests: IPC tests and the smoke test.
3. **Theme commands**
   - Status: done
   - Files: `ri3-core` `command.rs`, `config/edit.rs` (moved), `ri3-wm`,
     `ri3-settings` imports
   - Result: `theme …` works, including `save`, and the commands are in
     the registry.
   - Tests: command parsing; `save` writes and reloads.
4. **Theme panel**
   - Status: done
   - Files: `ri3-status` `panels/theme.rs`, `ri3-core` `UiAction`, the
     default bindings
   - Result: `Super+Shift+T` previews, keeps and reverts themes.
   - Tests: panel tests.
5. **Appearance page**
   - Status: done
   - Files: `ri3-settings` `pages/appearance.rs` and `preview.rs`
   - Result: the theme grid, light and dark, the management buttons, the
     colour editor and the overrides. `settings appearance` is built.
   - Tests: page tests.
6. **Colour scheme for apps**
   - Status: done
   - Files: `ri3-wm`
   - Result: GTK and portal apps follow light or dark.
   - Tests: the command that would run, for each variant.

## Decisions

The user answered the open questions on 2026-12-07, each as proposed:

- **Colour scheme for apps:** set through `gsettings`.
- **Font:** `[theme] font` covers every UI, and `[bar] font` overrides
  it for the bar.
- **Background:** left for an RFC of its own.
- **Light or dark:** derived from the background's luminance; there is
  no `variant` key.

## Notes from building

- **Palette values:** a palette value must be a colour. Role names are
  for overrides only, so no role can refer to another, and there are no
  loops to check.
- **Unset roles:** a theme file that leaves out roles gets them from
  `ri3-dark`.
- **Built-in themes:** they are TOML files in `ri3-core/src/theme/themes/`,
  read by the same parser as user theme files. A test checks each one
  for contrast.
- **Config tables:** they apply on top of whichever theme is shown, so
  an accent changed in the config stays when the theme changes, as the
  spec says.
- **Errors:** `Config::parse` cannot read theme files, so
  `Config::load` and the config writer check that the config's theme
  loads. A missing or broken theme rejects the config with the line of
  `name`.
- **UIs following the theme:** `ri3-ui` has `theme::current()` (a
  `get_theme` request at start) and `theme::stream()` (a connection
  subscribed to `theme` events). The bar, the runner, the lock screen
  and the settings window use both. The bar draws its own surfaces with
  `[theme.bar]` and its panels with `[theme.panels]`.
- **Theme panel:** it uses the command panel's surface and the shared
  list. A new `Swatches` row shows the eight palette colours. A click
  keeps a theme. Hovering does not preview yet.
- **Redraw:** a new background colour is not damage, so a theme change
  redraws every screen in full.
- **Flicker after a theme change:** iced's tiny-skia renderer redraws
  only what changed in a buffer, and it does not count a new window
  background colour as a change for the older buffer. Empty areas kept
  the old colour, and the window flickered between both. Every UI now
  draws its background as a filled rectangle at its root
  (`ri3_ui::backdrop`). A new colour is then a change like any other,
  and every buffer is repainted in full.
- **Colour scheme:** the first live test from a headless `ri3` ran
  `gsettings` and changed the host's colour scheme. Only the session
  from a TTY sets it now: at its start, and whenever the theme turns
  light or dark.
- **Appearance page:** its manage buttons act on the current theme,
  since a click in the grid applies the theme.
- **Left for later, in `todo.md`:**
  - Import.
  - Hover preview in the theme panel.
  - `title-bar = false`.
  - Drawing urgent borders.
  - The desktop background.
  - Switching light and dark by the time of day.
- **Not checked by eye:** the headless `ri3` the tests use has no
  screenshots. The page and the theme panel ran without errors, but
  nobody has looked at them on screen yet.
