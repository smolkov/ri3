# Settings UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- A window for options people change often: displays, keyboard layout,
  appearance, idle and lock times.
- Opened by the `settings` command, from the command panel or a key
  binding. `settings <page>` opens it on one page, such as
  `settings display` or `settings network`. If the window is already
  open, it is focused and switches to that page.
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
- **Keys page:**
  - **Modifier:** picks what `Mod` means: `Super`, `Alt`, or another
    modifier. All bindings that use `Mod` follow at once.
  - **Bindings list:** every binding of the current mode, in groups:
    *Windows*, *Workspaces*, *Panels*, *Sound*, *Programs*, *Other*.
    Each row shows the keys, the command, and its description from the
    command registry. Bindings that differ from the defaults are
    marked *changed*; ones the user added are marked *custom*.
  - **Search:** filters the list by keys, command or description.
    Typing `Super+Shift+P` finds the binding on those keys.
  - **Mode switch:** a drop-down above the list shows the bindings of
    another mode, such as `resize`. Modes can be added, renamed and
    removed.
  - **Changing keys:** clicking a row's keys starts recording. The
    next key combination pressed becomes the new binding. `Escape`
    cancels and `Backspace` clears it. While recording, `ri3` passes
    the keys to the settings window instead of running their
    bindings.
  - **Changing the command:** the command field offers completion from
    the command registry, with the same argument choices as the
    [command panel](panels.md#command-panel). An unknown command is
    marked next to the field and is not saved.
  - **Adding and removing:** *Add binding* adds an empty row to fill in.
    Removing a default binding writes it with an empty command, as in
    [Keys](configuration.md#keys), so it stays removed after updates.
  - **Conflicts:** when new keys are already used in the same mode,
    the page shows which binding has them. The user can *Replace* it,
    which unbinds the other one, or *Cancel*. Keys the compositor
    reserves, such as VT switching (`Ctrl+Alt+F1`…), cannot be bound.
  - **Release bindings:** a checkbox per row runs the command when the
    key is let go (`--release`).
  - **Reset:** each changed row has a *Reset* button that brings back
    its default. *Reset all* brings back every default after a
    confirmation.
  - **Default bindings:** a switch for `default-bindings`. Turning it
    off asks for confirmation and warns if no binding would be left to
    open a terminal, the command panel, or exit.
  - **Cheat sheet:** *Show all keys* opens a printable overview of
    every binding, grouped as above.
- **Keyboard page:**
  - **Layouts:** a list of keyboard layouts with their variants, added
    from a searchable list of XKB layouts and ordered by dragging. The
    first is the default. A preview shows the selected layout's keys.
  - **Switching layouts:** picks the key combination for `layout next`
    from common choices (`Alt+Shift`, both `Shift` keys, `Caps Lock`) or
    records one. A choice that clashes with a binding on the Keys page
    shows that binding.
  - **Options:** common XKB options as switches, such as *Caps Lock as
    Escape*, *Caps Lock as Ctrl* and *Compose key*. Other options can be
    typed in.
  - **Repeat:** sliders for repeat delay and rate, with a test field to
    try them.
  - **Num Lock** on at start, as a switch.
  - **Per device:** when more than one keyboard is connected, a
    drop-down picks one, and its own layout and options can be set.
- Both pages write the `[keys]` and `[keyboard]` sections. See
  [Keys](configuration.md#keys). A change applies as soon as it is
  made, with no `reload` needed.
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
- **(later)** Has an Agent page for the AI agent's provider, model,
  permissions and history. See [Agent](agent.md#settings). Not shown
  until the agent exists.
- Except for the Network page, changes apply at once and are written
  back to the config file, and everything the window sets can also be
  set in the config by hand.
- A normal iced window. See [UI toolkit](architecture.md#ui-toolkit).
