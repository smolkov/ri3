# First implementation

- RFC: 0001
- Status: accepted
- Spec: [architecture](../spec/architecture.md),
  [window management](../spec/window-management.md),
  [workspaces](../spec/workspaces.md),
  [keybindings](../spec/keybindings.md),
  [configuration](../spec/configuration.md) (Keys, Startup),
  [IPC](../spec/architecture.md#ipc)

## Summary

Build the smallest `ri3` that can be used as a daily tiling Wayland
compositor. It covers the tree, commands, workspaces, key bindings, a
TOML config, IPC with `ri3msg`, and running nested in another session
and from a TTY. The built-in UIs are not part of it; an external bar
such as `waybar` and an external launcher work through layer-shell.

## Motivation

The spec describes a full desktop, but nothing runs yet. Every UI, the
theme and the settings depend on a working core, tree and IPC. Building
those first, and using them daily, tests the design before the UIs are
built on top of it.

## Scope

In:

- A Cargo workspace with `ri3-core` and `ri3-wm`.
- Tree, layouts (horizontal, vertical, tabbed, stacked), focus, move,
  floating and fullscreen.
- The 10 workspaces and their commands and default keys.
- Commands and the command parser.
- Config: `[keys]`, `[keyboard]`, `[[startup]]` (only `command` and
  `workspace`), `focus.wrap`, and `workspace.auto-back-and-forth`.
- IPC socket, events, and the `ri3msg` tool.
- Wayland: `xdg-shell`, `xdg-decoration` (server side), and
  `wlr-layer-shell`.
- Backends: nested (winit) for development, then DRM/KMS with libinput
  and libseat from a TTY.
- Several outputs, placed left to right, each at its preferred mode.
- Borders and title bars in the colours of the built-in `ri3-dark`
  theme.

Out, for later RFCs:

- All built-in UIs: bar, runner, panels, lock screen, settings, sound,
  Wi-Fi, Bluetooth.
- Theme files and theme commands; display config (`[output.*]`);
  window rules; Xwayland; `ext-session-lock`.
- The [agent](../spec/agent.md), which is marked **(later)**.

## Decisions

These close open questions in the [spec readme](../spec/readme.md);
the spec no longer marks them **(proposal)**.

- **Compositor library:** Smithay.
- **Config format:** TOML.
- **UIs:** separate Wayland clients. This RFC builds none of them, but
  layer-shell support is what they will need.

## Guide-level explanation

```sh
cargo run -p ri3-wm -- --nested   # opens a window in the current session
ri3                               # from a TTY: takes over the screen
ri3msg workspace 3                # runs a command, prints {"ok":true}
ri3msg -t get_tree                # prints the tree as JSON
```

An empty config gives a working session:

- `Super+Return` opens `foot`.
- `Super+h/j/k/l` move focus; `Super+Shift+h/j/k/l` move windows.
- `Super+1`…`Super+0` switch workspace.
- `Super+Shift+e` exits.

## Reference-level explanation

Behaviour is in the spec files listed above. This section covers only
what this RFC adds or decides.

- **Crates:**
  - `ri3-core` holds the tree, commands, config and IPC message types.
    It has no Wayland dependency, so it is tested without a display.
  - `ri3-wm` builds the `ri3` binary (compositor) and the `ri3msg`
    binary.
- **Tree:** an arena of nodes with stable ids, shown in IPC as
  numbers. Layout turns the tree and the output sizes into one
  rectangle per window. This is a pure function, tested with plain
  numbers.
- **Command flow:** parsing turns text into a typed `Command`. Running
  it against the tree returns a list of effects (configure a window,
  focus a surface, start a process). The compositor applies the
  effects. A failed command returns an error and leaves the tree
  unchanged.
- **Defaults** beyond the spec **(proposal)**:
  - `Super+Return` → `exec foot`
  - `Super+Shift+q` → `kill`
  - `Super+Shift+e` → `exit`
  - `Super+Shift+c` → `reload`
  - `Super+f` → `fullscreen toggle`
  - `Super+Shift+space` → `floating toggle`
  - `Super+s` / `Super+w` / `Super+e` → `layout stacked` /
    `layout tabbed` / `layout toggle split`
- **IPC:**
  - One JSON message per line over the socket.
  - Requests: `command`, `get_tree`, `get_workspaces`, `get_outputs`,
    `subscribe`.
  - `ri3msg` exits with status 1 when a command fails.
  - Events: `window` (`new`, `close`, `focus`, `title`), `workspace`
    (`focus`), `mode`, `reload`. The message formats are documented in
    `ri3-core/src/ipc/mod.rs`.
  - A nested ri3 inside ri3 finds the socket taken and uses
    `ipc-<pid>.sock`; its children get that path in `RI3_SOCK`.
- **Title bars** in tabbed and stacked layouts show the window title in
  one font, drawn with `cosmic-text`. All colours come from one
  `Theme` value with the `ri3-dark` palette, so theme files can be
  added later without changing the drawing code.
- **Logging:** to stderr, and to `$XDG_STATE_HOME/ri3/ri3.log` when
  started from a TTY. `RI3_LOG=debug` raises the log level.

## Dependencies

- `smithay` 0.7: the compositor library (Wayland protocols, DRM,
  libinput, libseat, renderers). Its `calloop` event loop and xkbcommon
  bindings come with it.
- `serde`, `toml`, `serde_json`: config and IPC.
- `tracing`, `tracing-subscriber`: logs.
- `cosmic-text`: title bar text.

## Testing

- **`ri3-core` unit tests:** tree operations, layout rectangles,
  focus and move by direction, workspace rules, the command parser,
  and config parsing with the line number in errors.
- **IPC integration tests:** an IPC server over a `ri3-core` state with
  no compositor; tests send requests and check replies and events.
- **Smoke test:** start `ri3` with a headless backend and pixman
  rendering, open a window from a small test client, and check the
  tree through IPC **(proposal)**.
- **Manual checklist** for each backend step: open, focus, move, close
  windows; switch workspaces; run `waybar`; run `reload`; `exit`.

## Implementation plan

1. **Workspace skeleton**
   - Status: done
   - Files: `Cargo.toml`, `crates/ri3-core/`, `crates/ri3-wm/`; remove `src/`
   - Result: `cargo build` and `cargo test` pass on an empty workspace.
   - Tests: CI runs build, test, clippy and fmt.
2. **Tree and layout**
   - Status: done
   - Files: `ri3-core/src/tree/`
   - Result: outputs, workspaces, splits in four layouts, floating,
     fullscreen, focus; layout rectangles.
   - Tests: unit tests for every tree operation and layout.
3. **Commands**
   - Status: done
   - Files: `ri3-core/src/command/`
   - Result: parser and executor for focus, move, workspace, layout,
     split, floating, fullscreen, kill, exec, reload and exit.
   - Tests: parsing, errors, and effects on the tree.
4. **Config**
   - Status: done
   - Files: `ri3-core/src/config/`
   - Result: the config parts in scope load with their defaults;
     errors carry the line number and reason.
   - Tests: an empty file, every key, invalid files.
5. **Nested compositor**
   - Status: done
   - Files: `ri3-wm/src/`
   - Result: `ri3 --nested` shows `xdg-shell` windows tiled with
     borders; bindings run commands; workspaces work.
   - Tests: manual checklist. The headless smoke test moved to step 6,
     because it needs IPC to read the tree.
6. **IPC and `ri3msg`**
   - Status: done
   - Files: `ri3-core/src/ipc/`, `ri3-wm/src/ipc.rs`, `ri3-wm/src/bin/ri3msg.rs`,
     `ri3-wm/src/headless.rs`
   - Result: commands, state queries and events over the socket.
     `ri3 --headless` runs with one virtual output and no drawing.
   - Tests: IPC integration tests; headless smoke test (opens a `foot`
     window when `foot` is installed; no pixman, as nothing is drawn).
7. **Layer-shell and decorations**
   - Status: done
   - Files: `ri3-wm/src/layers.rs`, `ri3-wm/src/handlers.rs`,
     `ri3-core/src/tree/`
   - Result: `waybar` and `fuzzel` work; windows draw no title bar of
     their own. Panels shrink the area for tiled windows; fullscreen
     windows still cover the output and hide the top layer. Exclusive
     keyboard layers (launchers) take the keyboard; on-demand ones take
     it when clicked.
   - Tests: smoke test with a test client's window and 30 pixel panel;
     manual check with `foot` (server-side decorations) and `swaybg`.
8. **Tabbed and stacked title bars**
   - Status: done
   - Files: `ri3-wm/src/render/`
   - Result: title bars with window titles in the `ri3-dark` colours,
     in the system sans-serif font, cut with "…" when too long.
   - Tests: layout of title bars in unit tests; text drawing in a unit
     test; manual check of the drawn bars.
9. **TTY backend**
   - Status: done
   - Files: `ri3-wm/src/backend/`, `ri3-wm/src/render/cursor.rs`
   - Result: `ri3` runs from a TTY with DRM/KMS, libinput and libseat;
     outputs can be plugged in and out; VT switching works
     (`Ctrl+Alt+F1`…`F12`). Only the primary GPU drives screens; they
     are named like `eDP-1` and placed left to right in name order.
     ri3 draws the pointer: the client's cursor surface or a built-in
     arrow.
   - Tests: arrow bitmap in a unit test; a start inside another session
     fails with a hint to use `--nested`; manual checklist on real
     hardware (not run yet).
10. **Startup and reload**
    - Status: done
    - Files: `ri3-wm/src/startup.rs`, `ri3-core/src/startup.rs`
    - Result: `[[startup]]` programs start, with `workspace` placement;
      `reload` applies a changed config or keeps the old one.
      A program's first window is matched by process: the window's
      client or one of its ancestors in `/proc` is the started program.
    - Tests: config reload tests in `ri3-core`; placement tests; manual
      check with `foot`.

## Open questions

Answered when the RFC was accepted:

- `Super+Return` runs `foot`. Changing the terminal is a key binding.
- `ext-session-lock` and Xwayland stay out of this RFC.
