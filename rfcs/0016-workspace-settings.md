# Workspace settings and labels in the bar

- RFC: 0016
- Status: done
- Spec: [`workspaces.md`](../spec/workspaces.md) (names),
  [`status-bar.md`](../spec/status-bar.md) (Layout, Config),
  [`configuration.md`](../spec/configuration.md) (Displays, host file),
  [`settings.md`](../spec/settings.md)

## Summary

Each workspace gets a table of its own, `[workspace.<n>]`, with its
name, icon, label in the bar, output, first layout and whether the bar
always shows it. The bar builds each workspace's label from these by a
format, `[bar.workspaces] label`, that one workspace can override.
Commands keep using numbers.

## Motivation

- The spec promises names (`spec/workspaces.md`: "a name shown next to
  its number in the bar, such as `2: web`"); `spec/status-bar.md` lists
  them as "later". Today the bar shows only `1`, `2`, `3`.
- What belongs to one workspace is spread out or missing: its output is
  a map in `[workspace] output`, its layout follows the output's shape,
  and it has no name. One table per workspace keeps it together, and
  new properties fit in later without new maps.
- Users coming from i3 write `set $ws2 "2: web"` and Nerd Font icons;
  `ri3-tool import` cannot carry them over.

## Scope

In:

- `[workspace.<n>]` for `n` 1 to 10: `name`, `icon`, `label`, `output`,
  `layout`, `persistent`.
- `[bar.workspaces]`: the default `label`, `min-width`.
- `name` and `icon` in IPC `get_workspaces`.
- The bar draws labels; persistent empty workspaces in `text-muted`.
- `ri3-tool import` of i3's named workspaces and `workspace … output`.
- A *Workspaces* part on the Appearance page.

Out:

- Workspaces addressed by name (`workspace web`): commands stay
  numeric, as the spec says.
- Renaming at run time, a program started per workspace, windows that
  float on one workspace only: see open questions.
- Urgent workspaces (no urgency yet), more than 10 workspaces.

## Guide-level explanation

```toml
[workspace]                    # for all workspaces, as before
auto-back-and-forth = true

[workspace.1]
name       = "term"
icon       = ""          # a Nerd Font terminal icon
persistent = true              # always on the bar, even when empty

[workspace.2]
name       = "web"
icon       = ""
layout     = "tabbed"          # starts tabbed instead of side by side
persistent = true

[workspace.9]
name   = "chat"
output = ["HDMI-A-1", "eDP-1"] # the first one connected; best in the host file
label  = "{icon}"              # this one shows its icon only

[bar]
font = "JetBrainsMono Nerd Font 10"

[bar.workspaces]
label     = "{num} {icon} {name}"   # default "{num}: {name}"
min-width = 28                      # pixels, so the buttons do not jump
```

The bar shows `1 <terminal icon> term`, `2 <browser icon> web`, only the
icon for workspace 9 when it has windows, and `4` for a workspace
without a table. `Mod+2` still runs `workspace 2`;
clicking a label switches to its number.

## Reference-level explanation

**`[workspace.<n>]`.** `n` is `1` to `10`; another key in `[workspace]`
that is not `auto-back-and-forth` or `output` rejects the config, with
a hint for `names = { … }` to use `[workspace.<n>] name`. All keys are
optional:

| Key | Values | Does |
|-----|--------|------|
| `name` | text, one line, at most 32 characters | `{name}` in the label |
| `icon` | text, at most 4 characters | `{icon}` in the label |
| `label` | a label format | this workspace's label, instead of `[bar.workspaces] label` |
| `output` | an output name or match string, or a list of them | where the workspace opens: the first one connected |
| `layout` | `splith`, `splitv`, `tabbed`, `stacked` | the layout it starts with; default by the output's shape, as now |
| `persistent` | bool, default `false` | the bar shows it even when it does not exist |

- **`output`** does what `[workspace] output` does today
  ([Displays](../spec/configuration.md#displays)), with a list for a
  fallback order. `[workspace] output` stays as a short form; setting
  one workspace's output in both places rejects the config.
- **`layout`** applies when the workspace is created; `layout …`
  changes it afterwards as usual.
- **Host file:** `[workspace.<n>]` tables merge key by key, the host
  file's winning, so `[workspace.9] output` can live there while the
  name stays in the config.
- Names and icons are labels only; nothing looks a workspace up by
  them.
- Built on a `toml::Table` for `[workspace]`, because the number keys
  and the shared keys share one table; every error keeps its line.

**Labels.**

- **Format:** text with `{num}`, `{name}` and `{icon}`; `{{` and `}}` are
  braces. Any other `{…}`, or a format with none of the three, rejects
  the config.
- An empty placeholder is left out with the spaces and the `:` that
  join it to the rest, so `"{num}: {name}"` gives `4` for a workspace
  without a name, and the label is never empty: without anything else
  it is `{num}`.
- **`[bar.workspaces]`:** `label` (default `"{num}: {name}"`) and
  `min-width` (pixels, 0 to 200, default 0; the label is centred, long
  labels are not cut).
- **Persistent workspaces** are shown on the bar of their output (by
  `output`, else the focused output's bar) when they do not exist, in
  `surface` with `text-muted` text, ordered by number with the others.
  Clicking one creates it, as `workspace N` does. The tree does not
  change: an empty workspace still goes away when left.
- **Font:** the bar's. A glyph the font lacks shows as its fallback
  box; `ri3` ships no icon fonts.

**IPC.** `get_workspaces` adds `"name"` and `"icon"` (`""` when not set)
to each workspace. `get_bar_config` gives the bar the formats and the
persistent workspaces (`workspaces: {label, min-width, each: {"9":
{label, persistent, output}}}`). A `reload` that changes them sends the
`bar` event, so bars redraw. In i3 `name` is the whole `"2: web"`;
`ri3` keeps number, name and icon apart.

**Settings window.** The Appearance page gets a part
*Workspaces*: one row per number with fields for name and icon, a
*Persistent* switch and a layout drop-down, and above them the label
format as a drop-down (`1: web`, `1 <icon> web`, `1 web`, `web`, `1`). Output stays on
the Display page. Empty fields remove the key.

**Import.** `ri3-tool import` reads i3 variables holding a workspace
(`set $ws2 "2: web"`), `workspace "2: web"` commands and
`workspace $ws2 output HDMI-A-1`. A name starting with a number 1 to
10, then `:` or a space, becomes `[workspace.2] name = "web"` and the
binding `workspace 2`; a leading icon character becomes `icon`. A name
without such a number is reported and dropped, as today.

**Never crash.** Label formatting works on `char`s without indexing;
numbers out of range are config errors, never indexes.

## Testing

- Config: every key, its errors with their line, `names = {…}` with its
  hint, both `output` forms at once, host file merging key by key.
- Tree: `layout` on creation; `output` lists falling back in order.
- Model (`ri3-status`): labels for each format with and without name
  and icon; persistent workspaces merged in order and per output.
- IPC: `name` and `icon` in `get_workspaces`; `get_bar_config`.
- Headless: a config with workspace tables; `get_workspaces` shows them
  and workspace 2 starts tabbed.
- Import: `set $ws1 "1: term"` with `bindsym $mod+1 workspace $ws1`.
- Manual: icons from a Nerd Font in the bar.

## Implementation plan

1. **Workspace tables**
   - Status: done
   - Files: `ri3-core` `config/mod.rs`, `config/outputs.rs`, `tree`
     options and creation, `ipc/mod.rs`; `ri3-wm` reload;
     `spec/workspaces.md`, `spec/configuration.md`
   - Result: `[workspace.<n>]` loads; `output` and `layout` act;
     `get_workspaces` has `name` and `icon`
   - Tests: config, tree, IPC, headless
2. **Labels in the bar**
   - Status: done
   - Files: `ri3-core` `config/bar.rs`; `ri3-status` `model.rs`,
     `app.rs`; `spec/status-bar.md`, `readme.md`
   - Result: `[bar.workspaces]`, per-workspace `label`, persistent
     workspaces, `min-width`
   - Tests: config, model
3. **Import and settings**
   - Status: done
   - Files: `ri3-tool` `import/`; `ri3-settings` Appearance page;
     `spec/settings.md`, `todo.md`
   - Result: i3 named workspaces import; the Workspaces part
   - Tests: import mapping; the page writes the tables

## Open questions

Decided when it was built:

- Label default: `"{num}: {name}"`, as i3 shows it; the settings
  window offers `"{num} {icon} {name}"` too.
- More properties (`exec`, `floating`, `hide-edge-borders` per
  workspace) and a `rename workspace` command: later, in an RFC of
  their own (`todo.md`).
- `[workspace] output` stays a short form, not marked as old;
  `ri3-tool import` still writes it, and the settings window writes
  `output` keys to the host file either way.
- The settings part is in this RFC.
- A leading icon character, on import, is one that is no letter, digit
  or ASCII sign, such as a Nerd Font glyph.
