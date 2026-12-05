# Sound management UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- Opened from the bar's volume block, from the settings window, or by
  command.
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
  state. Scrolling on it changes the volume; clicking it mutes.
- Commands for key bindings: `volume up`, `volume down`,
  `volume mute toggle`, `mic mute toggle`. The step size is set in the
  config.
- Built with iced as a normal window; volume sliders use `iced_audio`
  widgets. `iced_audio` has no level meter, so the meter is a small
  widget in the shared UI crate. See [UI toolkit](architecture.md#ui-toolkit).
- Audio calls run off the UI loop, so a slow audio server never freezes
  the window.
- **(proposal)** Talks to PipeWire through its PulseAudio interface.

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
