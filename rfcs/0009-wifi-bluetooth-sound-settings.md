# Wi-Fi, Bluetooth and Sound settings

- RFC: 0009
- Status: done
- Spec: [settings](../spec/settings.md) (Wi-Fi, Bluetooth and Sound
  pages), [Wi-Fi](../spec/wifi.md), [Bluetooth](../spec/bluetooth.md),
  [sound](../spec/sound.md)

## Summary

Add the Wi-Fi, Bluetooth and Sound pages to the settings window of
[RFC 0008](0008-settings-window.md). They talk to NetworkManager, BlueZ
and PipeWire through a new crate `ri3-services`, which also takes the
Wi-Fi and sound clients out of `ri3-status`. Nothing is written to the
config but `[sound] step`. Split out of RFC 0008 to keep each RFC short.

## Motivation

The Wi-Fi quick panel (RFC 0003) cannot join a hidden network or manage
saved ones, the sound quick panel has no balance, ports, profiles or
recording apps, and there is no way to pair a Bluetooth headset or
speaker without another tool.

## Scope

In:

- **Wi-Fi page**: everything the spec lists except *Share*, the
  hotspot and *Details*; *All settings…* in the Wi-Fi quick panel.
- **Sound page**: everything the spec lists except the keys marked
  **(proposal)** (`[sound] max-volume`, `follow-new-devices`) and the
  **(later)** items; *All settings…* in the sound quick panel.
- **Bluetooth page**: everything the spec lists, with the pairing view
  and its audio set-up, except requests while the window is closed.
- Crate `ri3-services`: the NetworkManager and PulseAudio clients moved
  out of `ri3-status`, and a new BlueZ client, used by both.

Out, for later RFCs:

- Network page, and with it airplane mode and the Wi-Fi *Details*
  button.
- Wi-Fi *Share* and hotspot; Bluetooth files; a Bluetooth bar block;
  the pairing popup in `ri3-status`.

## Reference-level explanation

The pages behave as [Settings](../spec/settings.md) says; `settings
wifi`, `settings bluetooth` and `settings sound` open them once built,
and give "not built yet" before.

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

## Testing

- **`ri3-services`:** building NetworkManager connection settings
  (PSK, hidden, enterprise), parsing BlueZ objects, balance against
  channel maps, as pure functions; the quick panels' existing tests
  still pass after the move.
- **Manual:** joining a WPA2, a hidden and an enterprise network;
  pairing headphones, a headset (microphone in *Headset* mode), a
  speaker, a keyboard (PIN typed on it) and a phone (code confirmed);
  balance and test sound on speakers; moving a playing and a recording
  app; HDMI profile.

## Implementation plan

1. **`ri3-services` and the Wi-Fi page**
   - Status: done
   - Files: `crates/ri3-services/` (from `ri3-status/src/wifi/nm.rs`
     and `sound/pulse.rs`), `ri3-status/src/`,
     `ri3-settings/src/pages/wifi.rs`
   - Result: both quick panels work as before on the moved clients; the
     Wi-Fi page; *All settings…* of the Wi-Fi panel.
   - Tests: unit tests of the connection settings; existing tests.
2. **Sound page**
   - Status: done
   - Files: `ri3-services/src/pulse.rs`, `ri3-settings/src/pages/sound.rs`
   - Result: devices, default, volume, balance, ports, profiles, codec,
     apps, meter, test sound; *All settings…* of the sound panel.
   - Tests: unit tests of balance and channel maps; manual.
3. **Bluetooth page**
   - Status: done
   - Files: `ri3-services/src/bluez.rs`,
     `ri3-settings/src/pages/bluetooth.rs`
   - Result: adapter, visibility, devices, scan, the pairing view with
     its audio set-up, pairing agent.
   - Tests: unit tests of the parsing; manual.

## Open questions

Answered with RFC 0008: the shared crate is `ri3-services`; Bluetooth
requests while the window is closed are refused until a later RFC puts
the pairing agent in `ri3-status`.

## Notes from building

- `ri3-services` has no UI code: each client's `stream()` gives a
  `futures` channel receiver that iced subscribes to; the backend stops
  when it is dropped. The quick panels and blocks of `ri3-status` use
  the moved clients unchanged.
- The pairing agent is served without zbus's object server: a thread
  reads the agent's method calls as messages, and the worker replies
  when the user answers, so a question waits without blocking anything.
  It is registered while the window is open, whichever page is shown.
- Changing a saved network reads its secrets (`GetSecrets`) and sends
  them back with `Update`, so a password NetworkManager stores is kept.
- The password field of a network has *Cancel* instead of `Escape`.
- Prepare and choose are one view: the pairing hints stay above the
  list of devices found.
- The Sound page's controls are those of the default device, the one
  the radio buttons mark.
- The codec of a Bluetooth card is chosen with its profile, since
  PipeWire offers a profile per codec; the codec in use is shown.
- Recording apps leave out level meters (streams that record peaks),
  ours and pavucontrol's.
- Left for later, in `todo.md`: *Switch automatically when an app uses
  the microphone*, the phone switches, airplane mode, *Details*.
- Tried live against NetworkManager, BlueZ and PipeWire: each page
  opens, reads its service and runs without errors. Joining networks,
  pairing devices, balance, the test sound and moving apps still need
  the manual tests above.
