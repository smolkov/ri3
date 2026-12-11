# Window management

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- Each output shows one of the 10 [workspaces](workspaces.md).
- A workspace holds a tree. A split container places its children in one
  of four layouts: horizontal, vertical, tabbed, stacked.
- A new window opens next to the focused one, in the focused split.
- Windows can be floating: placed above the tree, moved and resized with
  the mouse or keys (the mouse: later). See [Floating windows](#floating-windows).
- A window can be fullscreen on its output, by the `fullscreen` command
  or by its own request ([Client fullscreen requests](#client-fullscreen-requests)).
  A client's request to be maximized is answered but not followed; one
  sent before the window's first commit (GTK apps that remember their
  state, such as Nautilus) is answered with the window's first
  configure, when it is placed.
- Focus moves by direction (`focus left`) or by click. Focus follows the
  mouse is a config option, off by default.
- When a key moves the focus to another output, the pointer goes along
  ([Mouse warping](#mouse-warping)).
- [Rules](#window-rules) in the config match windows by app id, title
  or class and set where they open, whether they float, and their size.
- Each window has a [border style](#borders).

## Focus and move keys

Focus and movement use the vi keys `h`, `j`, `k`, `l`. The arrow keys
do the same, for users who do not use vi.

| Keys | Command | Does |
|------|---------|------|
| `Mod+h` / `Mod+Left` | `focus left` | Focus the container to the left. |
| `Mod+j` / `Mod+Down` | `focus down` | Focus the container below. |
| `Mod+k` / `Mod+Up` | `focus up` | Focus the container above. |
| `Mod+l` / `Mod+Right` | `focus right` | Focus the container to the right. |
| `Mod+Shift+h` / `Mod+Shift+Left` | `move left` | Move the focused container left. |
| `Mod+Shift+j` / `Mod+Shift+Down` | `move down` | Move the focused container down. |
| `Mod+Shift+k` / `Mod+Shift+Up` | `move up` | Move the focused container up. |
| `Mod+Shift+l` / `Mod+Shift+Right` | `move right` | Move the focused container right. |
| `Mod+a` | `focus parent` | Focus the split that holds the focused container. |
| `Mod+Shift+a` | `focus child` | Focus back down into the split. |
| `Mod+space` | `focus mode toggle` | Switch focus between tiled and floating windows. |

**Focus by direction:**

- Picks the nearest container in that direction on the screen, not in
  the tree, so focus goes where the user looks.
- In a tabbed or stacked split, `left`/`right` (tabbed) or `up`/`down`
  (stacked) move between its tabs.
- At the edge of an output, focus moves to the neighbouring output in
  that direction, if there is one. Otherwise it wraps to the other side
  of the workspace; the config option `focus.wrap` (`true` by default)
  turns this off.
- Focus on a floating window moves between floating windows by their
  position.

**Move by direction:**

- Swaps the container with its neighbour in a split of the same
  direction. At the end of a split, the container leaves it and goes
  into the parent split, as in i3.
- At the edge of an output, the container moves to the neighbouring
  output's visible workspace.
- A floating container moves by 20 pixels instead; the step is set in
  the config.

**Changed defaults:** i3 uses `j`, `k`, `l`, `;`. `ri3` uses the vi keys
`h`, `j`, `k`, `l`, so `Mod+h` is no longer *split horizontal* as in
i3. Split bindings move to `Mod+b` (`split horizontal`) and `Mod+v`
(`split vertical`).

## Borders

Built in [RFC 0015](../rfcs/0015-window-management-improvements.md).

```toml
[windows]
border            = "pixel"   # tiled windows: normal | pixel | none
floating-border   = "normal"  # floating windows
hide-edge-borders = "none"    # none | smart | both
mouse-warping     = "output"  # output | none, see Mouse warping
```

- **Styles:** `normal` draws a title bar with the window title above the
  window and a border on the other three sides; `pixel` a border on all
  four sides; `none` nothing. The width is `[theme.windows]
  border-width`, the colours are the [theme](theme.md)'s; a title bar is
  20 pixels high.
- In a tabbed or stacked split the tabs are the titles: a `normal`
  window there draws a border only.
- **`hide-edge-borders`:** `smart` draws no border on the only tiled
  window of a workspace (a `normal` window keeps its title bar); `both`
  draws none where a tiled window touches the edge of the output's
  usable area. Floating and fullscreen windows are not affected;
  fullscreen never has a border.
- **`border` command:** `border normal|pixel|none|toggle`, and `border
  pixel <n>` (0 to 20) for a width of that window only. It sets the
  focused window's own style, which wins over `[windows]` and its rule
  until the window closes. `toggle` goes `normal` → `pixel` → `none` →
  `normal`. On a workspace or split it fails: not a window. No key is
  bound by default.
- A click on a title bar or border focuses its window.
- The focused border is softer than the full accent by default
  (`accent 60%`, [theme](theme.md)).
- **IPC:** `get_tree` gives every window `"border": "normal"|"pixel"|"none"`,
  the style it is drawn with.
- The Appearance page of the [settings window](settings.md) sets these
  keys and `mouse-warping`, and the focused border's strength.

## Mouse warping

Built in [RFC 0017](../rfcs/0017-focus-border-and-mouse-warping.md).

- `[windows] mouse-warping`: `output` (default) or `none`; anything else
  rejects the config. A reload takes effect at once.
- With `output`, after commands (from a key or IPC) that move the
  keyboard focus to another output, the pointer moves to the middle of
  the focused window, border included; on an empty workspace to the
  middle of the output's usable area. This covers `workspace …`,
  `focus <dir>` across an output's edge, `move … to workspace … follow`
  and `move workspace to output …`.
- It stays where it is when the focus stays on the same output, when it
  is inside the target already, when a click moved the focus, while the
  screen is locked, while a panel or the runner has the keyboard, and
  when the output it was on is gone.
- The move is a normal pointer motion: clients get leave and enter. It
  does not move the focus by itself.

## Client fullscreen requests

A window's own request to be fullscreen, or to leave it, is followed, as
in i3 (RFC 0018). VirtualBox's fullscreen and scaled modes, video
players and a browser's `F11` use it.

- `set_fullscreen` (xdg-shell) and `_NET_WM_STATE_FULLSCREEN` add or
  toggle (X11) make the window fullscreen on its workspace's output, as
  `fullscreen toggle` does: a fullscreen window there leaves fullscreen.
  The output named in the request is not followed.
- `unset_fullscreen` and `_NET_WM_STATE_FULLSCREEN` remove end it.
  `fullscreen toggle` ends it as well.
- A request before the window is placed makes it open fullscreen. A
  window on a hidden workspace becomes fullscreen there, without a
  workspace switch and without taking the focus.
- A request for the state the window has already changes nothing; it is
  answered with a configure.

## X11 windows

X11 programs run through [Xwayland](configuration.md#xwayland) (RFC
0018). Their windows are managed like Wayland ones, with these
differences:

- A window is placed when it asks to be mapped. `WM_CLASS` gives
  `class` and `instance` for rules; its class is its `app_id` in IPC.
- It is a dialog, and floats as `[floating] dialogs` says, when it has
  `WM_TRANSIENT_FOR` (its parent), is modal (`_NET_WM_STATE_MODAL`),
  has the window type `dialog`, `utility`, `toolbar` or `splash`, or a
  fixed size (`WM_NORMAL_HINTS` minimum equals maximum). A floating one
  opens at the size it asked for. A parent or type set later floats a
  tiled window, as for Wayland dialogs.
- Its place and size come from the tree; a request to move or resize
  is answered with the place it has. The focused one gets the X input
  focus and `_NET_ACTIVE_WINDOW`, and is raised among X11 windows.
- `kill` sends `WM_DELETE_WINDOW` when the window supports it, else it
  closes the X client.
- Override-redirect windows (menus, tooltips) are not in the tree. They
  are drawn above everything, where the program puts them, and take
  pointer input there.
- The clipboard and the primary selection are shared with Wayland
  programs both ways. An X11 window may read them any number of times
  (VirtualBox uses one window for every paste).

## Floating windows

```toml
[floating]
size     = ["60%", "60%"]     # first size of a window that floats
min-size = [100, 100]
max-size = ["100%", "100%"]
step     = 20                 # pixels per `move`, 1 to 500
dialogs  = true
dialog-border = "none"        # normal | pixel | none
```

- Sizes are the window's own size, without border and title bar: two
  values, width and height, each pixels or a percentage (1 % to 100 %)
  of the output's usable area.
- A window that starts to float (`floating enable`, a rule, `dialogs`)
  gets, in order: its rule's `size`, `[floating] size`, its own fixed
  size, its tiled size for `floating enable`, else half the usable
  area. That is clamped to `min-size` and `max-size`, and never below
  the window's own minimum size. `min-size` over `max-size` in the same
  unit rejects the config.
- **Place:** centred on its parent window when it has one on the same
  output, else on the output's usable area; a rule's `position` places
  it otherwise. It is kept inside the usable area where it fits.
- **`dialogs`:** a dialog floats, with the border style
  `dialog-border` (default `none`: dialogs draw their own title bar).
  A dialog is a window with an `xdg_toplevel` parent, also one named
  through `xdg_foreign` by another connection (the GTK dialogs of
  Electron apps such as VS Code, portal file choosers), a modal window
  (`xdg-dialog-v1`, GTK 4), or one of a fixed size (minimum and maximum
  size the same). A tiled window that gets a parent, becomes modal
  or gets a fixed size after it was placed floats then, centred on its
  parent. A floating window that gets a fixed size late (GTK 3 password
  prompts) takes that size and border then, placed as if it had opened
  with it; when its fixed size changes it keeps its centre. Off, dialogs
  tile like other windows, with `[windows] border`.

## Window rules

```toml
[[window]]
app-id   = "^pavucontrol$"
floating = true
size     = [800, 500]

[[window]]
title    = "Picture-in-Picture"
floating = true
border   = "none"
position = ["100%", "100%"]   # bottom right corner
```

- **Match keys:** `app-id`, `title`, and for X11 windows `class` and
  `instance`. Each is a regular expression (`regex` crate syntax)
  matched anywhere in the value, as in i3. A rule needs at least one;
  all it has must match. `class` and `instance` are an
  [X11 window](#x11-windows)'s `WM_CLASS`; Wayland windows have none,
  so those keys never match them.
- **Actions:** `floating` (bool); `size` (as in `[floating]`);
  `position`: `"center"` (default) or `[x, y]`, each pixels from the
  usable area's top left corner or a percentage of the room left, so
  `"0%"` puts the window at the left or top edge and `"100%"` at the
  right or bottom edge; `border` (a style); `workspace` (1 to 10: opens
  there without switching to it); `focus` (bool: the window takes the
  focus even on another workspace, which is then shown, so typed text
  goes to it; when it closes the focus goes back to where it was).
  `size` and `position` only act on a window that floats.
- **When:** at a window's first commit, with the app id and title it
  has then. Rules do not run again when a title changes. `reload`
  changes the rules for windows that open afterwards only.
- **Order:** the built-in rules, then `dialogs`, then the `[[window]]`
  rules in file order, then the `[[startup]]` entry that started the
  program. Each sets only the keys it has; the last one wins, key by
  key. So a user rule with `floating = false` undoes a built-in rule or
  `dialogs`.
- An invalid expression, a rule without match keys, or an unknown key
  rejects the config with the line and the reason.

**Built-in rules.**

| Match | Actions | For |
|-------|---------|-----|
| `app-id = "^ri3-settings$"` | floating, 900 × 640, centred | the [settings window](settings.md) |
| `app-id = "^gcr-prompter$"` | floating, centred, `focus` | the keyring's password prompt (Firefox, Chromium, `gpg`) |
| `app-id = "^pinentry"` | floating, centred, `focus` | `gpg` and `ssh` passphrases |
| `class = "^Pinentry"` | floating, centred, `focus` | the same, for X11 |
| `app-id = "^firefox$"`, `title = "^Password Required"` | floating, centred, `focus` | Firefox's primary password |

Password prompts are dialogs: with `dialogs` on they have the border
style `dialog-border`.

Firefox's primary password prompt with a parent window floats by
`dialogs` already; the title rule catches it without one. It knows the
English title only; another language needs a rule of its own.
