# Quick panels

- RFC: 0003
- Status: draft
- Spec: [quick panels](../spec/status-bar.md#quick-panels),
  [Wi-Fi quick panel](../spec/wifi.md#quick-panel),
  [sound quick panel](../spec/sound.md#quick-panel),
  [sound commands](../spec/sound.md), [theme](../spec/theme.md)

## Summary

Build the Wi-Fi and sound quick panels, the bar's `network` and
`volume` blocks they open from, and the sound commands for key bindings
(`volume up`, `volume down`, `volume mute toggle`, `mic mute toggle`).
The panels live in `ri3-status`, next to the bar they open from. Sound
goes through PulseAudio's interface to PipeWire, Wi-Fi through
NetworkManager over D-Bus.

## Motivation

The bar from RFC 0002 shows the time and the battery, but changing the
volume or joining a network still needs a terminal or another program.
These are the two things people do most from a bar, and the spec has
designed both panels. Their backends are also what the full Sound and
Wi-Fi windows will use later.

## Scope

In:

- Bar blocks `volume` and `network`, with clicks and scrolling as in
  the [block table](../spec/status-bar.md#quick-panels).
- Opening, placing, switching and closing panels as in
  [Quick panels](../spec/status-bar.md#quick-panels), from the bar, by
  command, and from an external bar through `ri3msg`.
- The sound quick panel: output and input sliders, mute, device pick,
  the input level meter, and up to 5 playing apps.
- The Wi-Fi quick panel: the on/off switch, the current connection, up
  to 8 networks, connecting (with an inline password field),
  disconnecting, scanning, failure reasons, the keyboard.
- Commands `wifi-panel`, `sound-panel`, `volume up`, `volume down`,
  `volume mute toggle`, `mic mute toggle`; config `[sound] step`.

Out, for later RFCs:

- The full Sound and Wi-Fi windows, and so *All settings…*: the button
  is not shown until they exist.
- Airplane mode (it is rfkill for every radio; it comes with the
  settings Network page), and hidden networks.
- The Bluetooth row of the sound panel and everything in
  [Bluetooth audio](../spec/sound.md#bluetooth-audio).
- An on-screen display for volume keys.

## Guide-level explanation

```toml
[[bar.blocks]]
type = "network"            # ▂▄▆█ HomeNet; click: Wi-Fi panel

[[bar.blocks]]
type = "volume"             # 🔊 62%; click: panel, middle: mute, scroll

[sound]
step = 5                    # percent per `volume up` / scroll step

[keys.bindings]
"XF86AudioRaiseVolume" = "volume up"
"XF86AudioLowerVolume" = "volume down"
"XF86AudioMute"        = "volume mute toggle"
"Mod+Shift+w"          = "wifi-panel"
```

- Click the network block: the Wi-Fi panel opens under it. Move the
  pointer to the volume block: the sound panel replaces it.
- `ri3msg sound-panel` opens the sound panel on the focused output,
  with the keyboard.
- With `waybar`, a click action `ri3msg wifi-panel` opens the same
  panel; `[bar] enabled = false` keeps `ri3-status` running for the
  panels.

## Reference-level explanation

- **Blocks:**
  - `network`: signal bars and the network name when connected;
    `connecting…`; `disconnected` in `text-muted`; `Wi-Fi off` in
    `text-muted`. Hidden without a Wi-Fi adapter or without
    NetworkManager.
  - `volume`: an icon and the default output's volume, `muted` in
    `text-muted` when muted. Hidden without a sound server.
  - Default `[[bar.blocks]]` become `network`, `volume`, `battery`,
    `clock` **(proposal)**; hidden blocks take no space.
- **Panels as surfaces:** each open panel is a layer-shell surface of
  `ri3-status` on the `overlay` layer, so it also shows over a
  fullscreen window. It is anchored to the bar's edge and the right
  side; its margins put it under (or above) its block and keep it on
  the output. Keyboard interactivity is `on_demand`.
- **Keyboard focus (proposal):** today an `on_demand` layer gets the
  keyboard only when clicked. `ri3` will also give the keyboard to an
  `on_demand` layer surface on the `top` or `overlay` layer when it
  maps. This is what makes command-opened panels usable without the
  mouse.
- **Closing:** a panel closes when it loses the keyboard. Clicking a
  window or another surface moves the keyboard away, so this is
  "clicking outside". A click on the open panel's own block closes it
  and does not open it again. It stays open while a connection is in
  progress, a password field has text, or a slider is dragged.
- **Commands:** `wifi-panel` and `sound-panel` are new `ri3` commands.
  So are `volume up|down`, `volume mute toggle` and `mic mute toggle`,
  which `ri3-status` carries out with its sound backend. `ri3` passes
  them on as a new `ui` event (`{"event":"ui","action":"sound-panel",
  "output":"DP-1"}`, the focused output). With no client subscribed to
  `ui`, the command fails: `no ri3-status is running`.
- **`[bar] enabled = false`** no longer stops `ri3-status`: it runs
  without bars and serves the panels and sound commands. This changes
  RFC 0002's behaviour; a custom `[bar] command` (such as `waybar`)
  still replaces it, and then the panels are not available.
- **`[sound] step`:** percent, 1–25, default 5. Volume stays within
  0–100 %.
- **Sound backend:** `libpulse` through `libpulse-binding`, on its
  threaded main loop; PipeWire serves this interface. Subscribes to
  sink, source, sink-input and server changes, so the panel and block
  follow changes made elsewhere. The level meter is a peak-detect
  record stream on the default source, open only while the panel is.
- **Wi-Fi backend:** NetworkManager over the system D-Bus with `zbus`.
  It reads `WirelessEnabled`, the first Wi-Fi device, its access points
  and active connection, the IPv4 address and `Connectivity` (for
  "no internet"), and follows their change signals. Saved networks are
  settings connections whose SSID matches. A new secured network is
  joined with `AddAndActivateConnection` and the typed password; failure
  reasons come from the device's state change reason (wrong password,
  no reply, other).
- **Off the UI loop:** each backend runs on its own thread and talks to
  the iced program through channels, as the blocks do.
- **Text in panels:** the bar's font and size; panel width 320 px.

## Dependencies

- `libpulse-binding` (and `libpulse-dev` on the build machine): the
  PulseAudio client library, which PipeWire serves.
- `zbus`: pure-Rust D-Bus, for NetworkManager.
- `iced_audio` 0.17 (built on iced 0.14): the sliders, as the spec
  asks.

## Testing

- **`ri3-core`:** parsing the new commands, `[sound] step`, the `ui`
  event, and the error when no one listens.
- **`ri3-status` unit tests:** the panel rules as a pure state machine
  (open, toggle, hover switch, close on focus loss, stay open while
  busy); panel placement for top and bottom bars and output edges;
  network rows (strongest first, saved before unsaved, at most 8,
  signal bars); block texts; volume steps and limits; NetworkManager
  state reasons to messages.
- **Backends** sit behind traits; the panels are tested with fakes.
- **Smoke test:** headless `ri3` with `ri3-status`: `ri3msg wifi-panel`
  maps a second layer surface that takes the keyboard (seen in the
  tree as layer focus) and `Escape` sent by IPC closes it.
- **Manual checklist:** on a laptop with PipeWire and NetworkManager:
  volume keys, the panels from the bar and from `ri3msg`, hover
  switching, joining a secured network with a wrong and a right
  password, plugging in headphones while the sound panel is open.

## Implementation plan

1. **Commands, `ui` event and panel focus**
   - Status: todo
   - Files: `ri3-core/src/command.rs`, `ri3-core/src/config/`,
     `ri3-core/src/ipc/`, `ri3-wm/src/layers.rs`, `ri3-wm/src/bar.rs`
   - Result: the six commands reach subscribers as `ui` events;
     `[sound] step`; on-demand layers get the keyboard when they map;
     `enabled = false` runs `ri3-status` without bars.
   - Tests: core unit tests; smoke test of the `ui` event.
2. **Panel frame**
   - Status: todo
   - Files: `ri3-status/src/panels/`
   - Result: an empty panel per kind opens, places, switches, closes and
     marks its block, from the bar and from commands.
   - Tests: state machine and placement unit tests; smoke test.
3. **Sound backend and volume block**
   - Status: todo
   - Files: `ri3-status/src/sound/`, `ri3-status/src/blocks/`
   - Result: the volume block and the four sound commands work.
   - Tests: unit tests with a fake backend; manual check.
4. **Sound quick panel**
   - Status: todo
   - Files: `ri3-status/src/panels/sound.rs`
   - Result: the sound panel as in the spec, without the Bluetooth row.
   - Tests: unit tests; manual checklist.
5. **Wi-Fi backend and network block**
   - Status: todo
   - Files: `ri3-status/src/wifi/`, `ri3-status/src/blocks/`
   - Result: the network block follows NetworkManager.
   - Tests: unit tests of the mappings; manual check.
6. **Wi-Fi quick panel**
   - Status: todo
   - Files: `ri3-status/src/panels/wifi.rs`
   - Result: the Wi-Fi panel as in the spec, without airplane mode.
     The guide moves into `readme.md`, the behaviour into `spec/`.
   - Tests: unit tests; manual checklist.

## Open questions

- Panels as `on_demand` layer surfaces that close on focus loss, with
  `ri3` focusing them when they map, instead of `xdg_popup`s with a
  grab: a popup grab needs the serial of a click, which a command or
  key binding does not have. Agreed?
- Should `[bar] enabled = false` keep `ri3-status` running for the
  panels (proposed), or should panels be a program of their own?
- Add `network` and `volume` to the default blocks?
- `libpulse-binding` (a C library) or plain `pactl` subprocesses? The
  library gives live updates and the level meter without parsing.
