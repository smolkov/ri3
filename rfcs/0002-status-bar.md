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

Moved into the user documentation: [Status bar](../readme.md#status-bar).

## Reference-level explanation

The behaviour built by this RFC is in the spec:

- [Layout](../spec/status-bar.md#layout): parts, clicks, colours, the
  layer-shell surface.
- [Config](../spec/status-bar.md#config): `[bar]`, `font`, `command`.
- [Blocks](../spec/status-bar.md#blocks): `clock`, `battery`, `command`.
- [Running the bar](../spec/status-bar.md#running-the-bar): start,
  restart, reload, exit.
- [IPC](../spec/architecture.md#ipc): `get_bar_config`, the `output`
  and `bar` events, and workspace `init`, `empty` and `move`. The bar
  would miss a workspace that appears without a focus change (such as
  after `move container to workspace 4`) without them.

Decisions this RFC made:

- The bar draws in software (`tiny-skia`), not with wgpu: it is small,
  needs no GPU, and so also runs under headless `ri3` in the smoke test.
- `ri3` offers `wp_viewporter`, which `iced_layershell` requires.
- Text is cut with "…" by measuring it with iced's own font system
  (`ri3-ui/src/text.rs`); iced has no ellipsis of its own.
- The bar runs in its own process group, so stopping it reaches the bar
  and not only the `sh -c` that started it.
- The restart rule is `ri3_core::restart::Restarts`, a pure type with
  unit tests, ready for `[[startup]] restart = true`.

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
   - Status: done
   - Files: `ri3-wm/src/bar.rs`, `ri3-core/src/restart.rs`, `spec/`,
     `readme.md`
   - Result: `ri3` starts, restarts and stops the bar; `reload` applies
     `[bar]`. The behaviour moved into `spec/status-bar.md`, the guide
     into `readme.md`.
   - Tests: restart unit tests; smoke tests: the default bar takes 26
     pixels at the top, moves to the bottom at 40 on reload, and frees
     its space when turned off; a bar command that exits is started
     again. Manual: `pkill ri3-status` restarts it; `exit` leaves no
     bar running. The manual checklist on two real outputs is not run
     yet.

## Open questions

Answered when the RFC was accepted:

- Workspace names stay out of this RFC.
- Defaults: `height` 26, `font` `sans 10`, blocks battery then clock.
- The restart logic lives in its own module (`ri3-core/src/restart.rs`),
  so `[[startup]]` `restart = true` can use it later; this RFC uses it
  only for the bar.
