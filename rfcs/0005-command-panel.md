# Command panel

- RFC: 0005
- Status: done
- Spec: [command panel](../spec/panels.md#command-panel),
  [commands](../spec/architecture.md#commands),
  [IPC](../spec/architecture.md#ipc),
  [keybindings](../spec/keybindings.md),
  [theme](../spec/theme.md) (panel colours)

## Summary

Build the command panel: every `ri3` command in a list, with its
description and key binding, filtered as you type, recently run ones
first. `Enter` runs the selected command; a command that takes arguments
asks for them in the panel, offering the choices it knows. It is a
panel of `ri3-status`, like the quick panels, built on the list from
RFC 0004. A new `command-panel` command opens and closes it, bound to
`Mod+Shift+p` by default.

## Motivation

Every action in `ri3` is a command, but today a user reaches one only
through a key binding they know or `ri3msg`. The panel makes all of
them findable from the keyboard, shows the bindings so they can be
learned, and opens the quick panels without the mouse. The command
registry already holds a name and description for each command for this
purpose, and the runner left a list widget ready for it.

## Scope

In:

- The panel in `ri3-status`, opened by a `ui` event as the quick panels
  are. The runner's list drawing moves into `ri3-ui`, so the runner and
  the panel draw the same list.
- A structured argument description in the registry (`CommandInfo`),
  replacing today's `args` text.
- Command `command-panel`, default binding `Mod+Shift+p`; IPC request
  `get_bindings`.
- Recently run commands, and the errors `ri3` replies with.

Out, for later RFCs:

- The theme panel, and `theme-panel`, `settings` and `agent-panel`,
  which do not exist yet; they appear once they join the registry.
- Commands that a panel shows as a list of its own, such as windows to
  focus.

## Guide-level explanation

`Mod+Shift+p` opens the panel at the top of the screen, like the runner:

```
┌────────────────────────────────────────────────────────┐
│ wor▏                                                   │
├────────────────────────────────────────────────────────┤
│ workspace          Switch to a workspace.              │ ← selected
│ move container to workspace  Move the focused …        │
│ move workspace to output     Move the current …        │
└────────────────────────────────────────────────────────┘
```

`Enter` on `workspace` asks for its argument; the command stays in
front of the query, and the key bound to each choice is shown on the
right:

```
┌────────────────────────────────────────────────────────┐
│ workspace › ▏                                          │
├────────────────────────────────────────────────────────┤
│ 1                                             Super+1  │
│ 2                                             Super+2  │
│ …                                                      │
│ back-and-forth                                         │
└────────────────────────────────────────────────────────┘
```

`Enter` on `2` runs `workspace 2` and closes the panel. Typing `wifi`
and `Enter` closes the panel and opens the Wi-Fi panel. A command that
fails, such as `exec` of a program that is not there, leaves the panel
open with `ri3`'s error in red.

## Reference-level explanation

**Opening and closing**

- `command-panel` is a new `UiAction`: `ri3` passes it to `ri3-status`
  as a `ui` event with the focused output, as `wifi-panel`, and fails
  with `no ri3-status is running` without one. `ri3-status` opens the
  panel on that output, or closes it when it is open. Description in the
  registry: "Open or close the command panel." Default binding
  `Mod+Shift+p`. It works with `[bar] enabled = false`, as the quick
  panels do.
- `ri3-status` shows one panel at a time: opening the command panel
  closes an open quick panel, and `wifi-panel` or `sound-panel` closes
  the command panel.
- Its own layer surface, namespace `ri3-commands`, since it is placed
  like the runner and not under a bar block: place, size, font, colours
  and closing (`Escape`, losing the keyboard) as the runner's. Opening
  the runner takes the keyboard, so the command panel closes.
- The bindings and modes are read with `get_bindings` each time it
  opens, so a reloaded config shows at once; recent lines are read from
  the history file then too.

**Rows**

- With an empty query: recently run command lines first (see below),
  then every registry entry in registry order.
- A row shows the command, then in `text-muted` its description, cut
  with "…", and on the right the key bound to it in the current mode.
- Typing filters as the runner does: every word must match the name
  (weight 2) or the description (weight 1); recent first, then by score.

**Arguments**

`CommandInfo.args` becomes a list of steps, each one of:

| Step | Choices offered | Example |
|------|-----------------|---------|
| `Words(&[…])` | the words, in order | `left`, `right`, `up`, `down` |
| `Workspace` | `1` to `10`, then `next`, `prev`, `back-and-forth` | `workspace` |
| `Mode` | `default`, then the config's modes | `mode` |
| `Text("program")` | none: the query is the argument | `exec` |
| `Optional("follow")` | `(no follow)`, then the word | `move container to workspace` |

- `Enter` on a command with steps starts its first step (`Tab` moves
  the selection, as in the runner): the
  command and the words chosen so far stand before the query as
  `name ›`, and the rows are that step's choices, filtered by the query.
- `Enter` on a choice adds it and goes to the next step, or runs the
  line after the last one. In a `Text` step, `Enter` runs the line with
  the query as typed; an empty query does nothing.
- `Backspace` with an empty query goes back one step; from the first
  step, back to the command list with the query it had.
- A choice row shows the key bound to the full line it would complete,
  where the remaining steps have one choice or are `Optional`.
- A unit test runs every combination of choices through
  `command::parse`, so the registry and the parser cannot disagree.

**Running**

- The panel sends the line as a `command` request and reads the reply.
  On success it saves the line to history and exits. On an error it
  stays open on the same step, with the error in `urgent` under the
  query.
- Lines that open another surface (`runner`, `wifi-panel`,
  `sound-panel`, and `command-panel` itself) are sent after the panel's
  surface is gone, so the new surface gets the keyboard; their errors
  are logged. `Command::opens_panel` says which they are. A panel
  command comes back to `ri3-status` as a `ui` event and opens that
  panel in its usual place.
- Commands act on what was focused before the panel opened: the panel
  takes the keyboard but not the tree's focus.
- A query that matches no command offers `Run "<query>"`, which sends
  the query as typed, chains with `;` included.

**History**

- `$XDG_STATE_HOME/ri3/command-history`, one command line per line, at
  most 20, most recent first; written as the runner writes its own. A
  line that no longer parses is dropped on reading.

**Key bindings: `get_bindings`**

- Reply: `{"mode": "default", "modes": ["default", "resize"],
  "bindings": [{"keys": "Super+1", "command": "workspace 1"}]}`, with
  the bindings of the current mode and `Mod` written as the modifier it
  stands for.
- A row's key is found by parsing both its line and each binding's
  command and comparing them shown again (`Command`'s `Display`), so
  spacing and aliases do not matter. A binding to a chain matches no
  row. When several keys run the same line, the first is shown.

## Testing

- **`ri3-core`:** `command-panel`, its default binding, `get_bindings`
  (modes, `Mod` replaced), the registry's argument steps and the parse
  test above.
- **`ri3-status` unit tests:** a pure command list without a window:
  keys in, rows and the line to run out; steps forward and back; `Text`
  and `Optional` steps; the binding shown on a row; history. The panel
  state machine: the command panel and a quick panel replace each
  other.
- **Smoke tests:** headless `ri3` with `ri3-status`: `ri3msg
  command-panel` maps a surface that takes the keyboard (`layer_focus`
  is `ri3-commands`); again removes it; `wifi-panel` while it is open
  replaces it; `runner` while it is open moves the keyboard to
  `ri3-runner` and the command panel closes.
- **Manual:** in `ri3 --nested`: run `workspace 2`, `focus left`,
  `exec` of a missing program (error shown), `wifi-panel` (keyboard
  moves to the Wi-Fi panel), `kill` acts on the window focused before.

## Implementation plan

1. **Command, registry and IPC**
   - Status: done
   - Files: `ri3-core/src/command.rs`, `ri3-core/src/config/`,
     `ri3-core/src/ipc/`, `ri3-wm/src/ipc.rs`
   - Result: `command-panel` reaches `ri3-status` as a `ui` event;
     `Mod+Shift+p`; structured `args`; `get_bindings`.
     Built with two changes: whether a line opens a panel is
     `Command::opens_panel`, not a registry field, so it also holds for
     recent lines and raw queries; the registry's `fullscreen` entry is
     `fullscreen toggle`, as it takes no other argument.
   - Tests: core unit tests, the parse test of every choice.
2. **Shared list drawing**
   - Status: done
   - Files: `ri3-ui/src/list_view.rs`, `ri3-ui/src/history.rs` (from
     `ri3-run`), `ri3-ui/src/list.rs`, `ri3-run/src/app.rs`
   - Result: the query field, error row, separator and rows are drawn
     by `ri3-ui`; the runner looks and behaves as before. Rows can show
     a key on the right. The list now prefers a match at the start of a
     field (nucleo's `prefer_prefix`), so `workspace` finds `workspace`
     before `move container to workspace`; this helps the runner too.
   - Tests: existing unit and smoke tests; the runner by hand.
3. **Command list**
   - Status: done
   - Files: `ri3-status/src/panels/commands.rs`
   - Result: rows, steps, bindings and history, without a window.
   - Tests: unit tests.
4. **Panel window**
   - Status: done
   - Files: `ri3-status/src/app.rs`, `ri3-status/src/panels/mod.rs`
   - Result: the panel as above, replacing and replaced by the quick
     panels. A keyboard leave from a surface already removed no longer
     closes the panel that replaced it. The guide moves into
     `readme.md`, the behaviour into `spec/panels.md`.
   - Tests: smoke tests; manual.

## Open questions

Answered when the RFC was built, with its proposals for 2 to 4:

1. The panel is part of `ri3-status`, like the quick panels, not a mode
   of `ri3-run`: it is always running, so the panel opens without
   starting a process, and it already has the font, theme and an IPC
   connection. The runner's list drawing moves into `ri3-ui` for it.
2. Arguments are asked for in steps, not listed as full lines (which
   would be over 60 rows).
3. A query matching nothing offers `Run "<query>"`, a raw `ri3` command
   line.
4. `Mod+Shift+p` is the default binding.
