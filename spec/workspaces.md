# Workspaces

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- There are 10 workspaces, numbered `1` to `10`, as in i3's default
  config. A workspace number outside `1`–`10` is an error.
- A workspace can have a name and an icon, shown in its label in the
  bar, such as `2: web`, set in its table `[workspace.<n>]`. Commands
  always use the number; nothing looks a workspace up by its name.
- A workspace exists while it has windows or is visible. The bar shows
  only workspaces that exist, and those marked `persistent`.
- Each output shows one workspace. Switching to a workspace that is
  visible on another output moves focus to that output, and the pointer
  with it ([Mouse warping](window-management.md#mouse-warping)).
- A workspace can be tied to an output in the config (`[workspace.<n>]
  output`, or the short form `[workspace] output`, see
  [Displays](configuration.md#displays)); while that output is
  connected, the workspace is created there, and a newly connected
  output first shows a free workspace tied to it.

## Config

```toml
[workspace]                    # for all workspaces
auto-back-and-forth = true
output = { 9 = "eDP-1" }       # short form of [workspace.<n>] output

[workspace.1]
name       = "term"
icon       = "\uF120"           # a Nerd Font terminal icon
persistent = true              # always on the bar, even when empty

[workspace.2]
name   = "web"
layout = "tabbed"              # starts tabbed instead of side by side

[workspace.9]
name   = "chat"
output = ["HDMI-A-1", "eDP-1"] # the first one connected; best in the host file
label  = "{icon}"              # this one shows its icon only
```

`[workspace]` takes `auto-back-and-forth`, `output`, and a table for
each workspace `1` to `10`. Any other key rejects the config; the i3
habit `names = { … }` gets a hint to use `[workspace.<n>] name`. All keys
of a workspace table are optional:

| Key | Values | Does |
|-----|--------|------|
| `name` | text, one line, at most 32 characters | `{name}` in the label |
| `icon` | text, at most 4 characters | `{icon}` in the label |
| `label` | a [label format](status-bar.md#workspace-labels) | this workspace's label, instead of `[bar.workspaces] label` |
| `output` | an output name or match string, or a list of them | where the workspace opens: the first one connected |
| `layout` | `splith`, `splitv`, `tabbed`, `stacked` | the layout it is created with; default by the output's shape: `splith` when wider than tall |
| `persistent` | bool, default `false` | the bar shows it even when it does not exist |

- **`output`** does what `[workspace] output` does
  ([Displays](configuration.md#displays)), with a list for a fallback
  order. Setting one workspace's output in both places rejects the
  config.
- **`layout`** applies when the workspace is created; `layout …`
  changes it afterwards as usual.
- **Host file:** `[workspace.<n>]` tables merge key by key, the host
  file's winning, so `[workspace.9] output` can live there while the
  name stays in the config. The settings window writes `output` there.
- **`get_workspaces`** gives each workspace's `name` and `icon`, `""`
  when not set. Unlike i3, where the name is the whole `"2: web"`, `ri3`
  keeps number, name and icon apart.
- A persistent workspace does not change the tree: it is shown by the
  bar only, and an empty workspace still goes away when left.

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
