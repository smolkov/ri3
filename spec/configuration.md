# Configuration

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- One file at `$XDG_CONFIG_HOME/ri3/config.toml`.
- Holds key bindings, window rules, bar, appearance, outputs, input
  devices, and programs to start (see [Startup](#startup)). Borders
  (`[windows]`), `[floating]` and window rules (`[[window]]`) are in
  [Window management](window-management.md#borders). The lock
  screen and idle times (`[lock]`, `[idle]`) are in
  [Lock screen](lock-screen.md).
- `reload` reads it again without restarting. An invalid file is
  rejected with the line and the reason, and the old config stays.
  Either way a [notice](status-bar.md#notices) tells how it went.
- Every option has a default, so an empty file gives a working session.
- With no file there at start, `ri3` writes the default config; see
  [First start](#first-start).
- A [host file](#host-file) next to it holds what belongs to this
  machine only.
- The settings of `ri3-tool`'s backup are in their own file next to it,
  `backup.toml`, which `ri3` does not read; see
  [Tool, Configuration](tool.md#configuration). A `[backup]` section in
  the config or a host file is skipped with a warning.
- **Old name.** The file used to be `config`, without `.toml`. When only
  `config` exists, `ri3` at start and `ri3-tool` before any command
  rename it to `config.toml`, so an existing config is never replaced
  by the default one. With both, `config.toml` is used and `config`
  left alone. A path given with `--config` is used as it is.

The format is TOML: well known, has a Rust parser, and gives clear
errors. (Decided in [RFC 0001](../rfcs/0001-first-implementation.md).)

## First start

When `ri3` starts and there is no file at the config path (the default
one or `--config`), it writes the default config there, so a user who
installed the package and logged in has a file to edit at once:

- The text is the one [`ri3-tool init`](tool.md#init) writes, generated
  from the defaults in `ri3-core`: every key with its default value,
  commented out. Without the machine values `init` sets (keyboard
  layout, terminal), so the file gives exactly the session `ri3` runs.
- Only at start, not on `reload`. A file that exists, even an empty or
  invalid one, is never changed: it is created with `create_new`, and a
  file made by someone else in between is left alone.
- The directory is created when missing. Failing to write (read-only
  home, no space) is a warning in the log; `ri3` then runs with the
  defaults, as it would with no file.
- The host file is not written; it is made by `init` or the settings
  window when needed.

A Debian package cannot do this: it is installed once, as root, for
every user, and has [no maintainer scripts](installation.md#debian-package).

## Host file

Built with [`ri3-tool`](tool.md) ([RFC 0011](../rfcs/0011-ri3-tool.md)),
whose [sync](tool.md#sync) needs it.

One config can be shared by several machines, through
[`ri3-tool`](tool.md) or any other way of copying files. What belongs
to one machine goes into its host file:
`$XDG_CONFIG_HOME/ri3/hosts/<hostname>.toml`.

```toml
# ~/.config/ri3/hosts/laptop.toml
[output."eDP-1"]
scale = 2.0

[workspace]
output = { 9 = "eDP-1" }

[input."SynPS/2 Synaptics TouchPad"]
tap = true
```

- **`<hostname>`** is the machine's host name up to the first `.`, as
  `/proc/sys/kernel/hostname` gives it; without that file (not Linux)
  there is no host file. A name with other characters than letters,
  digits, `-` and `_` loads no host file, with a warning in the log.
- **Merging.** The host file takes the same sections as the config. It
  is read after the config, and its values win, key by key, as in the
  merging of [Displays](#displays): `[keys.bindings]` keeps the
  config's bindings and adds or replaces those of the host file.
  `[[startup]]` entries of the host file are started after those of
  the config.
- **Missing** is not an error: no host file means the config alone.
- **Errors** are those of the config, with the host file's path and
  line. `reload` reads both again; one invalid file rejects both, and
  the old config stays.
- **`get_config`** gives both paths, the host file's even when it does
  not exist yet.
- **What the settings window writes there:** settings that name a part
  of this machine: `[output."…"]`, `[workspace] output`,
  `[workspace.<n>] output`,
  `[background."<match>"]` of one display, and `[input."<device name>"]`
  of one device. When the config has the same key, the window removes
  it there, so each setting is in one place. Removing such a key
  removes it from both files. Without a host name every key goes into
  the config. `[keyboard]`, the
  `[input."type:…"]` tables and everything else stay in the config,
  shared.
- Other machines' host files in `hosts/` are not read.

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
layout       = "us,de"     # XKB layouts, switched by `keyboard-layout next`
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
  `keyboard-layout next`, `keyboard-layout prev` and
  `keyboard-layout <n>` (from 0, in the order of `layout`) switch the
  layout of every keyboard; an XKB `grp:` option in `options` switches
  it too.
  Per device under `[input."<device name>"]` is not built yet.
  The [Settings UI](settings.md) writes these same keys.

## Displays

Display (output) settings. Built in
[RFC 0007](../rfcs/0007-outputs-and-input.md).

```toml
[output."DP-1"]
mode     = "2560x1440@144"  # width x height @ refresh rate in Hz
scale    = 1.5              # 1.0 to 4.0, fractional allowed
position = [0, 0]           # top-left corner in the global layout, in logical pixels
transform = "normal"        # normal, 90, 180, 270, flipped, flipped-90, flipped-180, flipped-270
enabled  = true
primary  = true             # the focus and workspace 1 start here

[output."eDP-1"]
mode     = "preferred"      # the mode the display reports as best
scale    = 2.0
position = [2560, 0]

[output."Dell Inc. DELL U2720Q 3ZPBZ63"]   # match by make, model and serial
scale = 1.5

[output."*"]                # applies to every display, below the others
scale = 1.0

[workspace]
output = { 1 = "DP-1", 2 = "DP-1", 9 = "eDP-1" }
```

- **Matching:** a display is matched by connector name (`DP-1`,
  `HDMI-A-1`, `eDP-1`) or by `"<make> <model> <serial>"`, which stays
  the same when the cable moves to another port. Settings merge key by
  key: `"*"`, then the connector table, then the make/model/serial
  table, each overriding the one before. `ri3msg -t get_outputs` shows
  each display's `match` string.
- **Make, model, serial** come from the display's EDID: the
  manufacturer (its name for common makers, else its three-letter id
  such as `XYZ`), the monitor name (else the product code, `0x093E`),
  and the serial string (else the serial number, else `Unknown`).
- **Defaults:** a display with no settings is on, at its preferred
  mode, scale `1.0`, placed to the right of the others.
- **Mode:** `"<w>x<h>"` picks the highest refresh rate at that size;
  `"<w>x<h>@<hz>"` picks the closest refresh rate. A mode the display
  does not offer: `reload` rejects the file with the modes it offers;
  at start and on hotplug the preferred mode is used, with a warning.
  If the driver refuses a mode, the one before stays, logged.
- **Scale:** 1.0 to 4.0, rounded to 1/120. Layout and positions are in
  logical pixels; borders, title bars, the cursor and every surface are
  drawn at the scale. Clients get the integer scale rounded up and the
  exact one through `wp_fractional_scale_v1`; a client that draws at a
  lower scale is scaled up.
- **Position:** in logical pixels, after scale and transform. Displays
  without `position` go after the others, left to right by connector
  name, at `y = 0`. Displays must not overlap: `reload` rejects such a
  file; at start and on hotplug the later display (by name) moves to
  the right, with a warning.
- **Disabling:** `enabled = false` turns a display off and takes it out
  of the layout; its workspaces move to another display, as on unplug.
  If every display would be off, the first by name stays on, with a
  warning.
- **Primary:** at start the focus and workspace 1 are on it; displays
  plugged in later never take the focus. Several primary: the first by
  name wins, with a warning. None: the first by name.
- **Hotplug:** when a display is plugged in, its settings are applied.
  When it is unplugged, its workspaces move to the remaining displays
  and come back when it returns.
- **Reload** applies changes to the connected displays; a display whose
  settings did not change is not touched.
- **Workspaces:** `[workspace.<n>] output` ties a workspace to a display
  by connector or match string, or a list of them tried in order, as in
  [Workspaces](workspaces.md#config); `[workspace] output = { 9 = "eDP-1" }`
  is the short form for one each. If no display of a workspace is
  connected, it opens on the focused one.
- **Backends:** from a TTY everything applies. In `ri3 --nested` only
  `scale` applies. `ri3 --headless` has one `headless` display of
  1920x1080, or those `RI3_HEADLESS_OUTPUTS` lists
  (`"A=1920x1080,B=2560x1440"`), for tests.
- **`adaptive-sync`** (VRR) is not built yet; it is accepted and
  ignored with a warning.
- The [Settings UI](settings.md) writes these same keys.

**`output` command:** "Change a display until the next reload."

| Command | Does |
|---------|------|
| `output <name> mode <mode>` | as `mode` above |
| `output <name> scale <s>` | as `scale` |
| `output <name> position <x> <y>` | as `position` |
| `output <name> transform <t>` | as `transform` |
| `output <name> enable` / `disable` / `toggle` | turn it on or off |

`<name>` is a connector, a match string in quotes
(`output "Dell Inc. DELL U2720Q 3ZPBZ63" scale 2`), or `current`, the
focused display. A change is checked like the config and refused with
the reason, such as a mode the display does not offer or an overlap.
`reload` brings back the config values.

**IPC:** `get_outputs` lists each display with `name`, `make`, `model`,
`serial`, `match`, `enabled`, `primary`, `scale`, `transform`,
`current_mode` (`{"width","height","refresh"}`, refresh in mHz),
`modes`, and, while it is on, `rect`, `usable`, `focused` and
`current_workspace`.

## Input devices

Settings for pointers, touchpads and touch screens, passed to libinput.
Built in [RFC 0007](../rfcs/0007-outputs-and-input.md).

```toml
[input."type:touchpad"]
tap            = true
natural-scroll = true
accel-speed    = 0.2

[input."type:pointer"]
accel-profile = "flat"

[input."Logitech G502"]       # a device name, as `ri3msg -t get_inputs` shows it
accel-speed   = -0.3
scroll-factor = 1.5

[input."*"]
left-handed = false
```

- **Matching:** a device name as libinput gives it, `"type:keyboard"`,
  `"type:pointer"`, `"type:touchpad"`, `"type:touch"`, or `"*"`. Merged
  key by key: `"*"`, then the type, then the name.
- **Keys** (all optional; unset keeps libinput's default):

| Key | Values | For |
|-----|--------|-----|
| `enabled` | bool | all |
| `tap`, `tap-drag`, `tap-drag-lock` | bool | touchpad |
| `natural-scroll` | bool | pointer, touchpad |
| `accel-profile` | `adaptive`, `flat` | pointer, touchpad |
| `accel-speed` | -1.0 to 1.0 | pointer, touchpad |
| `left-handed` | bool | pointer, touchpad |
| `middle-emulation` | bool | pointer, touchpad |
| `disable-while-typing` | bool | touchpad |
| `click-method` | `button-areas`, `clickfinger` | touchpad |
| `scroll-method` | `two-finger`, `edge`, `on-button-down`, `none` | pointer, touchpad |
| `scroll-factor` | 0.1 to 10.0, applied by `ri3` | pointer, touchpad |

- Touchpads get `tap = true` and `natural-scroll = true` unless the
  config says otherwise; everything else keeps libinput's defaults.
- An unknown key, device type or value, or a value out of range,
  rejects the file. A key the device does not support is logged once
  per device and skipped.
- Settings apply when a device is added and on `reload`. Only from a
  TTY: nested, the session around `ri3` owns the devices.
- Keyboard `layout`, `variant` and `options` per device are not built
  yet; they are accepted and ignored with a warning.
- The [Settings UI](settings.md) Input page writes these same tables.
- **IPC:** `get_inputs` lists the devices:
  `[{"name": "SynPS/2 Synaptics TouchPad", "type": "touchpad",
  "settings": {"tap": true, …}, "supported": ["tap", …]}]`, with the
  settings in effect and the keys the device supports. The `input`
  event names a device that was used, at most every 200 ms per device
  and only while someone subscribes.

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
- **`floating`** opens that first window floating. It and `workspace`
  come after the [window rules](window-management.md#window-rules).
- **`restart`**: when the program exits, `ri3` starts it again, waiting
  1, 2, 4 … up to 60 seconds between tries. After 5 exits in a minute
  it gives up and shows an error [notice](status-bar.md#notices).
- **`on-reload`**: also runs the command on every `reload`. Off by
  default, so `reload` does not start a second copy of every program.
- **`delay`** waits that many seconds before starting the program.
- **`enabled = false`** keeps an entry without starting it.
- Programs start in the order listed, without waiting for each other.
  The session never waits for a startup program, so a slow or missing
  program cannot block login.
- **Environment:** programs get `WAYLAND_DISPLAY`, `DISPLAY` (ri3's
  [Xwayland](#xwayland), while it runs; never an X server of a session
  around `ri3`), `XDG_CURRENT_DESKTOP=ri3`, `XDG_SESSION_TYPE=wayland`
  and `RI3_SOCK`. Startup programs wait for Xwayland to be ready, at
  most 5 seconds, so they get `DISPLAY`. Started from a TTY, `ri3` also passes these to the
  systemd user session and D-Bus activation, so services started later
  see them too: without them, `gpg-agent`'s `pinentry` finds no password
  window (`gcr-prompter`) and asks in the terminal that ran `gpg`
  instead. A nested or headless `ri3` does not, so it never takes over
  the variables of the session around it.
- **XDG autostart:** with `xdg-autostart = true` (the default), `ri3`
  also starts the `.desktop` files in `$XDG_CONFIG_HOME/autostart` and
  `/etc/xdg/autostart`, following their `Hidden`, `OnlyShowIn` and
  `NotShowIn` keys. A `[[startup]]` entry with the same command wins.
- **Output:** each program's stdout and stderr go to the `ri3` log,
  tagged with the command.
- **Errors:** a command that cannot start (not found, not executable:
  `sh` exits 127 or 126) is reported in the log and as an error
  [notice](status-bar.md#notices); the other programs still start.
- The built-in UIs (bar and others) are not listed here; they start on
  their own unless turned off in their own config section.

## Screenshots

`[screenshot]` sets where screenshots are saved and their names; see
[File](screenshots.md#file).

## Xwayland

X11 programs (VirtualBox, older Java and Electron apps, Wine) run
through Xwayland, which `ri3` starts with the session (RFC 0018).

```toml
[xwayland]
enabled = true   # false: no Xwayland, no DISPLAY
```

- Started when `ri3` starts, rootless, on the first free display number
  (`:0`, `:1`, …); a nested or headless `ri3` starts its own as well.
- A missing `Xwayland` is logged once (`ri3-tool doctor` names the
  package); the session runs without it, and without `DISPLAY`.
- If Xwayland exits, `ri3` logs it, closes its windows and does not
  start it again; new programs get no `DISPLAY`.
- A `reload` that changes `enabled` applies at the next start of `ri3`.
- Its windows: [X11 windows](window-management.md#x11-windows). The
  clipboard and the primary selection are shared with Wayland programs
  both ways, whichever window has the focus, so VirtualBox's shared
  clipboard works. X11 windows on a scaled display are drawn scaled
  up, so they look soft.
