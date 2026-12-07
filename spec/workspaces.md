# Workspaces

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- There are 10 workspaces, numbered `1` to `10`, as in i3's default
  config. A workspace number outside `1`–`10` is an error.
- A workspace can have a name shown next to its number in the bar, such
  as `2: web`, set in the config. Commands always use the number.
- A workspace exists while it has windows or is visible. The bar shows
  only workspaces that exist.
- Each output shows one workspace. Switching to a workspace that is
  visible on another output moves focus to that output.
- A workspace can be tied to an output in the config (`[workspace]
  output`, see [Displays](configuration.md#displays)); while that
  output is connected, the workspace is created there, and a newly
  connected output first shows a free workspace tied to it.

Commands:

| Command | Does |
|---------|------|
| `workspace <n>` | Switch to workspace `n`. |
| `workspace next` / `workspace prev` | Switch to the next or previous existing workspace on this output. |
| `workspace back-and-forth` | Switch to the workspace that was focused before. |
| `move container to workspace <n>` | Move the focused container to workspace `n`; focus stays on the current workspace. |
| `move container to workspace <n> follow` | Move the focused container and switch to workspace `n` with it. |
| `move container to workspace next` / `prev` | Move the focused container to the next or previous existing workspace on this output. |
| `move workspace to output <dir>` | Move the current workspace to the output in that direction. |

Default key bindings:

| Keys | Command |
|------|---------|
| `Mod+1` … `Mod+9` | `workspace 1` … `workspace 9` |
| `Mod+0` | `workspace 10` |
| `Mod+Shift+1` … `Mod+Shift+9` | `move container to workspace 1` … `9` |
| `Mod+Shift+0` | `move container to workspace 10` |
| `Mod+Ctrl+1` … `Mod+Ctrl+9` | `move container to workspace 1 follow` … `9 follow` |
| `Mod+Ctrl+0` | `move container to workspace 10 follow` |
| `Mod+Tab` | `workspace back-and-forth` |
| `Mod+Ctrl+Right` / `Mod+Ctrl+Left` | `workspace next` / `workspace prev` |
| `Mod+Ctrl+Shift+Right` / `Mod+Ctrl+Shift+Left` | `move container to workspace next` / `prev` |

**What "focused container" means.** The focused container is what has
focus in the tree: usually a single window, but after `focus parent` it
is a split holding several windows. Moving it moves the whole split
with its layout, so a group of windows can be moved in one step, as in
i3.

- The container is placed on the target workspace as a new child of
  that workspace's focused split, like a newly opened window. A
  floating container stays floating and keeps its size; its position
  is kept relative to the output.
- If the target workspace does not exist yet, it is created. If it is
  visible on another output, the container moves to that output.
- Moving a fullscreen container ends fullscreen first.
- Moving to the workspace the container is already on does nothing.
- After a move without `follow`, focus goes to the container that
  takes the moved one's place, as after closing a window.

- Pressing `Mod+<n>` for the workspace already focused does nothing.
  With the config option `workspace.auto-back-and-forth` (off by
  default, like i3's `workspace_auto_back_and_forth`), it switches to
  the previous workspace instead.
- Digits in workspace bindings match the physical number-row key, not
  the symbol it types. So `Mod+1` and `Mod+Shift+1` work on layouts
  where that key types something else, such as `&` on French AZERTY
  or `!` with `Shift`. Other keys match by symbol, as in
  [Keybindings](keybindings.md).
