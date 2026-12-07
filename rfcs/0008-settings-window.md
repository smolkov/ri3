# Settings window

- RFC: 0008
- Status: draft
- Spec: [settings](../spec/settings.md),
  [configuration](../spec/configuration.md) (keys, displays, input
  devices), [lock screen](../spec/lock-screen.md) (`[lock]`, `[idle]`),
  [Wi-Fi](../spec/wifi.md), [Bluetooth](../spec/bluetooth.md),
  [sound](../spec/sound.md),
  [architecture](../spec/architecture.md#ui-toolkit)

## Summary

Build `ri3-settings`, the settings window, with the pages whose config
or backend already exists, or is small to add: Display, Keys, Input
(keyboards, mice, touchpads), the idle and lock part of Power, Wi-Fi,
Bluetooth and Sound. Config pages edit the config file in place,
keeping the user's comments and order, and apply each change at once.
Wi-Fi, Bluetooth and Sound talk to NetworkManager, BlueZ and PipeWire
and write nothing to the config but `[sound] step`.

## Motivation

Everything in `ri3` is set in the config, which is fine for bindings
but poor for a display layout, a touchpad's speed or the lock time: the
user has to look up names with `ri3msg -t get_outputs` and
`get_inputs`, guess values and reload. RFC 0006 and RFC 0007 left their
settings pages for later. The Wi-Fi quick panel (RFC 0003) cannot join
a hidden network or manage saved ones, the sound quick panel has no
balance, ports, profiles or recording apps, and there is no way to pair
a Bluetooth headset or speaker without another tool.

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
- **Wi-Fi page**: everything the spec lists except *Share*, the
  hotspot and *Details*; *All settings…* in the quick panel.
- **Bluetooth page**: everything the spec lists, with the pairing view
  and its audio set-up, except requests while the window is closed.
- **Sound page**: everything the spec lists except the keys marked
  **(proposal)** (`[sound] max-volume`, `follow-new-devices`) and the
  **(later)** items; *All settings…* in the sound quick panel.
- Crate `ri3-services`: the NetworkManager and PulseAudio clients moved
  out of `ri3-status`, and a new BlueZ client, used by both.

Out, for later RFCs:

- Appearance page: `[theme]` is not built yet; it comes with the theme
  RFC, and the background with it.
- Power page, second part: battery, power mode, brightness, and every
  key marked **(proposal)** there (`[idle] suspend`, `[idle.battery]`,
  `[power]`).
- Network page, and with it airplane mode and the Wi-Fi *Details*
  button.
- Wi-Fi *Share* and hotspot; Bluetooth files; a Bluetooth bar block;
  the pairing popup in `ri3-status`.
- Keyboard layouts per device; touch screen mapping; the cheat sheet.

## Guide-level explanation

`Mod+comma`, the command panel or `ri3msg settings` opens the window;
`settings input` opens it on the Input page, `settings sound` on Sound.
A second `settings` focuses the open window and switches page.

```
┌───────────┬─────────────────────────────────────────────┐
│ Display   │ Keyboards                                   │
│ Keys      │   All keyboards                             │
│▌Input     │   AT Translated Set 2 keyboard              │
│ Power     │ Mice                                        │
│ Wi-Fi     │   All mice                                  │
│ Bluetooth │  ▌Logitech G502                             │
│ Sound     ├─────────────────────────────────────────────┤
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
how the window works with `ri3` and the system services.

**Window and commands**

- `settings [<page>]`: "Open the settings window." Pages: `display`,
  `keys`, `input`, `keyboard`, `mouse`, `touchpad`, `power`, `wifi`,
  `bluetooth`, `sound`. `appearance` and `network` are known but give
  "not built yet"; any other page is a command error listing them.
- Started like `ri3-run`: next to `ri3`, then in `PATH`; one instance.
  A running instance gets the page as a `ui` event
  `{"action":"settings","page":"input"}` and asks to be focused through
  `xdg-activation`.
- The page list shows only built pages, in the spec's order.
- Default binding `Mod+comma` **(proposal)**.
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
- Keyboard settings write `[keyboard]`. Layout switching: see Open
  questions.

**Power page**

- Lock after, Turn screens off after, Lock before sleep, Lock screen
  program, as the spec says; *Lock now* runs `lock`.

**`ri3-services`**

- The clients of the system services, each on its own thread with
  channels to the UI, as `ri3-status/src/wifi/nm.rs` and
  `sound/pulse.rs` do today; no UI code. NetworkManager and BlueZ over
  `zbus` (already used by `ri3-status` and `ri3-wm`) on the system bus;
  sound over `libpulse-binding` (already used by `ri3-status`).
- `ri3-status` keeps its quick panels, network and volume blocks and
  sound commands on the moved clients, unchanged in behaviour.
- A missing service is an error value, shown by the page as
  "NetworkManager is not running", "Bluetooth service is not running"
  or the sound messages of the quick panel; never a panic.
- They follow D-Bus signals (`PropertiesChanged`, `InterfacesAdded`,
  `InterfacesRemoved`) and PulseAudio subscriptions, so changes from
  other tools show at once.

**Wi-Fi page**

- Scans through `RequestScan` when shown and every 30 seconds while
  shown; a scan NetworkManager refuses as too soon is skipped quietly.
- Joining a new network uses `AddAndActivateConnection`; on failure the
  connection made for it is removed, as the quick panel does. Hidden
  networks set `802-11-wireless.hidden`. Enterprise networks set
  `802-1x` with `eap` `peap` or `ttls`, `phase2-auth` `mschapv2`,
  identity, password and optional `ca-cert`.
- Saved networks: `Settings.ListConnections` filtered to Wi-Fi, sorted
  by `connection.timestamp`. *Connect automatically*, *Priority* and
  *Metered* write `connection.autoconnect`,
  `connection.autoconnect-priority` and `connection.metered` through
  `Update`; *Forget* is `Delete`.
- Polkit decides what the user may change; a refusal shows "Not
  allowed" next to the control.
- *All settings…* in the quick panel runs `settings wifi`.

**Bluetooth page**

- Adapters and devices from `ObjectManager` on `org.bluez`; battery from
  `org.bluez.Battery1`.
- *Visible to other devices*: sets `Discoverable` with
  `DiscoverableTimeout = 180` and renews it every 120 seconds while the
  page is shown, so a crashed window does not leave the computer
  visible for more than 3 minutes. Leaving the page turns it off.
- *Scan*: `StartDiscovery`; BlueZ stops it if the window dies.
- The device kind comes from `Class` (major and minor class) and
  `Icon`, else from the service UUIDs (A2DP sink: speaker or
  headphones; HFP: headset; HID: input).
- Pairing: `Pair`, then `Trusted = true`, then `Connect`. Fixed PINs
  `0000` and `1234` are only offered, never tried on their own. While open,
  the window registers a pairing agent (`org.bluez.Agent1`, capability
  `KeyboardDisplay`) as the default agent, and shows its requests in the
  page; it unregisters on close. With the window closed, incoming
  requests get BlueZ's default: refused.
- *Rename* sets `Alias`; *Trusted*, *Blocked* set those properties;
  *Remove* is `RemoveDevice` on the adapter.
- Audio set-up after pairing uses the sound client: *Use for sound now*
  waits up to 5 seconds for the device's sink (and source, for a
  headset) to appear, then makes it the default; *Sound quality* sets
  the card profile (`a2dp-sink` or `headset-head-unit`); *Test sound*
  and the codec as on the Sound page. *Sound settings* opens the Sound
  page with the device's card selected.

**Sound page**

- The sound client gains, beside what the quick panel uses: ports and
  active port of sinks and sources; cards with profiles; recording
  streams (source outputs); moving a stream to another device; volume
  per channel.
- **Balance** uses the channel map: left channels against right ones,
  as `pa_cvolume_set_balance` does; the volume is the loudest channel,
  so balance and volume do not change each other.
- **Default device:** `set_default_sink` / `set_default_source`, then
  every stream that was on the old default moves to the new one.
- **Test sound:** a playback stream of a short tone per channel (0.5 s,
  440 Hz) with a one-channel map positioned on that channel, played in
  turn; the page shows the channel's name meanwhile.
- **Codec** of a Bluetooth card: its `api.bluez5.codec` property;
  choices are the profiles PipeWire offers per codec
  (`a2dp-sink-aac`, `a2dp-sink-ldac` …).
- **Apps** from sink inputs and source outputs, named by
  `application.name`, with icons from `application.icon_name`. A
  stream that ends stays shown 5 seconds, dimmed.
- **Level meter** as the quick panel's, on the selected input.
- *Volume step* writes `[sound] step` through the config cycle.

## Dependencies

- `toml_edit`: edits TOML keeping comments and order. It is already in
  `Cargo.lock` (pulled in by another dependency), from the same project
  as `toml`, so it adds no new author or licence.

## Testing

- **`ri3-settings`:** config edits on files with comments, unusual
  order and inline tables: only the changed key differs; removing a key
  equal to the default; putting the file back after a rejected
  `reload`.
- **`ri3-core`:** the `settings` command and pages; `get_config`.
- **`ri3-services`:** building NetworkManager connection settings
  (PSK, hidden, enterprise), parsing BlueZ objects, balance against
  channel maps, as pure functions; the quick panels' existing tests
  still pass after the move.
- **Smoke tests:** headless with `RI3_HEADLESS_OUTPUTS`: `output`
  changes and *Keep* timing out reverts through `reload`; the shortcuts
  inhibitor stops bindings; `get_inputs` `supported`.
- **Manual:** on a TTY with a laptop and a monitor: every page, a hand
  edit while the window is open, a mouse and a touchpad; joining a
  WPA2, a hidden and an enterprise network; pairing headphones, a
  headset (microphone in *Headset* mode), a speaker, a keyboard (PIN
  typed on it) and a phone (code confirmed); balance and test sound on
  speakers; moving a playing and a recording app; HDMI profile.

## Implementation plan

1. **Window and config writing**
   - Status: todo
   - Files: `crates/ri3-settings/`, `ri3-core/src/command.rs`,
     `ri3-core/src/ipc/`, `ri3-wm/src/` (start like `runner.rs`)
   - Result: `settings [<page>]` opens the window with the page list;
     `get_config`; the edit-write-reload cycle.
   - Tests: unit tests of the edits; core tests of the command.
2. **Power page (idle and lock)**
   - Status: todo
   - Files: `ri3-settings/src/pages/power.rs`
   - Result: the smallest page, to try the cycle end to end.
   - Tests: unit tests; manual.
3. **Input page**
   - Status: todo
   - Files: `ri3-settings/src/pages/input.rs`, `ri3-wm/src/input.rs`,
     `ri3-core/src/ipc/`
   - Result: device list, inherited values, keyboard, mouse and
     touchpad controls; `supported`; the `input` event.
   - Tests: unit tests; manual.
4. **Display page**
   - Status: todo
   - Files: `ri3-settings/src/pages/display.rs`
   - Result: layout boxes, position, mode, scale, rotation, primary,
     identify, *Keep*.
   - Tests: smoke tests; manual.
5. **Keys page**
   - Status: todo
   - Files: `ri3-settings/src/pages/keys.rs`, `ri3-wm/src/` (shortcuts
     inhibitor)
   - Result: list, search, modes, recording, conflicts, reset.
   - Tests: smoke test of the inhibitor; unit tests; manual.
6. **`ri3-services` and the Wi-Fi page**
   - Status: todo
   - Files: `crates/ri3-services/` (from `ri3-status/src/wifi/nm.rs`
     and `sound/pulse.rs`), `ri3-status/src/`,
     `ri3-settings/src/pages/wifi.rs`
   - Result: both quick panels work as before on the moved clients; the
     Wi-Fi page; *All settings…* of the Wi-Fi panel.
   - Tests: unit tests of the connection settings; existing tests.
7. **Sound page**
   - Status: todo
   - Files: `ri3-services/src/pulse.rs`, `ri3-settings/src/pages/sound.rs`
   - Result: devices, default, volume, balance, ports, profiles, codec,
     apps, meter, test sound; *All settings…* of the sound panel.
   - Tests: unit tests of balance and channel maps; manual.
8. **Bluetooth page**
   - Status: todo
   - Files: `ri3-services/src/bluez.rs`,
     `ri3-settings/src/pages/bluetooth.rs`
   - Result: adapter, visibility, devices, scan, the pairing view with
     its audio set-up, pairing agent.
   - Tests: unit tests of the parsing; manual.

## Open questions

1. **Keyboard layout switching.** The spec says `layout next`, but
   `layout` already sets a container's layout. Proposal: a new command
   `keyboard-layout next|prev|<n>`, and the spec changed to match.
   Built in step 3, or later?
2. **Who writes the config.** Proposal: `ri3-settings` edits the file
   and sends `reload`. Instead `ri3` could take `set_config` over IPC
   and write it, so `ri3msg` and the agent could use it too, at the
   cost of `ri3-wm` writing files.
3. **Default binding** `Mod+comma`, or none, leaving the command panel?
4. **Display *Keep* revert** through `reload`: it also drops `output`
   changes made by hand before the window opened. Acceptable, or should
   the window undo with `output` commands of the old values?
5. **Bluetooth requests with the window closed.** Proposal for a later
   RFC: `ri3-status` holds the pairing agent and shows a popup, as the
   spec says. Until then they are refused. Acceptable for this RFC?
6. **Shared crate.** `ri3-services` for NetworkManager, BlueZ and
   PulseAudio, or keep the clients in `ri3-status` and let
   `ri3-settings` depend on it?
7. **Size.** This RFC is about twice the length the RFC guide aims for.
   Split Wi-Fi, Sound and Bluetooth (steps 6 to 8) into an RFC of their
   own?
