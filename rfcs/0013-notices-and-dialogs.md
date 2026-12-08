# Notices and dialogs

- RFC: 0013
- Status: done
- Spec: [configuration](../spec/configuration.md) (`reload`, startup
  errors), [status bar](../spec/status-bar.md),
  [panels](../spec/panels.md), [keybindings](../spec/keybindings.md),
  [settings](../spec/settings.md) (power button *Ask*)

## Summary

`ri3` gets two ways to talk to the user, both drawn by `ri3-status` on
the `overlay` layer, so they show above every window, fullscreen ones
too:

- **Notices:** short messages in a corner that go away by themselves:
  "Config reloaded", "Config error, line 12: …", "`nm-applet` cannot
  start".
- **Dialogs:** a centred box that asks before something that cannot be
  undone. The first one is the session dialog: *Lock*, *Log out*,
  *Suspend*, *Reboot*, *Power off*, *Cancel*.

## Motivation

- `Super+Shift+e` (`exit`) ends the session at once. One wrong key
  closes every window and loses unsaved work.
- `reload` by key binding reports nothing: a config error only goes to
  the log, so the user thinks the change was applied.
- The spec already promises "a notice in the bar" for startup programs
  that fail or keep crashing; there is nothing that can show it.
- The power button's *Ask* choice ([settings](../spec/settings.md))
  needs the same dialog.

## Scope

In: notices from `ri3`, the `notify` command, the session dialog, the
`session-dialog` command and its default binding.

Out: a notice history, dialogs for other programs, the power button
*Ask* wiring (it uses this dialog later), and a desktop notification
server (`org.freedesktop.Notifications`; `mako` or `dunst` work today).
Decided: `ri3-status` becomes that server in a later RFC, drawing
programs' notifications with the same surface and stacking as these
notices, so they look the same.

## Guide-level explanation

After `Super+Shift+c` with a typo in the config, a notice appears at
the top-right of the focused output, under the bar:

```
┌──────────────────────────────────────────┐
│ ✗ Config not reloaded                    │
│   line 12: expected `=`; old config stays│
└──────────────────────────────────────────┘
```

A good reload shows "✓ Config reloaded" for three seconds.

`Super+Shift+e` opens the session dialog in the middle of the focused
output:

```
            Leave the session?
 [ Lock ] [ Log out ] [ Suspend ] [ Reboot ] [ Power off ]
                     [ Cancel ]
```

Arrow keys or `Tab` move between buttons, `Enter` presses one,
`Escape` cancels. Scripts can still leave at once
with `ri3msg exit`.

Own notices from scripts:

```sh
ri3msg notify "Backup done"
ri3msg notify --error "Backup failed"
```

## Reference-level explanation

### Notices

- **Levels:** `info` (`accent` colour, 3 s), `warning` (`warning`
  colour, 6 s), `error` (`urgent` colour, stays until clicked, so an
  error is never missed) (decided).
- **Sources in `ri3`:**
  - `reload` from any source: success (`info`), success with config
    warnings (`warning`, one line per warning, at most 5 and "… and N
    more"), failure (`error`, the line and the reason).
  - A startup program that cannot start, and one whose `restart` gives
    up (`error`), replacing "a notice in the bar" in
    [Startup](../spec/configuration.md#startup).
  - The bar giving up after 5 exits cannot be shown by the bar; it
    stays a log entry.
- **Command:** `notify [--warning|--error] <text>` shows a notice.
  Text is plain, at most 500 characters, cut with "…".
- **IPC:** a new event `notice` with `level`, `text`, and `output`
  (the focused output's name when it was sent). `ri3-status` subscribes
  to it. Without `ri3-status` running, `notify` fails with
  `no ri3-status is running`; `ri3`'s own notices go to the log only.
- **Surface:** one layer-shell surface per notice, namespace
  `ri3-notice`, `overlay` layer, anchored top and right (bottom and
  right with the bar at the bottom), 360 pixels wide, as tall as the
  text, keyboard interactivity `none`: a notice never takes the
  keyboard. Theme colours `surface`, `text`, and the level colour as a
  left stripe.
- **Stacking:** newest on top, at most 3; a fourth removes the oldest.
  The same text again does not stack: it restarts the timer and shows
  "(2)".
- **Click** closes a notice. Hovering pauses its timer.
- **Config (proposal):**

  ```toml
  [notices]
  enabled = true        # false: only the log
  timeout = 3           # seconds for info; warning is twice that
  ```

### Session dialog

- **Command** `session-dialog` opens it; `ri3` passes it to
  `ri3-status` as a `ui` event, like the panels. Without `ri3-status`
  it fails with `no ri3-status is running`.
- **Default binding:** `Mod+Shift+e` changes from `exit` to
  `session-dialog` (decided). `exit` stays as it is for IPC, scripts
  and own bindings; a config that binds a key to `exit` keeps it.
- **Buttons:** *Lock* (`lock`), *Log out* (`exit`), *Suspend*,
  *Reboot*, *Power off* (logind `Suspend`, `Reboot`, `PowerOff`), and
  *Cancel*. A logind action is shown only when logind says the system
  can (`CanSuspend`, `CanReboot`, `CanPowerOff` answer `yes`). Without
  logind only *Lock*, *Log out* and *Cancel* are shown.
- **New commands** `suspend`, `reboot` and `poweroff` call logind; the
  agent policy denies them like `exit`.
- **Surface:** namespace `ri3-dialog`, `overlay` layer, centred on the
  focused output, keyboard interactivity `exclusive`: while it is open
  no window gets keys (`ri3` already gives the keyboard to an
  exclusive overlay surface). Key bindings still work.
- **Default button:** *Cancel* has the focus when it opens, so an
  `Enter` typed by accident does nothing harmful.
- **Closing:** `Escape`, *Cancel*, or opening it again. Choosing an
  action closes it first. A click outside does not close it: the
  dialog keeps the keyboard until it is answered.
- **No dimming** (decided): the screen behind the dialog stays as it
  is; the dialog alone is drawn.
- **Lock screen:** while locked the dialog is not shown; a
  `session-dialog` then fails with `session is locked`.

## Testing

- `ri3-core`: parsing of `notify` and `session-dialog`, the `notice`
  event's JSON, the reload notice texts (warnings cut after 5).
- Smoke test: `reload` with a bad config sends a `notice` event with
  level `error` and the line; `notify` without `ri3-status` fails.
- `ri3-status`: notice stacking, dedup and timers as model tests
  without a screen; the dialog's button list for each logind answer.
- Manual: dialog over a fullscreen video, keys go nowhere else,
  `Escape` returns the focus to the window.

## Implementation plan

1. **Notice event and `notify`**
   - Status: done
   - Files: `ri3-core/src/ipc`, `ri3-core/src/command.rs`,
     `ri3-wm/src/state.rs`, `ri3-wm/src/startup.rs`
   - Result: `ri3` sends `notice` events for reload and startup
     errors; `ri3msg notify` works with `ri3msg subscribe notice`.
   - Tests: core unit tests, smoke test for a bad reload.
2. **Notices in `ri3-status`**
   - Status: done
   - Files: `ri3-status/src/notices.rs`, `ri3-status/src/app.rs`,
     `ri3-core/src/config` (`[notices]`)
   - Result: notices show, stack, time out and close on click.
   - Tests: model tests; spec moved to `spec/status-bar.md`.
3. **Session dialog**
   - Status: done
   - Files: `ri3-status/src/dialog.rs`, `ri3-wm/src/logind.rs`,
     `ri3-core/src/config/mod.rs` (binding), `spec/agent.md`
   - Result: `Super+Shift+e` asks; logind actions work.
   - Tests: button list per logind answer; smoke test for the `ui`
     event; manual test above.

## Open questions

None; all are answered above.

## Decided while building

- The `notice` event also has `timeout` (seconds, null for an error),
  so `ri3-status` needs no request for `[notices]`.
- `ri3`'s own notices sent before `ri3-status` follows them, such as a
  startup program that fails at once, are held, the last 3.
- Only the `reload` command shows a notice; a reload inside another
  command (`theme <name> save`) does not.
- A startup program "cannot start" when `sh` exits 127 or 126; the
  `restart` notice comes with `restart` itself, which is not built.
- `ri3` asks logind for the allowed actions and sends them with the
  `ui` event as `actions`; `ri3-status` does not talk to logind. Power
  commands need the logind of a `ri3` started from a text console, so
  a nested or headless `ri3` never suspends the machine around it.
- The session dialog also closes when the session locks, and closes an
  open panel when it opens.
