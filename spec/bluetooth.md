# Bluetooth management UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- Opened from the bar's Bluetooth block, from the settings window, or
  by command.
- Turns Bluetooth on and off, and sets whether this computer is
  visible to other devices and under which name.
- **Paired devices:** name, type icon (headphones, keyboard, mouse,
  phone, …), connected or not, and battery level when reported. Each
  can be connected, disconnected, renamed, marked as trusted (connects
  without asking), or removed.
- **Pairing:** a *Scan* button lists nearby devices, newest and
  strongest first; unnamed devices are hidden unless asked for.
  Selecting one pairs it. If the device needs a PIN or a confirmation
  code, the UI shows it or asks for it.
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
- Built with iced as a normal window. See [UI toolkit](architecture.md#ui-toolkit).
- Calls run off the UI loop, so a slow scan or pairing never freezes
  the window.
- **(proposal)** Talks to BlueZ over D-Bus.
