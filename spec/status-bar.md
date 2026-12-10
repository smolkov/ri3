# Status bar

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- One bar per output, at the top or bottom, set in the config.
- Shows workspaces (clickable), the binding mode, the focused window's
  title, and blocks.
- A block is a piece of text with an optional icon: clock, battery,
  volume, network, Bluetooth, or the output of a command run on an interval.
- The bar can be turned off to use an external bar.
- Built with iced and `iced_layershell`, as the program `ri3-status`.
  See [UI toolkit](architecture.md#ui-toolkit). It draws in software
  (iced's `tiny-skia` renderer) and needs no GPU.

Built so far ([RFC 0002](../rfcs/0002-status-bar.md),
[RFC 0003](../rfcs/0003-quick-panels.md)): workspaces, mode, title, the
`clock`, `battery`, `command`, `network` and `volume` blocks, the
Wi-Fi and sound quick panels, and ([RFC 0013](../rfcs/0013-notices-and-dialogs.md))
the [notices](#notices) and the [session dialog](#session-dialog), and
([RFC 0016](../rfcs/0016-workspace-settings.md)) workspace labels with
names and icons, and persistent workspaces. The Bluetooth block, urgent
workspaces and the tray come later.

## Layout

- Left to right: workspaces, mode, title, blocks. The title fills the
  space left and is cut with "…" when it does not fit. Blocks are
  right-aligned, in the order of `[[bar.blocks]]`.
- Each bar shows the workspaces of its own output, in number order,
  each by its [label](#workspace-labels).
- Persistent workspaces (`[workspace.<n>] persistent`) that do not exist
  are shown too, on the bar of their `output` (the first one connected),
  else on the focused output's bar, ordered by number with the others.
- Clicking a workspace switches to it, and creates a persistent one, as
  `workspace N` does. Scrolling over the workspaces goes to the
  previous (up) or next (down) one.
- The mode is shown only when it is not `default`.
- Colours ([theme](theme.md)): bar `background`; workspaces `surface`
  with `text`, the focused one `accent` with `background` text, a
  persistent one that does not exist `surface` with `text-muted`; the mode
  `warning` with `background` text; blocks `text`, a block's warning
  state `warning`, critical state `urgent`, an off state (`Wi-Fi off`,
  `muted`) `text-muted`; the block whose panel is open `accent`.
- The bar is a layer-shell surface on the `top` layer, anchored to the
  top or bottom edge and both sides. Its exclusive zone is its height,
  so tiled windows do not go under it. It never takes the keyboard, and
  a click on it leaves the keyboard where it is, so an open quick panel
  keeps it. Fullscreen windows cover it.

## Config

```toml
[bar]
enabled  = true             # false: no built-in bar (use waybar)
position = "top"            # or "bottom"
height   = 26               # pixels, 16 to 64
font     = "sans 10"        # family and size in points; default `[theme] font`
command  = "ri3-status"     # the bar program

[[bar.blocks]]
type     = "command"
command  = "curl -s 'wttr.in/?format=%t'"
interval = 600              # seconds, at least 1; default 5
on-click = "xdg-open https://wttr.in"

[[bar.blocks]]
type = "battery"

[[bar.blocks]]
type   = "clock"
format = "%a %d %b %H:%M"
```

- Without `[[bar.blocks]]` the blocks are `network`, `volume`,
  `battery`, then `clock`. `blocks = []` shows none. Hidden blocks take
  no space.
- **`font`** is a family and a size in points, split at the last
  space, as in `[theme] font` ([theme](theme.md)). `sans`, `serif` and
  `monospace` are the system's default fonts of that kind; any other
  family, such as `JetBrains Mono`, is looked up by name among the
  installed fonts. A family that is not installed falls back to `sans`
  with a warning in the bar's log. The size must be 6–32. One font is
  used for everything in the bar, centred vertically; a font taller than
  `height` gives a warning when the config loads, and its text is cut.
- **`command`** is run through `sh -c`. A program named without a `/`
  is looked up next to the `ri3` binary first, then in `PATH`.
- Unknown keys, unknown block types and keys a block type does not have
  are errors with their line.
- `reload` applies a changed `[bar]` at once.

## Workspace labels

```toml
[bar]
font = "JetBrainsMono Nerd Font 10"   # a font with the icons

[bar.workspaces]
label     = "{num} {icon} {name}"     # default "{num}: {name}"
min-width = 28                        # pixels, 0 to 200, default 0
```

- **Format:** text with `{num}`, `{name}` and `{icon}`, from the
  workspace's [table](workspaces.md#config); `{{` and `}}` are braces.
  Any other `{…}`, or a format with none of the three, rejects the
  config. `[workspace.<n>] label` overrides the format for one
  workspace.
- An empty placeholder is left out with the spaces and the `:` that
  join it to the rest, so `"{num}: {name}"` gives `4` for a workspace
  without a name. The label is never empty: without anything else it is
  `{num}`.
- **`min-width`:** each workspace's button is at least this wide, the
  label centred, so the buttons do not jump. Long labels are not cut.
- **Font:** the bar's. A glyph the font lacks shows as its fallback
  box; `ri3` ships no icon fonts.
- `get_bar_config` gives the bar the formats and, per workspace with a
  table, `name`, `icon`, `label`, `persistent` and `output`, under
  `workspaces: {label, min-width, each: {"9": {…}}}`. A `reload` that
  changes them sends the `bar` event, so bars redraw.

## Blocks

- **`clock`:** local time in a strftime `format` (default
  `%a %d %b %H:%M`). It updates when each minute starts, or each second
  if the format shows seconds. A bad format shows `bad clock format`
  as critical.
- **`battery`:** reads the power supplies of type `Battery` in
  `/sys/class/power_supply` every 30 seconds; several batteries are
  averaged. Shows `BAT 87%`, with `+` while charging. Warning at 20 %
  or less and critical at 10 % or less, only while discharging. Hidden
  when there is no battery.
- **`network`:** the wired and Wi-Fi state from NetworkManager, first
  match wins:
  1. A wired port is connected: `LAN`, also when Wi-Fi is connected
     too.
  2. A wired port is connecting and Wi-Fi is not connected:
     `connecting…`.
  3. The Wi-Fi state: signal bars and the network name when connected
     (`▂▄▆_ HomeNet`), `connecting…`, `disconnected` or `Wi-Fi off`
     (both `text-muted`).

  Without a Wi-Fi adapter it shows `disconnected` (`text-muted`) while
  a cable is in but not connected, and is hidden without a cable.
  Hidden without NetworkManager. Wired ports are Ethernet devices with
  a cable in (NetworkManager state above *unavailable*); VPN, bridges
  and other virtual devices don't count. A click opens the
  [Wi-Fi quick panel](wifi.md#quick-panel).
  ([RFC 0019](../rfcs/0019-wired-network-in-bar-and-panel.md))
- **`volume`:** the default output's volume, `VOL 62%`, or `VOL muted`
  in `text-muted`; `VOL –` in `text-muted` without a sound server or
  output device, so the panel can still be opened to restart the sound.
  A click opens the
  [sound quick panel](sound.md#quick-panel), a middle click mutes or
  unmutes, scrolling changes the volume by `[sound] step`.
- **`command`:** runs `command` through `sh -c` every `interval`
  seconds and shows the first line it prints; nothing printed hides the
  block. Exit status 33 shows it as a warning, 34 as critical; any other
  failure shows `error` as critical and logs the command's stderr. The
  next run starts `interval` seconds after the last one ended, so runs
  never overlap. `on-click` runs through `sh -c` on a left click.
- Each block runs on its own, so a slow command never holds up the
  clock or the bar.

## Running the bar

- `ri3` starts the bar once it has outputs, before the
  [startup programs](configuration.md#startup), with the same
  environment. The bar makes one surface per output, by output name,
  and follows outputs being plugged in and out. The surface's namespace
  is `ri3-status@<output>`, and `ri3` puts it on that output whatever
  the `wl_output` asked for: over IPC `ri3-status` may hear of a new
  output before Wayland told it the name, and would get the focused one.
- When the bar exits, `ri3` starts it again after 1, 2, 4 … up to 60
  seconds; a run that lasted a minute starts the waiting over. After 5
  exits in a minute `ri3` gives up and logs it.
- With `enabled = false`, `ri3` still runs `ri3-status`, which then
  shows no bars and serves the quick panels, sound commands, notices
  and the session dialog. A
  custom `command` (such as `waybar`) replaces `ri3-status`; the panels
  are then not available.
- On `reload`: a change of the program to run (the `command`, or
  `enabled` with a custom `command`) stops the old one (SIGTERM to its
  process group) and starts the new one. Any other change, `enabled`
  for `ri3-status` among them, is applied by the running bar, which gets
  the `bar` event and reads `get_bar_config` again.
- On `exit` `ri3` stops the bar. A bar that loses its IPC connection
  exits with status 1.
- The bar reads everything it shows over [IPC](architecture.md#ipc)
  and keeps no copy of the tree: on workspace and window events it asks
  for the workspaces and the tree again.

## Quick panels

Both quick panels open from the bar, from their block:

| Block | Left click | Middle click | Scroll |
|-------|------------|--------------|--------|
| Network | Opens the [Wi-Fi quick panel](wifi.md#quick-panel). | — | — |
| Volume | Opens the [sound quick panel](sound.md#quick-panel). | Mutes or unmutes the output. | Changes the output volume. |

- **Position:** a panel opens directly under its block, or above it
  when the bar is at the bottom. It is on the output whose bar was
  clicked, and is moved in if it would go past the output's edge.
- **One at a time:** opening one quick panel closes the other, like
  menus in a menu bar. Clicking the open panel's block again closes
  it.
- **Switching by hovering:** while one panel is open, moving the
  pointer onto the other block opens that block's panel in its place,
  without another click.
- **Active block:** the block whose panel is open is drawn in the
  theme's `accent` colour.
- **Commands:** `wifi-panel` and `sound-panel` open the same panels
  from the [command panel](panels.md#command-panel), a key binding or
  a script. They open under the block on the focused output's bar,
  and take keyboard focus so they can be used without the mouse. If that bar is turned off or has no such
  block, they open at the top-right corner of the focused output.
- **External bar:** with the built-in bar turned off, an external bar
  can open the panels by running `ri3msg wifi-panel` or
  `ri3msg sound-panel` on click.
- **Surface:** an open panel is a layer-shell surface of `ri3-status`
  (namespace `ri3-panel`) on the `overlay` layer, so it also shows over
  a fullscreen window. It is anchored to the bar's edge and the right
  side, with exclusive zone 0, so it stays off the bar; 320 pixels wide
  and as tall as its content; in the bar's font. Switching to the other
  panel keeps the surface. Keyboard interactivity is `on_demand`.
- **Keyboard:** `ri3` gives the keyboard to an `on_demand` layer
  surface on the `top` or `overlay` layer when it maps, so a panel
  opened by a command is usable without the mouse.
- **Closing:** `Escape`, a click outside (on a window, the empty
  desktop, a wallpaper, or another surface that takes the keyboard: the
  panel loses the keyboard), a click on the open panel's block (which
  does not open it again), or a click elsewhere on the bar. A panel
  stays open while a connection is in progress, a password field has
  text, or a slider is dragged.
- **Commands without `ri3-status`:** `ri3` passes the panel and sound
  commands, and `command-panel`, to `ri3-status` as `ui` events. With no `ri3-status` running
  they fail with `no ri3-status is running`.

## Notices

Short messages in a corner of the focused output that go away by
themselves, drawn by `ri3-status`:

```
┌──────────────────────────────────────────┐
│ ✗ Config not reloaded                    │
│   line 12: expected `=`; the old config  │
│   stays                                  │
└──────────────────────────────────────────┘
```

- **Levels:** `info` (`accent`, a `✓`, `[notices] timeout` seconds),
  `warning` (`warning`, a `!`, twice that), `error` (`urgent`, a `✗`,
  stays until clicked, so an error is never missed).
- **From `ri3`:**
  - The `reload` command, from any source: "Config reloaded" (`info`);
    "Config reloaded with warnings" (`warning`) with one line per
    config warning, at most 5 and "… and N more"; "Config not
    reloaded" (`error`) with the line and the reason. A reload inside
    another command, such as `theme <name> save`, shows none.
  - A [startup program](configuration.md#startup) that cannot start:
    "`<command>` cannot start" (`error`) with "command not found" or
    "not executable" (`sh` exits 127 or 126) or the error of starting
    `sh`.
  - logind refusing `suspend`, `reboot` or `poweroff` (`error`).
  - The bar giving up after 5 exits cannot be shown by the bar; it
    stays a log entry.
  - Every one of them is also in `ri3`'s log. Those sent before
    `ri3-status` follows notices, such as a startup program that fails
    at once, are held, the last 3, and shown when it does.
- **`notify [--warning|--error] <text>`** shows a notice from a key
  binding or a script: `ri3msg notify --error "Backup failed"`. The
  text is plain, at most 500 characters, cut with "…"; its first line
  is the title, the others are drawn in `text-muted`. Without
  `ri3-status` it fails with `no ri3-status is running`.
- **IPC:** the `notice` event has `level`, `text`, `output` (the
  focused output when it was sent) and `timeout` (seconds, null for an
  error). `ri3-status` follows it.
- **Surface:** one layer-shell surface per notice, namespace
  `ri3-notice`, on the `overlay` layer, so it shows over fullscreen
  windows; anchored top and right (bottom and right with the bar at the
  bottom), 8 pixels in, with exclusive zone 0, so it stays under the
  bar; 360 pixels wide and as tall as its text, which wraps at spaces.
  Keyboard interactivity `none`: a notice never takes the keyboard.
  Colours: `surface`, `text`, and the level's colour as a stripe on the
  left. In the bar's font.
- **Stacking:** newest on top, at most 3; a fourth removes the oldest.
  The same level and text again does not stack: it moves to the top,
  its timer starts again, and its title shows "(2)".
- **Mouse:** a click closes a notice. While the pointer is on it, its
  timer waits; leaving starts its whole time again.

```toml
[notices]
enabled = true        # false: only the log; `notify` then only logs too
timeout = 3           # seconds for info, 1 to 600; warning is twice that
```

## Session dialog

A box in the middle of the focused output that asks before the session
ends:

```
            Leave the session?
 [ Lock ] [ Log out ] [ Suspend ] [ Reboot ] [ Power off ]
                     [ Cancel ]
```

- **Command:** `session-dialog` opens it, on `Mod+Shift+e` by default;
  again closes it. `ri3` asks logind which power actions it allows and
  passes the dialog to `ri3-status` as a `ui` event with them as
  `actions`. Without `ri3-status` it fails with
  `no ri3-status is running`; while the session is locked, with
  `session is locked`.
- **Buttons:** *Lock* (`lock`), *Log out* (`exit`), *Suspend*,
  *Reboot*, *Power off* (`suspend`, `reboot`, `poweroff`), and *Cancel*.
  A power button is shown only when logind answers `yes` to
  `CanSuspend`, `CanReboot` or `CanPowerOff`. Without logind (a nested
  or headless `ri3`) only *Lock*, *Log out* and *Cancel* are shown.
- **Keys:** the arrow keys and `Tab` move between the buttons,
  `Enter` presses one, `Escape` cancels. *Cancel* has the focus when it
  opens, so an `Enter` typed by accident does nothing harmful.
- **Closing:** `Escape`, *Cancel*, `session-dialog` again, or the
  session being locked. Choosing an action closes it first, then runs
  its command; a command that fails shows an error notice. A click
  outside does not close it: it keeps the keyboard until it is
  answered.
- **Surface:** namespace `ri3-dialog`, `overlay` layer, centred on the
  output, keyboard interactivity `exclusive`: while it is open no
  window gets keys, as `ri3` gives the keyboard to an exclusive surface
  on the `overlay` or `top` layer. Key bindings still work. An open
  quick panel or command panel closes when it opens. No dimming: the
  screen behind it stays as it is. Colours of the panels: `background`
  with a `surface` border; buttons `surface`, the focused one `accent`
  with `background` text.
- **`suspend`, `reboot`, `poweroff`** are commands of their own: `ri3`
  asks logind (`Suspend`, `Reboot`, `PowerOff`, interactive, so polkit
  may ask for a password). Only a `ri3` started from a text console
  uses logind; nested or headless they fail with `needs logind`.
  Before suspend the session locks as [Lock screen](lock-screen.md)
  says.
- `exit` stays as it is for IPC, scripts and own bindings: a config
  that binds a key to `exit` keeps it.
