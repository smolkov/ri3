# Wired network in the bar and the Wi-Fi panel

- RFC: 0019
- Status: done
- Spec: [status-bar.md, `network`](../spec/status-bar.md#blocks),
  [wifi.md, Quick panel](../spec/wifi.md#quick-panel),
  [settings.md, Network page](../spec/settings.md)

## Summary

The bar's `network` block and the Wi-Fi quick panel learn about
Ethernet. With a cable connected the block shows `LAN` instead of a
muted `disconnected`, and the panel shows the wired connection above the
Wi-Fi networks.

## Motivation

The block only knows Wi-Fi. On a laptop on a docking station, the cable
carries the traffic and Wi-Fi is idle, so the bar says `disconnected` in
grey while the machine is online. The panel it opens shows nothing about
the cable either. Users read this as "no network".

The NetworkManager listener also passes the `StateChanged` signal of
every device to the Wi-Fi code. A cable that connects or drops while a
Wi-Fi connection is being made can be taken for that connection's
progress or failure.

## Scope

In:

- Reading Ethernet devices from NetworkManager.
- The `network` block's text for a wired connection.
- An Ethernet section in the Wi-Fi quick panel, read-only.
- Only the shown Wi-Fi device's state changes drive Wi-Fi progress and
  failures.

Out:

- The settings Network page (overview, Ethernet switch, VPN, connection
  details, proxy, airplane mode): its own RFC, as `todo.md` says.
- Connecting or disconnecting a cable connection from the panel.
- VPN, bridges, WireGuard and other virtual devices: not shown.
- Systems without NetworkManager: unchanged, the block stays hidden.

## Guide-level explanation

Bar, cable connected (Wi-Fi on or off, connected or not):

```
… LAN   VOL 62%   12:04
```

`LAN` is in the normal text colour. While the cable connection comes up
the block shows `connecting…`, as for Wi-Fi. Without a connected cable
the block shows the Wi-Fi state as today.

Panel, cable connected and Wi-Fi on:

```
┌──────────────────────────────┐
│ Ethernet                     │
│ Wired connection 1  Connected│
│   192.168.1.23 · 1000 Mb/s   │
│──────────────────────────────│
│ Wi-Fi                  [ ●━] │
│ Not connected                │
│──────────────────────────────│
│ ▂▄▆█ HomeNet                 │
│ …                            │
└──────────────────────────────┘
```

On a machine with a cable but no Wi-Fi adapter, the block shows `LAN`
and the panel shows the Ethernet section and "No Wi-Fi adapter".

## Reference-level explanation

### Backend

`ri3_services::wifi::State` gains `wired: Vec<Wired>`:

| Field | Source (NetworkManager D-Bus) |
|-------|-------------------------------|
| `interface: String` | `Device.Interface` |
| `name: Option<String>` | `Id` of `Device.ActiveConnection`, if any |
| `link: Link` | `Device.State`, mapped below |
| `address: Option<String>` | first IPv4 of `Device.Ip4Config` |
| `speed: u32` | `Device.Wired.Speed`, Mb/s, 0 if unknown |

- Devices with `DeviceType` 1 (Ethernet) only.
- A device with state 20 or less (unknown, unmanaged, unavailable, which
  includes "no cable") is left out. So the list holds ports with a cable
  in.
- State mapping: 100 `Connected`; 40 to 90 `Connecting`; anything else
  `Disconnected`.
- Order: connected first, then by interface name.
- `State::default()` and an error while reading: the list is empty.
- `available` keeps its meaning (a Wi-Fi adapter is there).
- `listen` sends `Msg::DeviceState` only for the path of the shown Wi-Fi
  device. The state changes of other devices send `Msg::Changed`, which
  reads the state again.

### Block

`network` block text, first match wins:

1. A wired device is `Connected`: `LAN`, normal level.
2. A wired device is `Connecting` and Wi-Fi is not connected:
   `connecting…`, normal.
3. Wi-Fi as today: `Wi-Fi off`, `connecting…`, bars and name,
   `disconnected`.
4. No Wi-Fi adapter and no wired device: hidden, as today.

With no Wi-Fi adapter and a wired device that is not connected, the
block shows `disconnected` (muted). The click still opens the Wi-Fi
panel.

### Panel

- An Ethernet section above the Wi-Fi section when `wired` is not empty:
  a heading and one row per device, up to 2.
- Each row: the connection name (the interface name if there is none),
  the state (`Connected`, `Connecting…`, `Disconnected`; *No internet*
  as for Wi-Fi, from NetworkManager's connectivity), and, small, the
  IPv4 address and the speed (`1000 Mb/s`) where known.
- The rows can't be selected or clicked: the arrow keys and `Enter`
  move over the Wi-Fi rows as today.
- The Wi-Fi status line only says *No internet* when Wi-Fi itself is
  connected; with only the cable up it says `Disconnected` or *Not
  connected* as today.
- The panel height counts the new rows, so the popup still fits its
  content.

## Testing

- `ri3-services`: unit tests for the state mapping, the order, and
  leaving out states 20 and below (a pure function over device
  properties).
- `ri3-status` block: unit tests for every row of the block table,
  including cable plus Wi-Fi off, cable plus Wi-Fi connected, and cable
  without a Wi-Fi adapter.
- `ri3-status` panel: unit tests that the Ethernet section is there
  with a wired device and not without, that the keyboard skips it,
  and that the height counts it.
- The listener's path filter: unit test of the function that decides
  between `DeviceState` and `Changed`.
- Manual: plug and unplug a cable with Wi-Fi on, off and connected;
  start a Wi-Fi connection while plugging the cable in.

## Implementation plan

1. **Wired devices in the backend**
   - Status: done
   - Files: `ri3-services/src/wifi/{mod,nm}.rs`
   - Result: `State.wired` filled and kept current; `DeviceState`
     only from the Wi-Fi device.
   - Tests: mapping, order, path filter.
2. **`LAN` in the bar**
   - Status: done
   - Files: `ri3-status/src/blocks/network.rs`,
     `spec/status-bar.md`, `readme.md`
   - Result: the block shows the wired state as in the table.
   - Tests: block texts.
3. **Ethernet in the panel**
   - Status: done
   - Files: `ri3-status/src/panels/wifi.rs`, `spec/wifi.md`, `todo.md`
   - Result: the panel shows the wired connection; done.
   - Tests: panel content, keyboard, height.

## Decisions

- Cable and Wi-Fi both connected: the block shows only `LAN`
  (decided 2026-12-09).
- The block text for a connected cable is `LAN` (decided 2026-12-09).
- The Ethernet rows in the panel are read-only; connecting and
  disconnecting a cable belongs to the Network page (decided
  2026-12-09, with the RFC's acceptance).
