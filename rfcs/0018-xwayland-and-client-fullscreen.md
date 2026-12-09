# Xwayland, a shared clipboard and client fullscreen

- RFC: 0018
- Status: done
- Spec: [`window-management.md`](../spec/window-management.md) (fullscreen,
  Window rules), [`configuration.md`](../spec/configuration.md)
  (Environment of started programs), [`architecture.md`](../spec/architecture.md)
  (Xwayland)

## Summary

`ri3` starts Xwayland, so X11 programs run and get windows in the tree
like Wayland ones, with `class` and `instance` rules. The clipboard and
the primary selection are shared between X11 and Wayland programs. A
window's own request to be fullscreen, or to leave fullscreen, is
followed, as in i3.

## Motivation

VirtualBox on `ri3` was found to fail in three ways:

- **Clipboard:** copy and paste between the host and a guest does not
  work. VirtualBox's host clipboard service (`VBoxSharedClipboard.so`)
  speaks only X11. Without Xwayland it has no clipboard to talk to.
- **Fullscreen and scaled mode:** `Host+F` and `Host+C` open a new
  window that asks to be fullscreen. `ri3` ignores the request, so the
  window stays tiled or floating. VirtualBox then sizes the guest for a
  screen it does not have, and the picture is cut off or scaled wrongly.
- More X11-only programs (older Java and Electron apps, Wine, games)
  do not start at all. `spec/configuration.md` already promises
  `DISPLAY` to started programs, but `ri3` never sets it.

## Scope

In:

- Xwayland, started by `ri3`, rootless; `DISPLAY` for started programs.
- X11 windows in the tree: tiled, floating, fullscreen, focus, borders,
  title bars, `class` and `instance` rules, dialogs.
- Unmanaged X11 windows (menus, tooltips, drag icons) drawn where the
  program puts them.
- The clipboard and the primary selection shared between X11 and Wayland,
  and the `primary-selection` Wayland protocol.
- Client fullscreen requests, for Wayland and X11 windows.

Out, for later RFCs:

- Sharp X11 windows on scaled displays: they are drawn scaled up, as RFC
  0007 already says.
- Drag and drop between X11 and Wayland programs.
- Following a client's request to be maximized: it stays answered but
  ignored.
- Keyboard grabs by X11 programs (`xwayland-keyboard-grab`): VirtualBox
  keeps its host key; `Alt+Tab` and `Mod` keys still go to `ri3`.

## Guide-level explanation

X11 programs just start: `exec virtualbox`, `exec xterm`. Rules can match
them by class:

```toml
[[window]]
class     = "^VirtualBox"
workspace = 5
```

Copy in the VirtualBox guest, paste in Firefox, and the other way round.
`Host+F` makes the VM fullscreen on its display; `Host+F` again, or
`Mod+f`, ends it.

```toml
[xwayland]
enabled = true   # false: no Xwayland, no DISPLAY
```

`ri3-tool doctor` already reports a missing `Xwayland`; without it `ri3`
runs as today and logs one warning.

## Reference-level explanation

Built; the behaviour is in the spec:

- [Xwayland](../spec/configuration.md#xwayland): start, `DISPLAY`,
  `[xwayland] enabled`, exit, the shared clipboard.
- [X11 windows](../spec/window-management.md#x11-windows): placement,
  dialogs, focus, `kill`, override-redirect windows.
- [Client fullscreen requests](../spec/window-management.md#client-fullscreen-requests).
- The environment of started programs and the 5-second wait for
  Xwayland: [Startup](../spec/configuration.md#startup).

Decisions:

- Xwayland starts with the session, not when the first X11 program
  connects: simpler, and `DISPLAY` is known before startup programs run.
- A fullscreen request uses the window's own output; the output it
  names is not followed.
- Selections cross both ways whatever has the focus (smithay's
  `allow_selection_access` is always true): VirtualBox reads the X11
  clipboard without being focused.
- The keyboard focus is a Wayland surface or an X11 window
  (`ri3-wm/src/focus.rs`), so an X11 window gets the X input focus
  and `WM_TAKE_FOCUS`.

## Dependencies

No new crates. smithay gets the features `xwayland` and
`x11rb_event_source`, which add `x11rb` (already in `Cargo.lock`).
`ci/audit.sh` runs again.

## Testing

- Tree: fullscreen by request, on a hidden workspace, before placement,
  and the request for the state the window has already.
- Smoke tests (`tests/smoke.rs`): a Wayland client that asks for
  fullscreen after it is placed, and one that asks before its first
  commit, become fullscreen.
- Smoke test with `Xwayland` when it is installed, skipped otherwise:
  `ri3 --headless` starts it, `DISPLAY` reaches `exec`, an `x11rb`
  client maps a window that appears in the tree with its class and a
  `class` rule's border; a Wayland client's clipboard and primary
  selection are read by the X11 client, and an X11 clipboard is offered
  to the focused Wayland client. The primary selection protocol is
  tested through this bridge.
- Manual: VirtualBox clipboard both ways, `Host+F` and `Host+C`, on a
  real screen at scale 1 and at a fractional scale.

## Implementation plan

1. **Client fullscreen requests**
   - Status: done
   - Files: `ri3-core/src/tree/ops.rs`, `ri3-wm/src/handlers.rs`,
     `ri3-wm/src/state.rs`, `spec/window-management.md`
   - Result: VirtualBox `Host+F` and video players' fullscreen work.
   - Tests: tree tests; smoke test of a fullscreen request.
2. **Primary selection**
   - Status: done
   - Files: `ri3-wm/src/handlers.rs`, `ri3-wm/src/state.rs`
   - Result: middle-click paste between Wayland programs.
   - Tests: through the clipboard smoke test of step 4.
3. **Xwayland and X11 windows**
   - Status: done
   - Files: `ri3-wm/Cargo.toml`, new `ri3-wm/src/xwayland.rs` and
     `focus.rs`, `state.rs`, `handlers.rs`, `render/mod.rs`, `input.rs`,
     `ri3-core/src/config/`, `spec/window-management.md`,
     `spec/configuration.md`, `spec/architecture.md`, `readme.md`
   - Result: X11 programs run, tile, float and match `class` rules.
   - Tests: Xwayland smoke test; config tests for `[xwayland]`.
4. **Shared clipboard**
   - Status: done
   - Files: `ri3-wm/src/xwayland.rs`, `handlers.rs`
   - Result: copy and paste between VirtualBox guests and the host.
   - Tests: the clipboard part of the Xwayland smoke test.

## Open questions

None left: both are answered under Decisions.
