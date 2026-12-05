# Wi-Fi management UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- Opened from the bar's network block, from the settings window, or by
  command.
- Turns Wi-Fi on and off, and shows the current connection: network
  name, signal strength and IP address.
- Lists networks found by a scan with signal strength and security,
  strongest first. Scans again when opened and on request.
- Connects to a network, asking for a password when needed. Connects to
  a hidden network by name.
- Lists saved networks; forgets one, or sets whether it connects
  automatically.
- Shows why a connection failed, such as a wrong password or no reply
  from the network.
- The bar's network block shows the state: off, disconnected,
  connecting, or connected with signal strength.
- Built with iced as a normal window. See [UI toolkit](architecture.md#ui-toolkit).
- Network calls run off the UI loop, so a slow scan or connect never
  freezes the window.
- **(proposal)** Talks to NetworkManager over D-Bus. `iwd` is the
  alternative for systems without NetworkManager.
