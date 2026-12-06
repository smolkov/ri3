# Command panel

- RFC: 0005
- Status: draft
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
second mode of `ri3-run`, built on the list from RFC 0004. A new
`command-panel` command opens and closes it, bound to `Mod+Shift+p` by
default.

## Motivation

Every action in `ri3` is a command, but today a user reaches one only
through a key binding they know or `ri3msg`. The panel makes all of
them findable from the keyboard, shows the bindings so they can be
learned, and opens the quick panels without the mouse. The command
registry already holds a name and description for each command for this
purpose, and the runner left a list widget ready for it.

## Scope

In:

- `ri3-run --commands`: the panel, in the runner's process and window
  code.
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

- `command-panel` starts `ri3-run --commands` as `runner` starts
  `ri3-run`, with its own process slot: while it runs, `command-panel`
  stops it. Description in the registry: "Open or close the command
  panel." Default binding `Mod+Shift+p`.
- Layer surface namespace `ri3-commands`; place, size, font, colours
  and closing (`Escape`, losing the keyboard, `ri3` gone) as the
  runner's. Opening the runner or a quick panel from elsewhere takes the
  keyboard, so the command panel closes.

**Rows**

- With an empty query: recently run command lines first (see below),
  then every registry entry in registry order.
- A row shows the command, then in `text-muted` its description, cut
  with "…", and on the right the key bound to it in the current mode.
- Typing filters as the runner does: every word must match the name
  (weight 2) or the description (weight 1); recent first, then by score.

**Arguments** **(proposal)**

`CommandInfo.args` becomes a list of steps, each one of:

| Step | Choices offered | Example |
|------|-----------------|---------|
| `Words(&[…])` | the words, in order | `left`, `right`, `up`, `down` |
| `Workspace` | `1` to `10`, then `next`, `prev`, `back-and-forth` | `workspace` |
| `Mode` | `default`, then the config's modes | `mode` |
| `Text("program")` | none: the query is the argument | `exec` |
| `Optional("follow")` | `(none)`, then the word | `move container to workspace` |

- `Enter` or `Tab` on a command with steps starts its first step: the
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
  `sound-panel`, and `command-panel` itself) are run after the panel's
  surface is gone, so the new surface gets the keyboard; their errors
  are logged. The registry marks them with `opens_panel: true`.
- Commands act on what was focused before the panel opened: the panel
  takes the keyboard but not the tree's focus.
- A query that matches no command offers `Run "<query>"`, which sends
  the query as typed, chains with `;` included. **(proposal)**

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
- **`ri3-run` unit tests:** a pure command list without a window: keys
  in, rows and the line to run out; steps forward and back; `Text` and
  `Optional` steps; the binding shown on a row; history.
- **Smoke tests:** headless `ri3`: `ri3msg command-panel` maps a surface
  that takes the keyboard (`layer_focus` is `ri3-commands`); again
  removes it; `runner` while it is open moves the keyboard to
  `ri3-runner` and the command panel exits.
- **Manual:** in `ri3 --nested`: run `workspace 2`, `focus left`,
  `exec` of a missing program (error shown), `wifi-panel` (keyboard
  moves to the Wi-Fi panel), `kill` acts on the window focused before.

## Implementation plan

1. **Command, registry and IPC**
   - Status: todo
   - Files: `ri3-core/src/command.rs`, `ri3-core/src/config/`,
     `ri3-core/src/ipc/`, `ri3-wm/src/runner.rs`, `ri3-wm/src/ipc.rs`
   - Result: `command-panel` starts and stops `ri3-run --commands`
     (the runner's toggle, one slot per mode); `Mod+Shift+p`;
     structured `args` and `opens_panel`; `get_bindings`.
   - Tests: core unit tests, the parse test of every choice.
2. **Command list**
   - Status: todo
   - Files: `ri3-run/src/commands.rs`, history generalized in
     `ri3-run/src/history.rs`
   - Result: rows, steps, bindings and history, without a window.
   - Tests: unit tests.
3. **Panel window**
   - Status: todo
   - Files: `ri3-run/src/app.rs`, `ri3-run/src/main.rs`
   - Result: the panel as above. The window code serves both modes;
     the guide moves into `readme.md`, the behaviour into
     `spec/panels.md`.
   - Tests: smoke tests; manual.

## Open questions

1. A second mode of `ri3-run`, a new process each time, or part of
   `ri3-status` like the quick panels? Proposal: `ri3-run`, which
   already has the list window and starts in about 25 ms; `ri3-status`
   would need the list window added and makes the bar's process larger.
2. Arguments as steps in the panel (above), or each full line in the
   registry as its own row (`focus left`, `focus right`, …)? Steps keep
   the list short and match the spec; rows are simpler but list over
   60 entries.
3. Should a query matching nothing offer `Run "<query>"` as a raw `ri3`
   command line?
4. Default binding `Mod+Shift+p` as the spec says (`Super+Shift+P`).
