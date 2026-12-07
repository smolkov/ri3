# Settings window

- RFC: 0008
- Status: done
- Spec: [settings](../spec/settings.md),
  [configuration](../spec/configuration.md) (keys, displays, input
  devices), [lock screen](../spec/lock-screen.md) (`[lock]`, `[idle]`),
  [architecture](../spec/architecture.md#ui-toolkit)

## Summary

Build `ri3-settings`, the settings window, with the pages whose config
already exists: Display, Keys, Input (keyboards, mice, touchpads) and
the idle and lock part of Power. They edit the config file in place,
keeping the user's comments and order, and apply each change at once.
The Wi-Fi, Bluetooth and Sound pages follow in
[RFC 0009](0009-wifi-bluetooth-sound-settings.md).

## Motivation

Everything in `ri3` is set in the config, which is fine for bindings
but poor for a display layout, a touchpad's speed or the lock time: the
user has to look up names with `ri3msg -t get_outputs` and
`get_inputs`, guess values and reload. RFC 0006 and RFC 0007 left their
settings pages for later.

## Scope

In:

- Crate `ri3-settings`: an iced window over `xdg-shell`, a page list on
  the left, `settings` and `settings <page>` commands.
- Writing the config with comments kept; undoing a write that `reload`
  rejects.
- **Display page**, as the spec says, with "Keep these settings?".
- **Keys page**, with key recording.
- **Input page**: device list, keyboard settings for all keyboards,
  mouse and touchpad settings, test areas.
- **Power page**, first part: `[lock]` and `[idle]`, *Lock now*.
- Command `keyboard-layout next|prev|<n>`.

Out, for later RFCs:

- Appearance page: `[theme]` is not built yet; it comes with the theme
  RFC, and the background with it.
- Power page, second part: battery, power mode, brightness, and every
  key marked **(proposal)** there (`[idle] suspend`, `[idle.battery]`,
  `[power]`).
- Wi-Fi, Bluetooth and Sound pages: [RFC 0009](0009-wifi-bluetooth-sound-settings.md).
- Network page.
- Keyboard layouts per device; touch screen mapping; the cheat sheet.

## Guide-level explanation

`Mod+comma`, the command panel or `ri3msg settings` opens the window;
`settings input` opens it on the Input page.
A second `settings` focuses the open window and switches page.

```
┌───────────┬─────────────────────────────────────────────┐
│ Display   │ Keyboards                                   │
│ Keys      │   All keyboards                             │
│▌Input     │   AT Translated Set 2 keyboard              │
│ Power     │ Mice                                        │
│           │   All mice                                  │
│           │  ▌Logitech G502                             │
│           ├─────────────────────────────────────────────┤
│           │ Enabled              [on ]                  │
│           │ Pointer speed        ──●────────  inherited │
│           │ Acceleration         [off]        Reset     │
│           │ Natural scrolling    [off]        inherited │
└───────────┴─────────────────────────────────────────────┘
```

Every change is in the config at once, with the rest of the file as it
was:

```toml
[input."Logitech G502"]
accel-profile = "flat"
```

## Reference-level explanation

The pages behave as [Settings](../spec/settings.md) says; this part is
how the window works with `ri3`.

**Window and commands**

- `settings [<page>]`: "Open the settings window." Pages: `display`,
  `keys`, `input`, `keyboard`, `mouse`, `touchpad`, `power`. `appearance`,
  `network`, `wifi`, `bluetooth` and `sound` are known but give
  "not built yet"; any other page is a command error listing them.
- Started like `ri3-run`: next to `ri3`, then in `PATH`; one instance.
  A running instance gets the page as a `ui` event
  `{"action":"settings","page":"input"}` and asks to be focused through
  `xdg-activation`.
- The page list shows only built pages, in the spec's order.
- Default binding `Mod+comma`.
- Reads state through IPC (`get_outputs`, `get_inputs`,
  `get_config` below) and follows `output` and `reload` events, so a
  display plugged in or a hand edit shows at once.

**Writing the config**

- `ri3-settings` edits the file with `toml_edit`: it reads the file
  fresh before each change, sets or removes only the keys of that
  change, and writes it to a temporary file that replaces the config,
  so a crash never leaves half a file. Comments, order and other
  sections stay as they were.
- Then it sends `reload`. If `reload` rejects the file, the old file is
  put back and the error is shown next to the control.
- A value equal to the default is removed, not written.
- A key the window would write but cannot find in one place (a
  duplicated table) is shown read-only with "Set in the config by
  hand".
- New IPC request `get_config`: `{"path": "…", "keys": {…}, "inputs":
  {…}, "outputs": {…}, "idle": {…}, "lock": {…}}`, the parsed sections
  the window edits, defaults filled in, so it shows inherited values
  without parsing the file itself.

**Display page**

- Each change runs the `output` command first, so it applies without a
  write. Changes that may leave the screen unreadable (mode, scale,
  transform, disabling) wait for *Keep*; after 15 seconds, closing the
  window or the window dying, `ri3` runs `reload`, which brings back
  the file. Only *Keep* writes the file.
- Written as `[output."<make> <model> <serial>"]`, from `match` in
  `get_outputs`. A setting already under the connector name is moved to
  the match table when changed.

**Keys page**

- Key recording uses `zwp_keyboard_shortcuts_inhibit_v1`, built in
  `ri3-wm` here: while the window holds the inhibitor and is focused,
  key bindings do not run, except the reserved ones (`Ctrl+Alt+F1`…).
  The window takes it only while a row records.
- Bindings, modes and descriptions come from `get_config` and the
  command registry the command panel uses. A command is checked by the
  same parser before it is written.

**Input page**

- Device rows from `get_inputs`. *Find a device*: `ri3` sends an
  `input` event `{"event":"input","name":"…"}`, at most every 200 ms,
  while a client subscribes to it.
- `get_inputs` gains `supported`, the keys the device supports, from
  libinput's `config_*_is_available` calls.
- Keyboard settings write `[keyboard]`. The layout switch is a binding
  to the new command `keyboard-layout next|prev|<n>`: "Switch the
  keyboard layout." `<n>` counts from 0 in `[keyboard] layout`; a
  number past the end is a command error. The spec's `layout next` is
  renamed to it.

**Power page**

- Lock after, Turn screens off after, Lock before sleep, Lock screen
  program, as the spec says; *Lock now* runs `lock`.

## Dependencies

- `toml_edit`: edits TOML keeping comments and order. It is already in
  `Cargo.lock` (pulled in by another dependency), from the same project
  as `toml`, so it adds no new author or licence.

## Testing

- **`ri3-settings`:** config edits on files with comments, unusual
  order and inline tables: only the changed key differs; removing a key
  equal to the default; putting the file back after a rejected
  `reload`.
- **`ri3-core`:** the `settings` and `keyboard-layout` commands;
  `get_config`.
- **Smoke tests:** headless with `RI3_HEADLESS_OUTPUTS`: `output`
  changes and *Keep* timing out reverts through `reload`; the shortcuts
  inhibitor stops bindings; `get_inputs` `supported`.
- **Manual:** on a TTY with a laptop and a monitor: every page, a hand
  edit while the window is open, a mouse and a touchpad, two keyboard
  layouts.

## Implementation plan

1. **Window and config writing**
   - Status: done
   - Files: `crates/ri3-settings/`, `ri3-core/src/command.rs`,
     `ri3-core/src/ipc/`, `ri3-wm/src/` (start like `runner.rs`)
   - Result: `settings [<page>]` opens the window with the page list;
     `get_config`; the edit-write-reload cycle.
   - Tests: unit tests of the edits; core tests of the command.
2. **Power page (idle and lock)**
   - Status: done
   - Files: `ri3-settings/src/pages/power.rs`
   - Result: the smallest page, to try the cycle end to end.
   - Tests: unit tests; manual.
3. **Input page**
   - Status: done
   - Files: `ri3-settings/src/pages/input.rs`, `ri3-wm/src/input.rs`,
     `ri3-core/src/ipc/`
   - Result: device list, inherited values, keyboard, mouse and
     touchpad controls; `supported`; the `input` event;
     `keyboard-layout`.
   - Tests: unit tests; manual.
4. **Display page**
   - Status: done
   - Files: `ri3-settings/src/pages/display.rs`
   - Result: layout boxes, position, mode, scale, rotation, primary,
     identify, *Keep*.
   - Tests: smoke tests; manual.
5. **Keys page**
   - Status: done
   - Files: `ri3-settings/src/pages/keys.rs`, `ri3-wm/src/input.rs`
     (key recording)
   - Result: list, search, modes, recording, conflicts, reset.
   - Tests: smoke test of `record_keys`; unit tests; manual.

## Open questions

Answered when the RFC was accepted, with its proposals:

1. The keyboard layout switch is a new command `keyboard-layout`, built
   in step 3.
2. `ri3-settings` writes the config with `toml_edit` and sends
   `reload`.
3. Default binding `Mod+comma`.
4. An unkept display change is undone through `reload`.
5. Wi-Fi, Bluetooth and Sound moved to RFC 0009, with the shared crate
   `ri3-services` and Bluetooth requests refused while the window is
   closed.

## Notes from building

- `get_config` gives only `{"path"}`; the window reads the file itself
  and checks it with `ri3-core`'s `Config::parse`, also before writing.
- A running window gets its page through a new `settings` event, not
  `ui`, and `ri3` focuses its window by the client's pid instead of
  xdg-activation.
- Keys are recorded with a `record_keys` request and a `keys` event
  instead of `zwp_keyboard_shortcuts_inhibit_v1`: the window needs one
  combination, not all keys, and the request also works headless.
- The layout switch on the Input page is an XKB `grp:` option; any
  other combination is a `keyboard-layout next` binding on the Keys
  page.
- *Identify* was left out: the window cannot draw on other displays.
  Adaptive sync, the layout preview, the cheat sheet and *Keep* after
  turning off the last keyboard or pointer are in `todo.md`.
- The test area cannot count fingers; it shows buttons, double clicks
  and scrolling.
- The time pickers use *Other…* with minutes typed in.
- A display change not kept is undone by `reload`: on *Go back*, after
  15 seconds, when the window closes, and by `ri3` when `ri3-settings`
  exits while `output` changes are in effect.
- The Display and Keys pages were tried through unit and smoke tests;
  they still need a manual run on real displays.
