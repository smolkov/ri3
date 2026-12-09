# Architecture

What `ri3` is made of and how its parts talk to each other. Goals,
terms and the list of feature files are in the
[spec readme](readme.md). Choices not yet agreed are marked
**(proposal)**.

## Cargo workspace

`ri3` is a Cargo workspace. Each crate lives in `crates/<name>`.

```
ri3/
├── Cargo.toml        workspace
└── crates/
    ├── ri3-core/        core library
    ├── ri3-wm/          window manager
    ├── ri3-status/      status bar
    ├── ri3-run/         application runner
    ├── ri3-lock/        lock screen
    ├── ri3-settings/    settings window
    ├── ri3-services/    clients of NetworkManager, BlueZ and the sound server
    ├── ri3-agent/       AI agent (later)
    └── ri3-tool/        command line: setup, import, backup, sync, doctor
```

## Compositor

`ri3` is a Wayland compositor: it is the display server, not a client of
one. It owns outputs, input devices and rendering. `ri3` is a tiling Wayland compositor and a drop-in replacement for the i3 window manager for X11

Built on [Smithay](https://github.com/Smithay/smithay), the
Rust library for Wayland compositors. It covers the Wayland protocol,
DRM/KMS output, libinput, and Xwayland, and needs no C compositor library.
The alternative is wlroots through bindings, which is more complete but
adds `unsafe` and a C dependency.

Protocols supported from the start:

- `xdg-shell`: normal application windows.
- `wlr-layer-shell`: bars, launchers, backgrounds, notifications.
- `ext-session-lock`: lock screens.
- `xdg-decoration`: windows draw no title bar of their own unless asked.
- `linux-dmabuf`: clients that draw on the GPU hand over their buffers
  without a copy. Offered with the formats the renderer imports, and
  with the GPU that drives the screens as the main device. It is there
  from the TTY once that GPU is open, and nested once the window is up;
  a headless `ri3` has no renderer and does not offer it.
- `primary-selection`: middle-click paste.
- `ext-data-control` and `wlr-data-control`: clipboard tools
  (`wl-copy`, `wl-paste`, clipboard managers) read and set the clipboard
  and the primary selection without a window. Without it `wl-copy` opens
  a window to get the focus; tiled, it resized the other windows, and a
  terminal that copies its selection through `wl-copy` lost it. Every
  client may use it, as on sway; X11 programs read the clipboard freely
  anyway.
- Xwayland and `xwayland-shell`: X11 applications, with the clipboard
  and the primary selection shared both ways.

## Parts

| Part | Job |
|------|-----|
| Core | Main loop, Wayland protocol, input, rendering. |
| Tree | Outputs, workspaces, containers, focus. Pure data, no I/O, fully unit tested. |
| Commands | Parses and runs commands against the tree. The only way the tree changes. |
| Config | Loads and checks the config file, applies it, reloads it. |
| IPC | A Unix socket for running commands and reading state from scripts. |
| UIs | Status bar, runner, lock screen, command panel, theme panel, settings, sound, Wi-Fi, Bluetooth; the agent **(later)**. |

The core runs one event loop. Work that may block (D-Bus, network, disk)
runs off the loop and reports back through a channel.

UIs are separate Wayland clients started by `ri3`, using
layer-shell. A crash in a UI then cannot kill the session, and each UI can
be replaced by an external tool such as `waybar` or `fuzzel`. The cost is
more processes and a protocol between them and the core.

## UI toolkit

Built-in UIs use [iced](https://github.com/iced-rs/iced), a pure-Rust GUI
library. Its update loop takes async subscriptions, so IPC events and
D-Bus replies arrive as messages and never block drawing.

- **Layer-shell surfaces** (status bar): built with
  [`iced_layershell`](https://github.com/waycrate/exwlshelleventloop),
  which anchors a surface to an output edge and reserves its space.
- **Normal windows** (settings): plain iced windows over `xdg-shell`.
- **Audio controls** (sound settings): volume sliders and knobs from
  [`iced_audio`](https://github.com/iced-rs/iced_audio).

**Renderer.** The settings window, the runner and the lock screen draw
on the GPU with iced's `wgpu` renderer; the bar and the panels of
`ri3-status` draw in software with `tiny-skia`: they are small, redrawn
rarely, and start without opening a GPU. A software renderer redraws a
whole window on each scroll step, which is slow for a large window on a
large screen.

- iced picks its renderer from `ICED_BACKEND` only, so each UI starts
  itself again once at its start with the value it needs
  (`ri3_ui::renderer`). A value set by the user wins.
- A UI uses the GPU only when the compositor offers `linux-dmabuf`, and
  then the integrated GPU (`WGPU_POWER_PREF=low`), which usually drives
  the screens.
- wgpu panics, instead of failing, when it cannot show on the
  compositor, as with the other GPU of a laptop with two. A UI whose
  renderer panics starts itself again in software; the lock screen then
  takes over the lock it holds.

All of these crates must use the same iced version (0.14 at the time of
writing). Widgets and the theme shared by the UIs live in one crate, so
the UIs look the same.

## Commands

Every action is a command. Key bindings, the command panel, the IPC socket
and the config all run the same commands, so anything one can do, all can
do.

- A command has a name, arguments, and a one-line description.
- Several commands can be joined with `;` and run in order. A `;` in
  quotes, read as `sh` reads them, does not split.
- A command that fails reports an error and changes nothing.

Examples: `focus left`, `focus parent`, `move right`, `workspace 3`, `layout tabbed`,
`split vertical`, `floating toggle`, `border toggle`, `fullscreen toggle`, `kill`,
`exec <program>`, `screenshot area`, `reload`, `exit`.

## IPC

- A Unix socket at `$XDG_RUNTIME_DIR/ri3/ipc.sock`; its path is also in
  `RI3_SOCK`.
- Clients send commands and get the result.
- Clients can read the tree, workspaces, outputs (with make, model,
  modes and scale, also those turned off; see
  [Displays](configuration.md#displays)), input devices with their
  settings (`get_inputs`), the bar config
  (`get_bar_config`), the sound config (`get_sound_config`), the
  runner config (`get_runner_config`), the current mode's key
  bindings with the mode names (`get_bindings`), the path of the
  config file and of this machine's [host file](configuration.md#host-file)
  (`get_config`), the theme in use, resolved
  (`get_theme`), and every theme with the current one marked
  (`get_themes`) as JSON. A command that prints text, such as
  `theme list`, has it in its reply as `output`. `record_keys` makes the next key
  combination a `keys` event instead of running its binding, for the
  settings window.
  The tree's root has `layer_focus`: the namespace of the layer surface
  with the keyboard, and `locked`: whether the session is locked.
  Clients can subscribe to events: window
  opened, closed, focused or retitled; workspace created (`init`),
  gone (`empty`), moved to another output (`move`) or focused; mode
  changed; config reloaded; output plugged in or out (`output`); `[bar]`
  changed on reload (`bar`); a quick panel, command panel or sound
  command for `ri3-status` (`ui`, with the focused output); the session
  locked or unlocked (`lock`); the settings window asked to show a page
  (`settings`); an input device used (`input`); keys recorded
  (`keys`); the theme in use changed (`theme`, with the theme as
  `get_theme` gives it); a [notice](status-bar.md#notices) to show
  (`notice`, with its level, text, the focused output and its timeout).
  The `ui` event of `session-dialog` also lists the power `actions`
  logind allows. The message formats are
  documented in
  `ri3-core/src/ipc/mod.rs`.
- A `ri3msg` command-line tool sends commands and prints replies.
