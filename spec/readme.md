# ri3 specification

`ri3` is a tiling window manager for Wayland, written in Rust. It works
like i3: windows are placed in a tree of containers, managed by
keyboard, and everything is set in one text config. It adds the parts
a desktop needs around the window manager, such as a status bar, an
application runner and a lock screen, so a working session needs no
other tools.

## Goals

- **Familiar to i3 users.** The same model of workspaces, containers and
  layouts, and the same kind of commands. An i3 user is productive
  without reading the manual.
- **Flexible.** Every action is a command. Commands can be bound to keys,
  run from the command panel, or sent over IPC. Every built-in UI can be
  turned off and replaced by an external tool.
- **Fast.** Input is handled and frames are drawn without waiting on slow
  work. Slow work (disk, network, D-Bus) never blocks the main loop.
- **Safe.** No `unsafe` outside the places that talk to C libraries. A
  crash of a UI part does not take down the session.

## Non-goals

- X11 window manager mode. X11 apps run through Xwayland.
- Full compatibility with the i3 config file or i3 IPC protocol.
- Animations and visual effects beyond what tiling needs.

## Files

| File | Describes |
|------|-----------|
| [`architecture.md`](architecture.md) | Crates, compositor, parts, UI toolkit, commands and IPC. |
| [`window-management.md`](window-management.md) | The container tree, layouts, floating, focus and move keys, borders, window rules. |
| [`workspaces.md`](workspaces.md) | The 10 workspaces, their commands and keys, their tables: name, icon, output, layout. |
| [`keybindings.md`](keybindings.md) | How key bindings and modes work. |
| [`configuration.md`](configuration.md) | The config file: keys, displays, startup programs. |
| [`theme.md`](theme.md) | Colours for windows, the bar and all UIs; theme files and commands. |
| [`status-bar.md`](status-bar.md) | The bar, workspace labels and its blocks. |
| [`panels.md`](panels.md) | Application runner, command panel, theme panel. |
| [`screenshots.md`](screenshots.md) | Screenshots: the command, keys, selecting with the mouse, clipboard and files. |
| [`lock-screen.md`](lock-screen.md) | The lock screen. |
| [`settings.md`](settings.md) | The settings window and its pages. |
| [`sound.md`](sound.md) | Sound management, the sound quick panel, and Bluetooth audio. |
| [`wifi.md`](wifi.md) | Wi-Fi management and the Wi-Fi quick panel. |
| [`bluetooth.md`](bluetooth.md) | Bluetooth management. |
| [`agent.md`](agent.md) | **(later)** The AI agent: panel, tools, permissions, providers and models. |
| [`installation.md`](installation.md) | Installing `ri3`: the Debian package, from source, and the release. |
| [`security.md`](security.md) | Security of the supply chain: the audit of the dependencies, the pipelines, the repository settings. |
| [`tool.md`](tool.md) | `ri3-tool`: set up `ri3` (default config, i3 and sway import, session), back up, compare and restore the desktop config with git, GitHub and GitLab; `doctor`; shell completion. |

A topic that grows past a few screens moves into its own file here, and
this table gets a line for it.

Features marked **(later)** are planned but not part of the first
steps. Their spec is kept so the design does not block them, but no
work on them starts until the core, the window manager and the
built-in UIs work. Their key bindings, crates and settings pages are
reserved, not built.

## Terms

| Term | Meaning |
|------|---------|
| Output | A monitor. |
| Workspace | A numbered tree of containers, `1` to `10`. One workspace is visible per output. |
| Container | A node of the tree: either a window or a split that holds other containers. |
| Layout | How a split places its children: horizontal, vertical, tabbed or stacked. |
| Command | A named action with arguments, such as `focus left` or `workspace 3`. |

## Open questions

None at the moment. Compositor library (Smithay), config format (TOML)
and UIs as separate clients were decided in
[RFC 0001](../rfcs/0001-first-implementation.md).
