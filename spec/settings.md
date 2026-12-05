# Settings UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- A window for options people change often: displays, keyboard layout,
  appearance, idle and lock times.
- **Appearance page:**
  - Picks a theme from the built-in themes and the files in `themes/`,
    each shown as a small preview of a window, the bar and a panel.
    A button opens the [theme panel](panels.md#theme-panel) for a quick switch.
  - Edits the eight palette colours with a colour picker or a hex
    field. A live preview shows borders, the bar and a panel in the new
    colours; *Apply* applies them everywhere.
  - Sets border width, whether title bars are shown, and the font.
  - Warns when text and its background fall below 4.5:1 contrast.
  - *Save as theme* writes the colours to
    `themes/<name>.toml`. See [Theme](theme.md).
- **Display page:**
  - Shows all connected displays as boxes in their real layout and
    size, each labelled with its name and resolution.
  - **Selecting a display:** click its box, or pick it from a list of
    connected displays above the layout. The selected box is
    highlighted and the controls below apply to it.
  - **Position:**
    - Drag the box. Edges snap to neighbours, and overlaps are not
      allowed.
    - Or pick a place next to another display: *left of*, *right of*,
      *above* or *below*, and an alignment: *start*, *center* or *end*.
    - Or type `X` and `Y` in logical pixels.
    - All three ways change the same position, and each shows the
      result of the others at once.
  - **Resolution:** a list of the sizes the display offers, largest
    first, with its native size marked *(recommended)*. A second list
    shows the refresh rates available at the chosen size, highest
    first. Changing the resolution keeps the display's position and
    moves the displays to its right or below so nothing overlaps.
  - Also for the selected display: enable or disable it, and pick
    scale, rotation and adaptive sync.
  - Marks the primary display: the one the bar, runner and new
    workspaces open on first. Written as `primary = true` in its
    `[output]` table.
  - "Identify" shows each display's name in large text on that display.
  - Changes that may leave the screen unreadable (mode, scale, rotation,
    disabling a display) apply at once but ask "Keep these settings?"
    and revert after 15 seconds without an answer.
  - Writes `[output."<make> <model> <serial>"]` tables, so the settings
    follow the display across ports. See [Displays](configuration.md#displays).
- **Network page:**
  - **Overview:** every network device (Wi-Fi, Ethernet, VPN) with its
    state, connection name, IP address and speed where known.
  - **Airplane mode:** one switch that turns off Wi-Fi and Bluetooth
    radios, and turns them back on as they were.
  - **Wi-Fi:** on/off and the current network; "Manage" opens the
    [Wi-Fi management UI](wifi.md).
  - **Ethernet:** each wired port with cable state, link speed and
    connection; a switch to connect or disconnect it.
  - **VPN:** lists VPN connections with a switch each. Adds WireGuard
    by importing a `.conf` file and OpenVPN by importing a `.ovpn`
    file; deletes a VPN connection.
  - **Connection details** for any wired, Wi-Fi or VPN connection:
    - IPv4 and IPv6: automatic (DHCP / SLAAC), manual (address,
      prefix, gateway), or off.
    - DNS servers and search domains, either from the network or set
      by hand.
    - Metered connection: yes, no, or automatic.
    - Connect automatically: yes or no.
    - MAC address: the device's own, random, or fixed per network.
  - **Proxy:** none, manual (HTTP, HTTPS and SOCKS host and port, and
    hosts to bypass), or automatic from a PAC URL. Set per connection,
    since that is how NetworkManager stores it.
  - Invalid input, such as a malformed address, is marked next to the
    field and is not saved.
  - Network settings are stored by the network service, not in the
    `ri3` config, so other network tools see the same settings. Calls
    run off the UI loop.
  - **(proposal)** Uses NetworkManager over D-Bus, as the Wi-Fi UI
    does.
- Has a Sound page that opens the
  [Sound management UI](sound.md), and a Bluetooth page
  that shows Bluetooth on/off and paired devices, and opens the
  [Bluetooth management UI](bluetooth.md).
- Has an Agent page for the AI agent's provider, model, permissions
  and history. See [Agent](agent.md#settings).
- Except for the Network page, changes apply at once and are written
  back to the config file, and everything the window sets can also be
  set in the config by hand.
- A normal iced window. See [UI toolkit](architecture.md#ui-toolkit).
