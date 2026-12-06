# Quick panels

- RFC: 0003
- Status: done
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

Moved into the user documentation: [Quick panels](../readme.md#quick-panels).

## Reference-level explanation

The behaviour built by this RFC is in the spec:

- [Status bar](../spec/status-bar.md): the `network` and `volume`
  blocks, the default blocks, `enabled = false`, and
  [Quick panels](../spec/status-bar.md#quick-panels): surface,
  placement, keyboard, closing, commands.
- [Sound](../spec/sound.md): `[sound] step`, the sound commands, the
  panel as built.
- [Wi-Fi](../spec/wifi.md): the panel as built, failure reasons.
- [IPC](../spec/architecture.md#ipc): `get_sound_config`, the `ui`
  event, `layer_focus` in the tree.

Decisions this RFC made:

- Panels are `on_demand` layer surfaces on the `overlay` layer, not
  `xdg_popup`s, and close when they lose the keyboard. `ri3` gives the
  keyboard to such a surface when it maps.
- A click on a layer surface above windows that never takes the
  keyboard (a bar) leaves the keyboard where it is; a click on the empty
  desktop or a wallpaper takes it away from a panel. So clicking the
  bar's blocks switches and toggles panels, and clicking outside closes
  them, without races between focus loss and the click.
- One panel surface at a time; switching panels on the same output
  keeps it and changes its size and margin.
- iced_layershell sends keys to the surface last clicked and reports
  `Focused` unreliably, so `ri3-status` takes keys from every surface
  and treats any keyboard leave while a panel is open as focus loss.
  The password field is drawn by the panel, not an iced `text_input`.
- Placement and panel height are computed, not measured from layout:
  block edges from text widths (`panels::block_edges`), heights from
  fixed rows. Both are unit tested.
- The volume block reads `VOL 62%` and the mute buttons `VOL` / `MIC`:
  text, like `BAT`, so it needs no icon font.
- Backends: `libpulse` on a threaded main loop, with one worker thread
  owning all state; NetworkManager with blocking `zbus`, one thread for
  signals and one for requests. The panels' logic is pure: keys and
  clicks give requests, tested without a backend.
- `iced` gets the `image-without-codecs` feature, which `iced_audio`'s
  slider needs.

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
- **Smoke test:** headless `ri3` with `ri3-status` and the bar off:
  `ri3msg sound-panel` maps a panel that takes the keyboard (seen as
  `layer_focus` in the tree); the command again closes it. IPC cannot
  send keys, so `Escape` is checked in `ri3 --nested` instead. Without
  `ri3-status` the command fails with `no ri3-status is running`.
- **Manual checklist:** on a laptop with PipeWire and NetworkManager:
  volume keys, the panels from the bar and from `ri3msg`, hover
  switching, joining a secured network with a wrong and a right
  password, plugging in headphones while the sound panel is open.

## Implementation plan

1. **Commands, `ui` event and panel focus**
   - Status: done
   - Files: `ri3-core/src/command.rs`, `ri3-core/src/config/`,
     `ri3-core/src/ipc/`, `ri3-wm/src/layers.rs`, `ri3-wm/src/bar.rs`
   - Result: the six commands reach subscribers as `ui` events;
     `[sound] step`; on-demand layers get the keyboard when they map;
     `enabled = false` runs `ri3-status` without bars.
   - Tests: core unit tests; smoke tests of the `ui` event and of the
     error without `ri3-status`.
2. **Panel frame**
   - Status: done
   - Files: `ri3-status/src/panels/`
   - Result: an empty panel per kind opens, places, switches, closes and
     marks its block, from the bar and from commands.
   - Tests: state machine and placement unit tests; smoke test.
3. **Sound backend and volume block**
   - Status: done
   - Files: `ri3-status/src/sound/`, `ri3-status/src/blocks/`
   - Result: the volume block and the four sound commands work.
   - Tests: unit tests of steps, limits and requests; the backend run
     against this machine's PipeWire (device lists, defaults; a request
     the server confirmed).
4. **Sound quick panel**
   - Status: done
   - Files: `ri3-status/src/panels/sound.rs`
   - Result: the sound panel as in the spec, without the Bluetooth row.
   - Tests: unit tests of keys, dragging and the meter; a screenshot in
     `ri3 --nested`. No microphone on the test machine, so the meter is
     not seen working yet.
5. **Wi-Fi backend and network block**
   - Status: done
   - Files: `ri3-status/src/wifi/`, `ri3-status/src/blocks/`
   - Result: the network block follows NetworkManager.
   - Tests: unit tests of the mappings; the backend run against this
     machine's NetworkManager (current network, address, band, rows).
6. **Wi-Fi quick panel**
   - Status: done
   - Files: `ri3-status/src/panels/wifi.rs`
   - Result: the Wi-Fi panel as in the spec, without airplane mode.
     The guide moves into `readme.md`, the behaviour into `spec/`.
   - Tests: unit tests; in `ri3 --nested`: opening by command and by
     click, hover switching, `Escape`, a click outside, a second click
     on the block. Joining a secured network with a wrong and a right
     password, plugging in headphones and volume keys on a laptop are
     not run yet.

## Open questions

Answered when the RFC was built, with its proposals:

- Panels are `on_demand` layer surfaces that close on focus loss, with
  `ri3` focusing them when they map.
- `[bar] enabled = false` keeps `ri3-status` running for the panels.
- `network` and `volume` are in the default blocks.
- `libpulse-binding`, not `pactl` subprocesses.
