# ri3

A tiling Wayland compositor in Rust, a drop-in replacement for i3. See
[`spec/`](spec/readme.md) for what it does and [`rfcs/`](rfcs/readme.md)
for how it is built.

## Installation

From the Debian package (Debian 13, `amd64`), from the
[releases](https://github.com/smolkov/ri3/releases):

```sh
sudo apt install ./ri3_0.1.0-1_amd64.deb   # all programs, session, PAM and portal files
ri3-tool init                            # config, default session, backup
```

To check first that the package was built by this repository's release
workflow, with the [GitHub CLI](https://cli.github.com) (releases after
0.1.0):

```sh
gh attestation verify ri3_0.2.0-1_amd64.deb --repo smolkov/ri3 \
  --signer-workflow smolkov/ri3/.github/workflows/release.yml
```

Display managers list "ri3" at once. `sudo apt remove ri3` removes it,
`purge` also `/etc/pam.d/ri3-lock`; the config in `$HOME` stays.

On the first login without a config, `ri3` writes `~/.config/ri3/config.toml`
with every option and its default, commented out. An existing file is
never touched; one under the old name `~/.config/ri3/config` is renamed
to `config.toml` once. `ri3-tool init` also sets the keyboard layout and terminal
of the machine (`init --force` when the file is there already).

From source, for all users under `/usr/local`:

```sh
sudo apt install libseat-dev libinput-dev libudev-dev libgbm-dev \
  libxkbcommon-dev libpam0g-dev libpulse-dev libclang-dev pkg-config
ci/install.sh                # builds and installs, asks for sudo
ci/install.sh --uninstall    # removes it again
```

`ci/package.sh` builds the package itself (needs `cargo-deb`);
`ci/package-container.sh <dir>` builds it on Debian 13 in a container,
as CI does (needs `docker`, or `ENGINE=podman`). A release: set the
version in `Cargo.toml`, tag `v<version>`, push the tag; CI builds and
tests the package, and once you approve the job `publish`, attaches it
to the GitHub release. All of it:
[`spec/installation.md`](spec/installation.md).

Who changes a dependency runs `ci/audit.sh`; what to do with a finding:
[`spec/security.md`](spec/security.md).

## Setup, backup and sync

`ri3-tool` sets `ri3` up and keeps its config safe. On a new machine:

```sh
ri3-tool init           # config, host file, session and PAM files, backup repository
ri3-tool import sway    # or i3: turn that config into a ri3 config
ri3-tool doctor --fix   # find and repair what keeps ri3 from starting
```

`init` asks before it changes anything (`--dry-run` shows what it would
do, `--no-system` skips the files under `/usr/local` and `/etc`). The
backup is a plain git repository in `~/.local/share/ri3/backup`:

```sh
ri3-tool backup                 # commit the ri3 config, themes and listed files
ri3-tool status; ri3-tool diff  # what changed since the last backup
ri3-tool backup list            # every file and package in the backup
ri3-tool log                    # the backups, newest first
ri3-tool restore HEAD~2         # put an old state back (backs up the current one first)
```

To share the config between machines, give it a remote and sync:

```sh
ri3-tool login github           # a token, kept in the desktop keyring
ri3-tool remote github          # a private repository `desktop-config`
ri3-tool sync                   # back up, take the other machines' changes, push
ri3-tool setup github:me/desktop-config   # on the new machine
```

What to back up is set in `~/.config/ri3/backup.toml`, next to the
config, or changed with `backup add` and
`backup remove`, which take files, directories and Debian packages and
tell them apart by themselves (`--path` or `--package` to force one):

```sh
ri3-tool backup add ~/.config/nvim/ alacritty ripgrep   # --now backs up right after
ri3-tool backup remove ~/.config/nvim/lazy-lock.json ripgrep
ri3-tool restore --packages     # install the listed packages missing here
```

```toml
# ~/.config/ri3/backup.toml
[backup]
sets    = ["ri3", "terminal", "shell"]   # also "gtk", "wm", "autostart"
paths   = ["~/.config/nvim/"]
exclude = ["*.log"]

[backup.packages]
debian = ["alacritty", "ripgrep"]        # names only; Debian and derivatives
```

A config from before has the `[backup]` section in the config itself.
`ri3` ignores it there, and `ri3-tool` refuses to back up until
`ri3-tool doctor config --fix` has moved it to `backup.toml`, comments
and all. Update `ri3-tool` on every machine first: an older one reads
`[backup]` only from the config.

`setup` installs the listed packages that are missing, after asking
once (`sudo apt-get install -- …`); `status` lists them as `P` lines,
`doctor packages` checks them, and `backup remove` never uninstalls
anything.

Files that look like secrets (keys, tokens, `~/.ssh`) are never backed
up. `ri3-tool completions --install` adds shell completion. Exit codes:
0 done, 1 error, 2 wrong arguments, 3 changes found. All of it:
[`spec/tool.md`](spec/tool.md).

## Application runner

`Mod+d` opens the runner at the top of the focused output: type to
filter the installed applications, move with the arrow keys, `Enter` to
start, `Escape` to close. Recently started ones come first; a query
that matches nothing offers `Run "<query>"` as a shell command.

```toml
[runner]
terminal = "foot"        # runs apps marked Terminal=true: `foot htop`

[keys.bindings]
"Mod+d" = "runner"       # the default; "exec fuzzel" to use fuzzel
```

`ri3-run --launch org.gnome.Calculator` starts one application from a
key binding or a script; `ri3-run --list` shows what the runner lists.
All options: [`spec/panels.md`](spec/panels.md#application-runner).

## Command panel

`Mod+Shift+p` lists every `ri3` command with its description and key
binding. Type to filter, `Enter` to run; a command with arguments asks
for them next (`workspace` › `2`), `Backspace` goes back a step.
Recently run commands come first, and an error from `ri3` is shown in
the panel. Typing `wifi` and `Enter` opens the Wi-Fi panel. All of it:
[`spec/panels.md`](spec/panels.md#command-panel).

## Screenshots

| Keys | Takes | Goes to |
|------|-------|---------|
| `Print` or `Mod+Shift+s` | selected area | clipboard |
| `Shift+Print` | selected area | file |
| `Ctrl+Print` | focused output | clipboard |
| `Ctrl+Shift+Print` | focused output | file |
| `Alt+Print` | focused window | clipboard |

To select, drag with the left mouse button. A click takes the window
under the pointer, `Enter` the whole output; `Escape` or the right
button cancels.

The command panel lists all of them, and scripts can run
`ri3msg screenshot [area|window|output] [--clipboard|--file|--both]`.
Files are PNGs in `~/Pictures/Screenshots` (or your own pictures
directory); this and the keys can be changed:

```toml
[keys.bindings]
"Print" = "screenshot area --both"     # another action on a key
"Alt+Print" = ""                       # no key

[screenshot]
directory = "~/Pictures/Screenshots"
name = "%Y-%m-%d-%H%M%S"               # without `.png`; time as in strftime
```

## Lock screen

`Mod+Ctrl+l` or `ri3msg lock` locks the session with `ri3-lock`: the
time, the date and a password field on every output. Type the password
and `Enter`. It also locks after 5 minutes without input, before
suspend, and on `loginctl lock-session`; the screens go off after 10
minutes. A video player that asks to keep the screen on stops both.

```toml
[lock]
command      = "ri3-lock"   # or "swaylock -f"
before-sleep = true

[idle]
lock        = 300           # seconds; 0 never
screens-off = 600
```

Building `ri3-lock` needs the PAM headers (`libpam0g-dev` on Debian).
It checks passwords with the PAM service `ri3-lock`, else `login`; to
use its own, `ri3-tool init` (or `doctor --fix pam`) installs it. If
the lock screen crashes the session stays locked and `ri3` starts it
again. All of it: [`spec/lock-screen.md`](spec/lock-screen.md).

## Displays and input devices

Displays are placed left to right at their best mode until the config
says otherwise. `ri3msg -t get_outputs` shows each one's `match`
string, which stays the same on any port:

```toml
[output."eDP-1"]
scale = 1.5

[output."Dell Inc. DELL U2720Q 3ZPBZ63"]
mode     = "3840x2160@60"
scale    = 2.0
position = [-1920, 0]       # left of the laptop screen
primary  = true             # focus and workspace 1 start here

[workspace]
output = { 1 = "Dell Inc. DELL U2720Q 3ZPBZ63", 9 = "eDP-1" }

[input."type:touchpad"]
tap            = true       # the default, as natural-scroll
natural-scroll = false

[input."Logitech G502"]     # names from `ri3msg -t get_inputs`
accel-profile = "flat"
accel-speed   = -0.3
```

`ri3msg output eDP-1 scale 2` or `ri3msg output current disable` tries
a change until the next `reload`. All of it:
[`spec/configuration.md`](spec/configuration.md#displays).

Displays and input devices differ per machine, so they can go in a host
file, `~/.config/ri3/hosts/<hostname>.toml`, next to the config. `ri3`
reads it after the config: its tables add to and override the config's
keys, and its `[[startup]]` entries run after the config's. The
settings window writes display, background and device settings there.
See [`spec/configuration.md`](spec/configuration.md#host-file).

## Workspaces

Each workspace can have a table of its own with a name and an icon for
the bar, the display it opens on, its first layout, and whether the bar
always shows it. Commands keep using numbers: `Mod+2` still runs
`workspace 2`.

```toml
[workspace]
auto-back-and-forth = true     # Mod+2 on workspace 2 goes back

[workspace.1]
name       = "term"
icon       = "\uF120"           # a Nerd Font icon; needs such a [bar] font
persistent = true              # on the bar even when empty

[workspace.2]
name   = "web"
layout = "tabbed"              # starts tabbed

[workspace.9]
output = ["HDMI-A-1", "eDP-1"] # the first one connected; best in the host file
label  = "{icon}"              # only the icon for this one

[bar.workspaces]
label     = "{num} {icon} {name}"   # default "{num}: {name}"
min-width = 28                      # pixels, so the buttons do not jump
```

An empty `{name}` or `{icon}` is left out with its `:` and spaces, so a
workspace without a table shows its number. `[workspace] output = { 9 =
"eDP-1" }` still works as a short form. i3's `names = { … }` is not a
key; `ri3-tool import` turns `set $ws2 "2: web"` into `[workspace.2]`.
All options: [`spec/workspaces.md`](spec/workspaces.md#config).

`keyboard-layout next`, `prev` or a number switches between the layouts
of `[keyboard] layout`.

## Borders, floating windows and window rules

```toml
[windows]
border            = "pixel"    # tiled: normal (title bar), pixel or none
floating-border   = "normal"
hide-edge-borders = "smart"    # none, smart (only window) or both (screen edges)
mouse-warping     = "output"   # the pointer follows the focus to another display; or none

[floating]
size    = ["60%", "60%"]       # first size of a window that floats
step    = 20                   # pixels per `move`
dialogs = true                 # dialogs and fixed-size windows float
dialog-border = "none"         # dialogs draw their own title bar

[[window]]                     # app-id, title, class, instance: regex
app-id   = "^pavucontrol$"
floating = true
size     = [800, 500]

[[window]]
title    = "Picture-in-Picture"
floating = true
border   = "none"
position = ["100%", "100%"]    # bottom right
```

- `border normal`, `border pixel 4`, `border none` and `border toggle`
  change the focused window; bind them like any command, such as
  `"Mod+Shift+b" = "border toggle"`.
- The settings window and password prompts (`gcr-prompter`, `pinentry`,
  Firefox's "Password Required") float, centred; prompts take the
  focus, so the password goes to them, and have the `dialog-border`. A `[[window]]` rule with
  `floating = false` tiles one again.
- A rule can also put a window on a `workspace`, and `focus = true`
  focuses it there. `[[startup]] floating = true` floats a program's
  first window.
- `ri3-tool import` turns i3's `default_border`, `hide_edge_borders`,
  `for_window` and `assign` into these.
- A window that asks to be fullscreen gets it: VirtualBox's `Host+F`
  and `Host+C`, a video player, a browser's `F11`. `Mod+f` ends it too.
- X11 programs (VirtualBox, older apps) run through Xwayland, which
  `ri3` starts; `class` and `instance` rules match them. Copy and paste
  works between X11 and Wayland programs, so VirtualBox's shared
  clipboard does too. `[xwayland] enabled = false` turns it off.
  Needs the `xwayland` package.
- Clipboard tools (`wl-copy`, `wl-paste`, clipboard managers) work
  without opening a window, so a terminal or editor that copies a
  selection through them keeps it.

All of it: [`spec/window-management.md`](spec/window-management.md).

## Settings window

`Mod+comma` or `ri3msg settings` opens `ri3-settings`;
`ri3msg settings appearance` (or `display`, `keys`, `input`, `keyboard`,
`mouse`, `touchpad`, `power`, `wifi`, `bluetooth`, `sound`) opens it on
one page. Each is also in the command
panel (`Mod+Shift+p`): type "settings" or what you want to change, such
as "resolution" or "touchpad". It writes the config file,
keeping its comments, and reloads `ri3`:

- **Appearance:** every theme as a small picture, click to use it; the
  light and dark themes; duplicate, rename and delete theme files; edit
  the colours with a live preview; border styles of tiled and floating
  windows; workspace names, icons, layouts and the bar's label format;
  overrides for borders, the bar, panels and the lock screen.
- **Display:** drag the displays into place; resolution, refresh rate,
  scale, rotation, on and off, primary. A change that could leave the
  screen unreadable goes back after 15 seconds unless kept.
- **Keys:** what `Mod` is, every binding by group with search, new keys
  recorded by pressing them, modes, reset to the defaults.
- **Input:** keyboards, mice and touchpads, all or one device at a time:
  layouts, repeat, speed, scrolling, tapping.
- **Power:** when to lock and turn the screens off, the lock program.
- **Wi-Fi:** networks in range, hidden and enterprise (PEAP, TTLS)
  networks, saved networks: connect automatically, priority, metered,
  forget. Needs NetworkManager.
- **Bluetooth:** pair headphones, speakers, keyboards, mice and phones,
  with PIN and code prompts; a paired headset becomes the sound device.
  Needs BlueZ. While the window is open it answers pairing requests.
- **Sound:** default output and input, volume, balance, ports, a test
  sound per channel, the microphone level, card profiles and Bluetooth
  codecs, apps that play or record and where they go. Needs PipeWire
  (or PulseAudio).

The Wi-Fi and sound quick panels have *All settings…* for these pages.
Only the Appearance, Keys, Display, Input, Power pages and the volume
step write the config; Wi-Fi, Bluetooth and sound settings are kept by their
services, so other tools see them.

`ri3msg -t get_config` prints the paths of the config file and the host
file. All of it:
[`spec/settings.md`](spec/settings.md).

## Themes

One theme colours window borders and title bars, the bar, every panel,
the lock screen and the settings window; changing it changes them all
at once, without restarting anything.

```toml
[theme]
name  = "nord"              # built in, or themes/<name>.toml
light = "flexoki-light"     # what `theme toggle` switches between
dark  = "nord"
font  = "Inter 10"          # every UI; `[bar] font` still wins for the bar

[theme.palette]             # the config wins over the theme
accent = "#81a1c1"

[theme.windows]
border-width   = 3
focused-border = "accent 80%"   # default "accent 60%": 60 % accent, 40 % background
```

- `Mod+Shift+t` opens the theme panel: the arrow keys preview each
  theme on the desktop, `Enter` keeps it, `Escape` goes back.
- `ri3msg theme nord` applies a theme until the next `reload`;
  `theme nord save` writes it to the config. `theme next`, `theme prev`
  and `theme toggle` step through them; `theme list` prints them.
- Built in: `ri3-dark` (default), `ri3-light`, `atom-one-dark`,
  `flexoki-dark`, `flexoki-light`, `material-oceanic`, `monokai`,
  `nightfox`, `nord`, `one-light`, `solarized-dark`, `tokyo-night`.
  A file `~/.config/ri3/themes/<name>.toml` holds the same
  `[theme.palette]` and override tables and adds a theme.
- GTK and portal apps follow light or dark through `gsettings`
  (`org.gnome.desktop.interface color-scheme`), when it is installed.

The built-in schemes are after their authors' work: Atom One Dark and
One Light (GitHub, MIT), Flexoki (Steph Ango, MIT), Material Theme
Oceanic (Mattia Astorino, MIT), Monokai (Wimer Hazenberg), Nightfox
(EdenEast, MIT), Nord (Arctic Ice Studio and Sven Greb, MIT), Solarized
(Ethan Schoonover, MIT) and Tokyo Night (enkia, MIT). All of it:
[`spec/theme.md`](spec/theme.md).

## Status bar

`ri3` starts its own bar, `ri3-status`, on every output. With no
`[bar]` section in `~/.config/ri3/config.toml` it shows at the top:

```
 1  2  3   resize   foot — ~/ws/ri3          BAT 87%   Sat 06 Dec 14:05
```

```toml
[bar]
enabled  = true             # false: no built-in bar (use waybar)
position = "top"            # or "bottom"
height   = 26               # pixels
font     = "Inter 10"       # family and size in points

[[bar.blocks]]
type     = "command"
command  = "curl -s 'wttr.in/?format=%t'"
interval = 600              # seconds
on-click = "xdg-open https://wttr.in"

[[bar.blocks]]
type = "battery"

[[bar.blocks]]
type   = "clock"
format = "%a %d %b %H:%M"
```

- Click a workspace to switch to it; scroll over the workspaces for the
  next or previous one. Labels and persistent workspaces:
  [Workspaces](#workspaces).
- A `command` block shows the first line its command prints. Exit
  status 33 shows it in the warning colour, 34 as critical.
- `ri3msg reload` applies a changed `[bar]` at once.
- If the bar crashes, `ri3` starts it again.

All options: [`spec/status-bar.md`](spec/status-bar.md).

## Notices and the session dialog

`ri3-status` shows short notices in the top-right corner, under the
bar: "Config reloaded" after `Mod+Shift+c`, the line and the reason
when the config has an error, a startup program that cannot start.
Errors stay until clicked; the others go after a few seconds. Scripts
show their own:

```sh
ri3msg notify "Backup done"
ri3msg notify --warning "Disk almost full"
ri3msg notify --error "Backup failed"
```

```toml
[notices]
enabled = true   # false: only the log
timeout = 3      # seconds for info; warning twice that
```

`Mod+Shift+e` asks before the session ends: *Lock*, *Log out*,
*Suspend*, *Reboot*, *Power off* or *Cancel*, which has the focus.
Arrow keys or `Tab` move, `Enter` presses, `Escape` cancels. The power
buttons show only when logind allows them. `ri3msg exit` still ends the
session at once; `ri3msg suspend`, `reboot` and `poweroff` do the rest
without asking. All of it:
[`spec/status-bar.md`](spec/status-bar.md#notices).

## Quick panels

The bar's `network` and `volume` blocks open the Wi-Fi and sound
panels:

```toml
[[bar.blocks]]
type = "network"            # ▂▄▆█ HomeNet, or LAN with a cable; click: Wi-Fi panel

[[bar.blocks]]
type = "volume"             # VOL 62%; click: panel, middle: mute, scroll

[sound]
step = 5                    # percent per `volume up` / scroll step

[keys.bindings]
"XF86AudioRaiseVolume" = "volume up"
"XF86AudioLowerVolume" = "volume down"
"XF86AudioMute"        = "volume mute toggle"
"XF86AudioMicMute"     = "mic mute toggle"
"Mod+Shift+w"          = "wifi-panel"
```

- Click the network block: the Wi-Fi panel opens under it. Move the
  pointer to the volume block: the sound panel takes its place. Click
  outside or press `Escape` to close it.
- `ri3msg sound-panel` opens the sound panel on the focused output,
  with the keyboard: `Tab` moves, the arrows change, `m` mutes.
- In the Wi-Fi panel, click a network to join it; a new secured one
  asks for its password in its row. Click the current one twice to
  disconnect. With a cable in, the panel shows the wired connection
  above the Wi-Fi networks.
- With `waybar`, a click action `ri3msg wifi-panel` opens the same
  panel; `[bar] enabled = false` keeps `ri3-status` running for the
  panels.

Sound goes through PipeWire's PulseAudio interface, Wi-Fi through
NetworkManager. All options: [`spec/sound.md`](spec/sound.md),
[`spec/wifi.md`](spec/wifi.md).
