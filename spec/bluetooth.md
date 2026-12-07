# Bluetooth management UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- It is the Bluetooth page of the [settings window](settings.md),
  opened by `settings bluetooth` or from the bar's Bluetooth block.
  That page lists everything it shows.
- Turns Bluetooth on and off, and sets whether this computer is
  visible to other devices and under which name.
- **Paired devices:** name, type icon (headphones, keyboard, mouse,
  phone, …), connected or not, and battery level when reported. Each
  can be connected, disconnected, renamed, marked as trusted (connects
  without asking), or removed.
- **Pairing:** *Add device…* walks through putting the device in
  pairing mode, choosing it from a scan, pairing with or without a
  code, and setting it up by kind: a headset or speaker becomes the
  sound device, a keyboard gets a test field. The steps are on the
  Bluetooth page of the [settings window](settings.md).
- Requests from other devices to pair or connect appear as a prompt
  that the user accepts or rejects.
- Shows why pairing or connecting failed, such as a wrong PIN, the
  device out of range, or no reply.
- Audio devices link to their settings in the
  [Sound management UI](sound.md#bluetooth-audio).
- The bar's Bluetooth block shows the state: off, on, or connected,
  with the number of connected devices. Hidden when the computer has no
  Bluetooth adapter.
- Commands: `bluetooth on`, `bluetooth off`, `bluetooth toggle`,
  `bluetooth connect <device>`, `bluetooth disconnect <device>`.
- Calls run off the UI loop, so a slow scan or pairing never freezes
  the window.
- Talks to BlueZ over D-Bus, through the `ri3-services` crate. While
  the settings window is open it is BlueZ's default pairing agent, so
  the prompts of devices that pair appear on its Bluetooth page; with
  the window closed, BlueZ refuses such requests.

Built so far ([RFC 0009](../rfcs/0009-wifi-bluetooth-sound-settings.md)):
the Bluetooth page with pairing. The bar's Bluetooth block, the
`bluetooth` commands, sending files and the pairing popup in
`ri3-status` come later.
