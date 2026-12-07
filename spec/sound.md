# Sound management UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- It is the Sound page of the [settings window](settings.md), opened by
  `settings sound` or from the [quick panel](#quick-panel). That page
  lists everything it shows; this file holds the parts the quick panel
  and the bar share with it.
- Lists output devices (speakers, headphones, HDMI) and input devices
  (microphones), each with its volume and mute state.
- Sets the volume of each device and mutes or unmutes it. Picks the
  default output and the default input.
- Picks a device's profile or port where it has more than one, such as
  analog or HDMI, or headset or high-quality mode.
- Lists applications playing or recording sound, each with its own
  volume and mute, and lets the user move one to another device.
- Shows a live level meter for the default input, so the user can check
  that the microphone works.
- Changes made elsewhere, such as plugging in headphones or another
  program changing the volume, show up at once.
- The bar's volume block shows the default output's volume and mute
  state. Scrolling on it changes the volume, a middle click mutes, and
  a left click opens the [quick panel](#quick-panel).
- Commands for key bindings: `volume up`, `volume down`,
  `volume mute toggle`, `mic mute toggle`. The step size is set in the
  config.
- Volume and balance sliders use `iced_audio` widgets. `iced_audio` has no level meter, so the meter is a small
  widget in the shared UI crate. See [UI toolkit](architecture.md#ui-toolkit).
- Audio calls run off the UI loop, so a slow audio server never freezes
  the window.
- Talks to PipeWire through its PulseAudio interface (`libpulse`,
  decided in [RFC 0003](../rfcs/0003-quick-panels.md)), so changes made
  elsewhere arrive as server events.

Built so far ([RFC 0003](../rfcs/0003-quick-panels.md),
[RFC 0009](../rfcs/0009-wifi-bluetooth-sound-settings.md)): the volume
block, the sound commands, the quick panel without the Bluetooth row,
and the Sound page of the [settings window](settings.md). The sound
client is in the `ri3-services` crate, shared by `ri3-status` and
`ri3-settings`.

```toml
[sound]
step = 5                    # percent per `volume up` / `volume down`
                            # and per scroll step; 1 to 25
```

- `volume up` and `volume down` move the default output's volume by
  `step`, onto the next multiple of `step`, within 0–100 %.
  `volume mute toggle` and `mic mute toggle` mute or unmute the default
  output and input. `ri3-status` carries them out; without it they fail.
- The panel shows the mute buttons as `VOL` and `MIC`, crossed out
  (`VOL×`) when muted, and the device pick as an inline list that opens
  under the device's name.

## Quick panel

A small popup for the sound settings people change most often, without
opening the Sound page of the settings window.

```
┌──────────────────────────────┐
│ Output                       │
│ 🔊 ━━━━━━━━━━━━━●━━━━━  62%  │
│ ▾ Speakers (built-in)        │
│──────────────────────────────│
│ Input                        │
│ 🎤 ━━━━━━━━━●━━━━━━━━━  45%  │
│    ▮▮▮▮▮▯▯▯▯▯▯▯▯▯▯▯          │
│ ▾ Headset mic (Bluetooth)    │
│──────────────────────────────│
│ Firefox      ━━━━━━━●━━  🔊  │
│ Spotify      ━━━━●━━━━━  🔇  │
│──────────────────────────────│
│ 🎧 Headphones    🔋80%  HQ   │
│ All settings…                │
└──────────────────────────────┘
```

- **Opening:** left-click the bar's volume block, or run
  `sound-panel`. Where it opens, and how it shares the bar with the
  other quick panel, is in [Quick panels](status-bar.md#quick-panels).
  It has no default key; one can be bound in the config.
- **Output:**
  - A volume slider for the default output, with the percentage.
  - Clicking the speaker icon mutes or unmutes it.
  - A drop-down picks the default output from the connected devices.
    Changing it moves the playing apps to the new device.
- **Input:**
  - The same controls for the default input: a slider, the microphone
    icon to mute, and a drop-down to pick the device.
  - A small live level meter, so the user sees that the microphone
    picks up sound. It runs only while the panel is open.
- **Apps:** apps that are playing sound now, each with its own volume
  slider and mute. The panel shows up to 5 apps and hides the list
  when no app is playing. Apps that are only recording are not listed
  here.
- **Bluetooth:** when a Bluetooth audio device is connected, a row
  shows its name, battery level, and a toggle between *HQ* (high
  quality) and *Headset* mode, as in [Bluetooth audio](#bluetooth-audio).
- *All settings…* opens the Sound page of the settings window and
  closes the popup.
- **Live updates:** changes made elsewhere, such as a media key,
  plugging in headphones, or another program, show in the panel at
  once.
- **Scrolling:** over a slider, scrolling changes that slider by the
  configured step. Elsewhere in the panel it changes the output volume,
  as on the bar block.
- **Keyboard:**
  - `Tab` moves between controls.
  - The arrow keys change the selected slider or pick from a
    drop-down.
  - `m` mutes the selected device or app.
  - `Escape` closes the popup.
- **Closing:** `Escape`, clicking outside, or clicking the block again
  closes it. It stays open while a slider is being dragged.
- **No sound:** without a sound server the panel shows "Sound service
  not running", with a server but no output device "No output device";
  either way with *↻ Restart sound* (also `Enter`), which runs
  `systemctl --user restart wireplumber pipewire pipewire-pulse`. That
  fixes a sound card PipeWire could not open when it started. While it
  runs the panel shows "Restarting sound…" and stays open; when the
  sound comes back the controls appear. If it has not come back 8
  seconds after the command ended, the panel shows "Still no sound after
  a restart" with *Try again*; if the command fails, "Restart failed"
  and its reason. The sound backend keeps trying to connect every 2
  seconds, so it finds a server started later.
- **No default device in the list:** when the default input is not a
  microphone (such as an output's monitor, which the list leaves out),
  the input shows "▾ Choose a microphone" to pick one; the same for
  outputs.
- **Build:** iced and `iced_layershell`, as a layer-shell popup on the
  overlay layer, sized to its content (320 px wide); see
  [Quick panels](status-bar.md#quick-panels). The sliders are
  `iced_audio` widgets, the same as on the Sound page. It uses the
  same audio backend, calls run off the UI loop, and it follows the
  [theme](theme.md).

## Bluetooth audio

- Bluetooth headphones, speakers and headsets appear in the device
  lists like any other device, marked with a Bluetooth icon and their
  battery level when the device reports it.
- Paired audio devices that are not connected are listed under the
  connected ones, with a *Connect* button, so the user need not open
  the [Bluetooth UI](bluetooth.md) to use them.
- **Profile:** a switch between *High quality* (A2DP, output only) and
  *Headset* (HFP, output and microphone, lower quality). When an app
  starts recording from a Bluetooth headset's microphone, the profile
  changes to *Headset* and changes back when recording stops. This
  automatic switch is a config option, on by default.
- **Codec:** shows the codec in use (SBC, AAC, aptX, LDAC, …) and lets
  the user pick another one the device supports.
- When a Bluetooth audio device connects, it becomes the default output
  (and input, in *Headset* profile). When it disconnects, sound goes
  back to the previous default, and playing apps move with it. This is
  a config option, on by default.
- PipeWire handles Bluetooth audio; the Sound UI only shows and changes
  its settings.
