# Configuration

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- One file at `$XDG_CONFIG_HOME/ri3/config`.
- Holds key bindings, window rules, bar, appearance, outputs, input
  devices, and programs to start (see [Startup](#startup)). The lock
  screen and idle times (`[lock]`, `[idle]`) are in
  [Lock screen](lock-screen.md).
- `reload` reads it again without restarting. An invalid file is
  rejected with the line and the reason, and the old config stays.
- Every option has a default, so an empty file gives a working session.

The format is TOML: well known, has a Rust parser, and gives clear
errors. (Decided in [RFC 0001](../rfcs/0001-first-implementation.md).)

## Keys

Key settings in the config. The example uses TOML, the proposed format.

```toml
[keys]
mod = "Super"              # what `Mod` means in bindings
default-bindings = true    # false starts from no bindings at all

[keys.bindings]
"Mod+Return"      = "exec foot"
"Mod+Shift+P"     = "command-panel"
"Mod+1"           = "workspace 1"
"Mod+Shift+1"     = "move container to workspace 1"
"Mod+h"           = "focus left"
"Mod+Shift+h"     = "move left"
"Mod+Shift+q"     = "kill"
"Mod+r"           = "mode resize"
"Mod+d"           = ""     # empty string removes a default binding
"XF86AudioRaiseVolume" = "volume up"

[keys.modes.resize]
"h"      = "resize shrink width 10px"
"l"      = "resize grow width 10px"
"Escape" = "mode default"

[keyboard]
layout       = "us,de"     # XKB layouts, switched by `layout next`
variant      = ","
options      = "grp:alt_shift_toggle,caps:escape"
repeat-delay = 300         # ms before a held key repeats
repeat-rate  = 30          # repeats per second
numlock      = true        # Num Lock on at start
```

- **Key combinations** are modifiers and one key joined with `+`.
  Modifiers: `Mod`, `Super`, `Shift`, `Ctrl`, `Alt`. Keys are XKB key
  symbol names, matched case-insensitively, such as `Return`, `p`,
  `F1`, `XF86AudioMute`.
- **Value** is any command, or several joined with `;`.
- **Defaults:** user bindings are added on top of the default set and
  replace a default with the same combination. An empty command removes
  a default. `default-bindings = false` drops the whole default set.
- **Modes:** each `[keys.modes.<name>]` table is a mode. The bindings in
  `[keys.bindings]` form the `default` mode. A mode should bind a key to
  `mode default`; if it does not, `reload` warns that it cannot be left.
- **Release bindings:** a combination prefixed with `--release `, such
  as `"--release Mod+x"`, runs when the key is let go.
- **Checks:** an unknown key name, unknown modifier, unknown command, or
  the same combination bound twice in one mode rejects the file with
  the line and the reason, like any other config error.
- **Keyboard:** `layout`, `variant` and `options` are passed to XKB.
  They can also be set per device under `[input."<device name>"]`.
  The [Settings UI](settings.md) writes these same keys.

## Displays

Display (output) settings in the config. The example uses TOML.

```toml
[output."DP-1"]
mode     = "2560x1440@144"  # width x height @ refresh rate in Hz
scale    = 1.5              # 1.0 to 4.0, fractional allowed
position = [0, 0]           # top-left corner in the global layout, in logical pixels
transform = "normal"        # normal, 90, 180, 270, flipped, flipped-90, flipped-180, flipped-270
adaptive-sync = false       # VRR / FreeSync
enabled  = true
primary  = true             # bar, runner and new workspaces open here first

[output."eDP-1"]
mode     = "preferred"      # the mode the display reports as best
scale    = 2.0
position = [2560, 0]

[output."Dell Inc. DELL U2720Q ABC123"]   # match by make, model and serial
scale = 1.5

[output."*"]                # applies to every display not matched above
scale = 1.0

[workspace]
output = { 1 = "DP-1", 2 = "DP-1", 9 = "eDP-1" }
```

- **Matching:** a display is matched by connector name (`DP-1`,
  `HDMI-A-1`, `eDP-1`) or by `"<make> <model> <serial>"`, which stays
  the same when the cable moves to another port. A make/model/serial
  match wins over a connector match; `"*"` applies to the rest.
- **Defaults:** a display with no settings is enabled with its
  preferred mode, scale `1.0`, and placed to the right of the others.
- **Mode:** `"<w>x<h>"` picks the highest refresh rate at that size;
  `"<w>x<h>@<hz>"` picks the closest refresh rate. A mode the display
  does not offer rejects the file with the reason and the modes it does
  offer.
- **Position:** in logical pixels, after scale and transform. Displays
  must not overlap; if they do, `reload` rejects the file.
- **Disabling:** `enabled = false` turns a display off. Its workspaces
  move to another display. `ri3` never disables the last display.
- **Hotplug:** when a display is plugged in, its settings are applied.
  When it is unplugged, its workspaces move to the remaining displays
  and come back when it returns.
- **Workspaces:** `[workspace] output` ties a workspace to a display, as
  in [Workspaces](workspaces.md). If that display is missing, the
  workspace opens on the focused one.
- **Commands:** `output <name> mode|scale|position|transform|enable|disable …`
  changes a display at runtime without writing the config. `reload`
  brings back the config values.
- The [Settings UI](settings.md) writes these same keys.

## Startup

Programs `ri3` starts when the session begins. Each `[[startup]]` table
is one program. The example uses TOML.

```toml
[[startup]]
command   = "firefox"
workspace = 2               # open its first window on workspace 2

[[startup]]
command   = "foot -e htop"
workspace = 9
floating  = true

[[startup]]
command   = "nm-applet --indicator"
restart   = true            # start it again if it exits or crashes

[[startup]]
command   = "kanshi"
on-reload = true            # also run on every `reload`, like i3's exec_always

[[startup]]
command   = "slack"
delay     = 5               # seconds after the session starts
enabled   = false           # kept in the file but not started

[startup-options]
xdg-autostart = true        # also start ~/.config/autostart/*.desktop
```

- **`command`** is run through `sh -c`, so it can use arguments, quotes
  and `$VARIABLES`. It is the only required key.
- **`workspace`** places the program's first window on that workspace
  without switching to it. `ri3` matches the window to the program by
  process ID, and by the startup notification token
  (`xdg-activation`) when the program uses one. Without `workspace` the
  window opens on the focused workspace.
- **`floating`** opens that first window floating.
- **`restart`**: when the program exits, `ri3` starts it again, waiting
  1, 2, 4 … up to 60 seconds between tries. After 5 exits in a minute
  it gives up and shows an error in the bar.
- **`on-reload`**: also runs the command on every `reload`. Off by
  default, so `reload` does not start a second copy of every program.
- **`delay`** waits that many seconds before starting the program.
- **`enabled = false`** keeps an entry without starting it.
- Programs start in the order listed, without waiting for each other.
  The session never waits for a startup program, so a slow or missing
  program cannot block login.
- **Environment:** programs get `WAYLAND_DISPLAY`, `DISPLAY` (for
  Xwayland), `XDG_CURRENT_DESKTOP=ri3`, `XDG_SESSION_TYPE=wayland` and
  `RI3_SOCK`. `ri3` also passes these to the systemd user session and
  D-Bus activation, so services started later see them too.
- **XDG autostart:** with `xdg-autostart = true` (the default), `ri3`
  also starts the `.desktop` files in `$XDG_CONFIG_HOME/autostart` and
  `/etc/xdg/autostart`, following their `Hidden`, `OnlyShowIn` and
  `NotShowIn` keys. A `[[startup]]` entry with the same command wins.
- **Output:** each program's stdout and stderr go to the `ri3` log,
  tagged with the command.
- **Errors:** a command that cannot start (not found, not executable)
  is reported in the log and as a notice in the bar; the other programs
  still start.
- The built-in UIs (bar and others) are not listed here; they start on
  their own unless turned off in their own config section.
