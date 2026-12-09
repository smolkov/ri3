# Wi-Fi management UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- It is the Wi-Fi page of the [settings window](settings.md), opened by
  `settings wifi`, from the [quick panel](#quick-panel), or from the
  Network page. That page lists everything it shows; this file holds
  the parts the quick panel shares with it.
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
  connecting, or connected with signal strength; `LAN` while a cable is
  connected (see [`network`](status-bar.md#blocks)). Clicking it opens
  the [quick panel](#quick-panel).
- Network calls run off the UI loop, so a slow scan or connect never
  freezes the window.
- Talks to NetworkManager over the system D-Bus (decided in
  [RFC 0003](../rfcs/0003-quick-panels.md)). `iwd` is the alternative
  for systems without NetworkManager, not built.

Built so far ([RFC 0003](../rfcs/0003-quick-panels.md),
[RFC 0009](../rfcs/0009-wifi-bluetooth-sound-settings.md)): the network
block, the quick panel without airplane mode, and the Wi-Fi page of the
[settings window](settings.md) with hidden, enterprise and saved
networks. The NetworkManager client is in the `ri3-services` crate.
[RFC 0019](../rfcs/0019-wired-network-in-bar-and-panel.md) added the
wired ports to the block and the panel.

- The panel scans when it opens. A new secured network is joined with
  the typed password as WPA-PSK; if joining fails, the connection made
  for it is removed again, so a wrong password is not saved.
- Failure reasons: *Wrong password* (no secrets, supplicant
  disconnect), *No reply from the network* (timeouts, DHCP failure, not
  found), else *Could not connect*.
- *No internet* is NetworkManager's connectivity below full.
- Only state changes of the Wi-Fi device shown drive a connection's
  progress and failure; a cable that comes up or drops meanwhile does
  not.

## Quick panel

A small popup for the things people do most often, without opening the
full Wi-Fi window.

```
┌──────────────────────────────┐
│ Ethernet                     │
│ Wired connection 1  Connected│
│   192.168.1.23 · 1000 Mb/s   │
│──────────────────────────────│
│ Wi-Fi                  [ ●━] │
│ ▂▄▆█ HomeNet     Connected   │
│      192.168.1.23 · 5 GHz    │
│──────────────────────────────│
│ ▂▄▆█ HomeNet          ✓      │
│ ▂▄▆_ Office           🔒     │
│ ▂▄__ Café-Guest              │
│ ▂___ Neighbour-5G     🔒     │
│──────────────────────────────│
│ ✈ Airplane mode       [━○ ]  │
│ ⟳ Scan        All settings…  │
└──────────────────────────────┘
```

- **Opening:** click the bar's network block, or run
  `wifi-panel`. Where it opens, and how it shares the bar with the
  other quick panel, is in [Quick panels](status-bar.md#quick-panels).
  It has no default key; one can be bound in the config.
- **Ethernet:** with a cable in, a section above the Wi-Fi status: the
  heading *Ethernet* and up to 2 wired ports, connected first. Each
  shows the connection name (the interface name without one), its
  state (*Connected*, *Connecting…*, *Disconnected*, or *No internet*
  as for Wi-Fi), and small, the IPv4 address and link speed
  (`1000 Mb/s`) where known. The rows are read-only: they can't be
  clicked, and the keyboard skips them. Connecting and disconnecting a
  cable is on the settings Network page.
- **Status at the top:**
  - A switch turns Wi-Fi on and off.
  - The current network's name, signal strength and state:
    connected, connecting, no internet, or disconnected. *No internet*
    only when Wi-Fi itself is connected, not for a connected cable.
  - The IP address and band (2.4, 5 or 6 GHz), shown small.
- **Networks:**
  - Up to 8 networks from the last scan, strongest first. Each row
    shows signal bars, the name, a lock for secured networks, and a
    check mark on the current one.
  - Saved networks come before unsaved ones of the same strength.
  - Clicking a saved or open network connects to it.
  - Clicking a secured network that isn't saved opens a password
    field inline in its row. `Enter` connects; `Escape` cancels.
  - Clicking the current network disconnects from it, after a
    confirmation in the row.
- **Bottom row:**
  - An airplane-mode switch, the same one as on the settings Network
    page.
  - *Scan* runs a new scan.
  - *All settings…* opens the Wi-Fi page of the settings window and
    closes the popup.
- **Feedback:** a connection in progress shows a spinner in its row. A
  failure shows the reason in the row, such as a wrong password or no
  reply. The bar block changes at the same time.
- **Keyboard:** the arrow keys move between rows, `Enter` acts on the
  selected row, and `Escape` closes the popup.
- **Closing:** `Escape`, clicking outside, or clicking the block again
  closes it. It stays open while a connection is in progress or a
  password field has text.
- **No Wi-Fi hardware:** the panel shows the Ethernet section if a
  cable is in, "No Wi-Fi adapter" and the
  *All settings…* button, which opens the settings Network page instead.
- **Build:** iced and `iced_layershell`, as a layer-shell popup on the
  overlay layer, sized to its content (320 px wide); see
  [Quick panels](status-bar.md#quick-panels). It uses the
  same network backend as the Wi-Fi window, and calls run off the UI
  loop. It follows the [theme](theme.md).
