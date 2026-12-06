# Status bar

- RFC: 0002
- Status: accepted
- Spec: [status bar](../spec/status-bar.md),
  [theme](../spec/theme.md) (status bar colours),
  [architecture](../spec/architecture.md#ui-toolkit) (UI toolkit),
  [workspaces](../spec/workspaces.md), [IPC](../spec/architecture.md#ipc)

## Summary

Build `ri3-status`, the built-in status bar: one bar per output with
the workspaces, the binding mode, the focused window's title and three
kinds of blocks (clock, battery, command). `ri3` starts it, restarts it
when it crashes, and stops it when the config turns it off. It is the
first built-in UI, so it also brings the shared UI crate `ri3-ui` with
the iced theme.

## Motivation

RFC 0001 gives a working compositor, but the user has to install and
configure `waybar` to see workspaces or the time. The bar is the UI
used most, and the quick panels, the runner and the settings all build
on the iced setup, the theme crate and the IPC use it brings.

## Scope

In:

- Crates `ri3-ui` (iced theme from `ri3_core::theme`, shared widgets)
  and `ri3-status` (the bar binary).
- One bar per output, at the top or bottom; it follows outputs being
  plugged in and out.
- Workspaces: shown, focused one highlighted, clickable; scrolling
  switches to the next or previous one.
- The binding mode, when it is not `default`.
- The focused window's title.
- The bar's font: family and size.
- Blocks: `clock`, `battery`, `command`.
- `[bar]` config, applied on `reload`.
- `ri3` starts, restarts and stops the bar.
- IPC: `get_bar_config` request; `output` and `bar` events; workspace
  `init`, `empty` and `move` events.

Out, for later RFCs:

- Volume, network and Bluetooth blocks, and their quick panels: they
  come with the sound, Wi-Fi and Bluetooth RFCs.
- Workspace names (`2: web`), urgent workspaces (needs urgency hints),
  and the tray (StatusNotifierItem).
- Theme files and `[theme.bar]` overrides: the bar uses the built-in
  `ri3-dark` palette, as the borders do.
- Notices in the bar (startup errors, `restart` give-ups).

## Guide-level explanation

With no `[bar]` section, a bar is shown at the top of every output:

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
type   = "command"
command = "curl -s 'wttr.in/?format=%t'"
interval = 600              # seconds
on-click = "xdg-open https://wttr.in"

[[bar.blocks]]
type = "battery"

[[bar.blocks]]
type   = "clock"
format = "%a %d %b %H:%M"
```

- Click a workspace to switch to it; scroll over the workspaces to go
  to the next or previous one.
- Blocks are shown right-aligned, in the order listed.
- `ri3msg reload` applies a changed `[bar]` at once; `enabled = false`
  closes the bars.

## Reference-level explanation

- **Layout of a bar**, left to right: workspaces, mode, title (fills the
  rest, cut with "…"), blocks. Each bar shows the workspaces of its own
  output only, in number order.
- **Colours** (`spec/theme.md`): bar `background`; workspace buttons
  `surface` with `text`, focused one `accent` with `background` text;
  the mode in `warning`; blocks in `text`, warning state `warning`,
  critical state `urgent`.
- **Surface:** a layer-shell surface on the `top` layer, anchored to
  the top or bottom edge and both sides, exclusive zone = `height`.
  Keyboard interactivity `none`. Fullscreen windows hide it (RFC 0001).
- **Config `[bar]`:**
  - `enabled` (bool, default `true`), `position` (`top` | `bottom`,
    default `top`), `height` (16–64, default 26).
  - `font` (string, default `sans 10`): a font family and a size in
    points, separated by the last space, as in `[theme] font`
    ([theme](../spec/theme.md)). `sans`, `serif` and `monospace` are
    the system's default fonts of that kind; any other family, such as
    `JetBrains Mono`, is looked up by name among the installed fonts.
    A family that is not installed falls back to `sans` with a warning
    in the log. The size must be 6–32;
    otherwise it is an error with its line. One font is used for
    everything in the bar. Text is centred vertically; if the font's
    line height is taller than `height`, loading warns and the text is
    clipped. When `[theme] font` is built, it becomes the default.
  - `command` (string, default `ri3-status`): the bar program. It is
    looked up next to the `ri3` binary first, then in `PATH`.
  - `blocks` (array). Default: `battery`, then `clock`.
  - Unknown keys and block types are errors with their line.
- **Blocks:**
  - `clock`: `format` is strftime (default `%a %d %b %H:%M`), local
    time; updated at each minute start, or each second if `format`
    has seconds.
  - `battery`: reads `/sys/class/power_supply/BAT*/` (`capacity`,
    `status`), every 30 s; several batteries are averaged. Text
    `BAT 87%`, with `+` while charging. Warning at ≤ 20 %, critical at
    ≤ 10 %, both only while discharging. Hidden when there is no
    battery.
  - `command`: `command` (required) runs through `sh -c` every
    `interval` seconds (default 5, minimum 1); the first line of stdout
    is the text, empty hides the block. Exit status 33 means warning,
    34 critical, other non-zero shows `error` in critical and logs
    stderr. A run still going when the next is due is not started
    again. `on-click` (optional) runs through `sh -c` on left click.
- **IPC** (formats documented in `ri3-core/src/ipc/mod.rs`):
  - `get_bar_config` replies with `[bar]` as JSON.
  - `output` event (`added`, `removed`) when an output is plugged in
    or out, with its name and rect.
  - `bar` event after a `reload` that changed `[bar]`.
  - `workspace` events also have `init` (a workspace now exists),
    `empty` (it is gone) and `move` (to another output), so the bar
    sees workspaces that appear without a focus change, such as after
    `move container to workspace 4`.
  - The bar subscribes to `window`, `workspace`, `mode`, `output` and
    `bar`. On any workspace or window event it reads `get_workspaces`
    again, so it never keeps its own copy of the tree.
- **Outputs:** the bar matches its surfaces to `ri3` outputs by the
  `wl_output` name, which is the name in IPC. One iced window per
  output.
- **Lifecycle** in `ri3`:
  - Started after the backend has outputs, before `[[startup]]`, with
    the same environment as startup programs.
  - If it exits, it is started again after 1, 2, 4 … up to 60 s; after
    5 exits in a minute `ri3` gives up and logs it.
  - On `reload`: `enabled` turned off stops it (SIGTERM); turned on
    starts it; a changed `command` restarts it. Other changes are sent
    as the `bar` event and applied by the running bar.
  - On `exit` the bar is stopped with the session.
- **Lost IPC:** if the socket closes, the bar exits with status 1, so
  `ri3` restarts it (or it ends with the session).

## Dependencies

- `iced` 0.14 and `iced_layershell` 0.19 (built on iced 0.14): the UI
  toolkit chosen in the spec. iced uses only its software renderer
  (`tiny-skia`): a bar is small, and needs no GPU, so it also runs
  under headless `ri3`. `iced_layershell` needs `wp_viewporter`, which
  `ri3` now offers.
- `chrono`: local time and strftime for the clock.

## Testing

- **`ri3-core` unit tests:** `[bar]` parsing, defaults and errors with
  line numbers; `get_bar_config`; `output` and `bar` events.
- **`ri3-status` unit tests:** the bar model is a pure function from IPC
  replies to what each bar shows (workspaces per output, mode, title);
  clicks and scrolls to commands; `font` parsing (family with spaces,
  size limits, missing size); battery files to text and state;
  command exit status to block state; clock update times.
- **Smoke test:** headless `ri3` starts `ri3-status` with iced's
  software renderer; `get_outputs` shows the usable area shrunk by the
  bar height; `reload` with `enabled = false` restores it.
  A manual check that a changed `font` is applied on `reload`.
- **Manual checklist:** bar on two outputs, unplug one; clicks and
  scroll; a crash (`pkill ri3-status`) restarts it; reload changes
  position.

## Implementation plan

1. **Bar config and IPC**
   - Status: done
   - Files: `ri3-core/src/config/`, `ri3-core/src/ipc/`, `ri3-wm/src/ipc.rs`
   - Result: `[bar]` loads; `get_bar_config`, `output`, `bar` and the
     new `workspace` events work; `ri3msg -t get_bar_config`.
   - Tests: config and IPC unit tests.
2. **UI crate and bar skeleton**
   - Status: done
   - Files: `crates/ri3-ui/`, `crates/ri3-status/`, `ri3-wm/src/state.rs`
     (viewporter)
   - Result: `ri3-status` shows an empty bar in the theme on each output,
     reserving its height, and follows `[bar]` position and height on
     reload and outputs plugged in and out. `iced_layershell` 0.19 and
     `iced` 0.14 fit together.
   - Tests: `ri3-ui` unit tests; a run under headless `ri3`:
     `get_outputs` shows the usable area 26 pixels shorter at the top,
     then 40 at the bottom after `reload`.
3. **Workspaces, mode and title**
   - Status: done
   - Files: `ri3-status/src/`, `ri3-ui/src/text.rs`
   - Result: the left part of the bar from IPC; clicks and scrolls
     switch workspaces; outputs plugged in and out. Titles are cut with
     "…" by measuring with iced's font system; a missing font family
     falls back to `sans`.
   - Tests: model unit tests; text cutting unit tests; a screenshot of
     the bar in `ri3 --nested`.
4. **Blocks**
   - Status: done
   - Files: `ri3-status/src/blocks/`
   - Result: clock, battery and command blocks, each on its own thread;
     `on-click`; a changed block list restarts them.
   - Tests: block unit tests (update times, sysfs reading, levels, exit
     status); screenshots in `ri3 --nested`.
5. **Bar lifecycle in ri3**
   - Status: todo
   - Files: `ri3-wm/src/bar.rs`
   - Result: `ri3` starts, restarts and stops the bar; `reload` applies
     `[bar]`. The guide moves into `readme.md`.
   - Tests: smoke test; manual checklist.

## Open questions

Answered when the RFC was accepted:

- Workspace names stay out of this RFC.
- Defaults: `height` 26, `font` `sans 10`, blocks battery then clock.
- The restart logic lives in its own module of `ri3-wm`, so
  `[[startup]]` `restart = true` can use it later; this RFC uses it
  only for the bar.
