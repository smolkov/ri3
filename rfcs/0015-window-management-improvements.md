# Window management improvements

- RFC: 0015
- Status: done
- Spec: [`window-management.md`](../spec/window-management.md),
  [`configuration.md`](../spec/configuration.md) (window rules,
  `[[startup]] floating`), [`theme.md`](../spec/theme.md)
  (`[theme.windows]`), [`settings.md`](../spec/settings.md)

## Summary

Borders become configurable per kind of window and per window: a border
style (`normal`, `pixel`, `none`) for tiled and floating windows, hidden
edge borders, and a `border` command. Floating windows get a
`[floating]` section (size limits, move step, dialogs float on their
own) and window rules (`[[window]]`) that match windows by app id,
title or class and make them float, size and place them. The settings
window opens floating, centred, through a built-in rule; so do
password prompts, such as the one Firefox shows to unlock its saved
passwords.

## Motivation

- The border width is the only border setting, the same for every
  window. A single maximised window, or a video, still has a border; a
  floating window has no title bar to tell what it is.
- The spec promises window rules, but none exist: `[[startup]]
  floating` is ignored with a warning, and `ri3-tool import` drops every
  `for_window`, `assign` and `default_border`.
- Dialogs (file choosers, password prompts) open tiled and squeeze the
  layout. When Firefox starts, the window that asks for the password to
  unlock its saved logins (Firefox's primary password, or the keyring
  through `gcr-prompter`) opens tiled, full height, next to the
  browser: a small form stretched over half the screen.
- The settings window is a short visit, not work: tiled, it reflows
  every window on the workspace and comes back with a layout change.

## Scope

In:

- Border style for tiled and floating windows, `hide-edge-borders`, the
  `border` command.
- `[floating]`: default and limit sizes, move step, dialogs float.
- `[[window]]` rules: match, `floating`, `size`, `position`, `border`,
  `workspace`.
- `[[startup]] floating`, built on the rules.
- The settings window floats by a built-in rule.
- Password and unlock prompts float, centred, and take the focus:
  Firefox's primary password window, `gcr-prompter`, `pinentry`.
- `ri3-tool import` of `default_border`, `default_floating_border`,
  `hide_edge_borders`, `for_window` and `assign` where they map.
- The Appearance page: border styles next to the border width.

Out:

- Moving and resizing floating windows with the mouse (see open
  questions).
- Gaps, `smart_gaps`; title bar text alignment; `title-bar = false`
  (stays as [theme.md](../spec/theme.md) says).
- Rules on other events than a new window (title changes, `no_focus`,
  marks).

## Guide-level explanation

```toml
[windows]
border            = "pixel"   # tiled windows: normal | pixel | none
floating-border   = "normal"  # floating windows: title bar and border
hide-edge-borders = "smart"   # none | smart | both

[floating]
size     = ["60%", "60%"]     # first size of a window that floats
min-size = [200, 120]         # pixels
max-size = ["90%", "90%"]     # of the output's usable area
step     = 20                 # pixels per `move` on a floating window
dialogs  = true               # dialogs and fixed-size windows float

[[window]]
app-id   = "^pavucontrol$"
floating = true
size     = [800, 500]

[[window]]
app-id    = "^firefox$"
workspace = 2

[[window]]
title  = "Picture-in-Picture"
floating = true
border   = "none"
position = ["100%", "100%"]   # bottom right corner
```

- `Mod+Shift+space` toggles floating as before; a window now floats at
  `[floating] size` (or its rule's), centred.
- `border toggle` cycles the focused window through `normal`, `pixel`,
  `none`; bind it like any command:
  `"Mod+Shift+b" = "border toggle"`.
- `settings` opens the settings window floating, 900 × 640, centred. To
  tile it: `[[window]] app-id = "^ri3-settings$"` and `floating = false`.

## Reference-level explanation

Built; the behaviour is in the spec:

- [Borders](../spec/window-management.md#borders): styles,
  `hide-edge-borders`, the `border` command, IPC `border`.
- [Floating windows](../spec/window-management.md#floating-windows):
  `[floating]` sizes, place, `step`, `dialogs`.
- [Window rules](../spec/window-management.md#window-rules): match keys,
  actions, order, the built-in rules (settings window, `gcr-prompter`,
  `pinentry`, Firefox's primary password).
- [`[[startup]] floating`](../spec/configuration.md#startup).
- [Appearance page](../spec/settings.md): the three drop-downs.

**Decisions made while building:**

- A window goes into the tree at its first commit, not when its
  toplevel is created: only then are its app id, title, parent and
  minimum size known, so rules can match them. It gets its first
  configure with the size it was placed at.
- Floating sizes are the window's own size; the border and title bar
  come around it. A floating window never gets less than its own
  minimum size, even over `max-size`.
- "The window's own size" is used only when it is fixed (minimum equal
  to maximum); a window that floats with no size from a rule or
  `[floating]` gets half the usable area. A window that floats by
  `floating enable` keeps its tiled size, up to two thirds of the area,
  as before.
- `ri3` has no Xwayland, so `class` and `instance` match nothing yet;
  the window type of X11 dialogs is not looked at.
- A click on a title bar or border focuses its window.
- `ri3-tool import` converts `for_window` only when every command of
  the line converts (`floating`, `border`, `move … to workspace`);
  otherwise the line is dropped with its reason, so a rule never does
  half of what it said. `vertical`, `horizontal` and `smart_no_gaps`
  of `hide_edge_borders` become `smart`. One border width for all
  windows: the tiled one, else the floating one.
- The open questions were answered by the proposals: `pixel` for tiled
  and `normal` for floating windows; no default key for `border
  toggle`; only the settings window and password prompts have built-in
  rules; the mouse is for a later RFC; rules run at map only.

**Never crash.** The new code has no `unwrap`, `expect` or unchecked
indexing; `set_floating` lost its `expect("has a parent")` for a
`TreeError`.

## Dependencies

`regex` as a direct dependency of `ri3-core`. It is already in
`Cargo.lock` through other crates; `ci/audit.sh` runs for the change.

## Testing

- Config: parsing of `[windows]`, `[floating]`, `[[window]]`; every
  rejection (bad style, bad regex, min over max, unknown key) with its
  line.
- Tree: border rectangles for each style, `hide-edge-borders` with one
  and two windows, `border` command and `toggle`; floating size clamps
  and positions in pixels and percent.
- Rules: matching, file order, key-by-key merge, each built-in rule
  (settings, `gcr-prompter`, `pinentry`, Firefox's password window with
  and without a parent), `focus`, `dialogs` with a parent and a fixed size, `[[startup]]` order.
- WM, headless: a client with app id `ri3-settings` maps floating and
  centred; a user rule floats, sizes and places a window without a
  border; `border toggle` on a tiled window. A child toplevel over its
  parent is tested in the rules and the tree, not headless: the test
  client opens one window.
- Import: each i3 line above to its TOML.
- Manual: the settings window, a file chooser, Firefox with a primary
  password set and with the keyring locked, `gpg --sign` with
  `pinentry-gnome3`, on a real screen.

## Implementation plan

1. **Border styles**
   - Status: done
   - Files: `ri3-core` `config/`, `tree/` (layout, options), commands;
     `ri3-wm` drawing; `spec/window-management.md`, `spec/configuration.md`
   - Result: `[windows]`, `hide-edge-borders`, `border` command, IPC
     `border`
   - Tests: config, tree layout, command
2. **Floating options**
   - Status: done
   - Files: `ri3-core` `config/`, `tree/ops.rs`; `ri3-wm` handlers
   - Result: `[floating]` sizes and step; dialogs float; no `expect` in
     `set_floating`
   - Tests: tree sizes; headless dialog
3. **Window rules**
   - Status: done
   - Files: `ri3-core` new `rules` module, `config/`; `ri3-wm` map path;
     `Cargo.toml`; `spec/configuration.md`
   - Result: `[[window]]`, `[[startup]] floating`, `focus`, the built-in
     rules for the settings window and password prompts
   - Tests: rules, config, headless settings window
4. **Settings page and import**
   - Status: done
   - Files: `ri3-settings` Appearance page; `ri3-tool` `import/map.rs`;
     `spec/settings.md`, `readme.md`, `todo.md`
   - Result: the three drop-downs; i3 border and rule lines import
   - Tests: page writes the keys; import mapping

## Open questions

None; see the decisions above.
