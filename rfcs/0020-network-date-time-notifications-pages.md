# Network, Date and time, and Notifications pages

- RFC: 0020
- Status: draft
- Spec: [settings.md, Network page](../spec/settings.md),
  [status-bar.md, Notices](../spec/status-bar.md#notices) and
  [`clock`](../spec/status-bar.md#blocks),
  [wifi.md, Quick panel](../spec/wifi.md#quick-panel)

## Summary

Three pages in the settings window. **Network** builds the page the
spec already describes: every device, airplane mode, Ethernet, VPN and
connection details. **Date and time** sets the time zone, automatic
time and the bar clock's format. **Notifications** comes with a
notification server in `ri3-status`, so programs' notifications are
drawn like `ri3`'s notices, and sets do not disturb, where they appear,
and which programs may send them.

## Motivation

- The Network page is in the spec and in `todo.md` but not built. A
  wired port, a VPN or a fixed IP address needs `nmcli` today, and the
  Wi-Fi panel's *Airplane mode* row is missing.
- The time zone can only be changed with `timedatectl`, and the clock's
  format only in the config. Travelling with a laptop shows the wrong
  time in the bar.
- No program can show a notification without `mako` or `dunst`
  installed and started by hand. `todo.md` lists the server as needing
  an RFC; its settings need it too.

## Scope

In:

- Network page: overview, airplane mode, Ethernet, VPN (WireGuard and
  OpenVPN), connection details, the panel's airplane-mode row.
- Date and time page over `systemd-timedated`, and the `clock` block's
  format.
- Notification server (`org.freedesktop.Notifications`) in
  `ri3-status`, do not disturb, the Notifications page.

Out:

- Proxy settings (open question 1).
- Region and formats (locale, first day of the week): `localed`, later.
- Automatic time zone from the location (`geoclue`).
- A notification history or centre; sounds; icons and images in
  notifications.
- A polkit agent (open question 4).

## Guide-level explanation

`settings network`, `settings date-time` and `settings notifications`
open the pages; the command panel finds them by "vpn", "ip address",
"time zone", "clock", "do not disturb".

Network page:

```
Airplane mode                                [━○ ]
──────────────────────────────────────────────────
Ethernet   Wired connection 1   Connected   [ ●━]
           192.168.1.23 · 1000 Mb/s        Details…
Wi-Fi      HomeNet              Connected   [ ●━]
           192.168.1.40 · 5 GHz      Manage… Details…
VPN        office (WireGuard)   Off         [━○ ]
                                           Details…
           + Add VPN from a file…
```

Date and time page:

```
Wednesday, 9 December 2026   15:42
Automatic time            [ ●━]   synchronised
Time zone                 Europe/Berlin (CET, +01:00)   Change…
Clock in the bar          (•) 24-hour  ( ) 12-hour
                          [✓] Seconds  [✓] Date
                          Preview: Wed 9 Dec 15:42:07
```

Notifications page:

```
Do not disturb            [━○ ]
  Every day from 22:00 to 07:00   [━○ ]
Position                  Top right ▾
Time on screen            5 s
──────────────────────────────────────────────────
Programs
  Firefox                 [ ●━]   Show while do not disturb [━○ ]
  Thunderbird             [ ●━]   Show while do not disturb [ ●━]
```

```toml
[notices]
position = "top-right"      # top-left, bottom-right, bottom-left
do-not-disturb = false
quiet-hours = "22:00-07:00" # do not disturb every day; "" none

[notices.apps."Firefox"]
enabled = true
urgent-in-quiet = false     # show while do not disturb
```

```sh
ri3msg do-not-disturb toggle   # on, off, toggle
```

## Reference-level explanation

### Network page

As [settings.md, Network page](../spec/settings.md), over the
NetworkManager client of `ri3-services` (`wifi::nm`, which grows into a
`network` module), with these choices:

- **Overview:** one row per Ethernet, Wi-Fi, WireGuard and VPN device
  or connection, as RFC 0019 reads them; bridges, loopback and other
  virtual devices are not shown. Without NetworkManager: "NetworkManager
  is not running".
- **Airplane mode:** on sets NetworkManager's `WirelessEnabled` and
  `WwanEnabled` to false and powers off every BlueZ adapter; the radios
  that were on are kept in `$XDG_STATE_HOME/ri3/airplane`. Off turns
  those back on and deletes the file. It reads as on while all those
  radios are off. No `rfkill` access is needed **(proposal)**.
- **Ethernet switch:** on activates the port's best connection
  (`ActivateConnection` with `/` as connection), off calls
  `Device.Disconnect`.
- **VPN:** a switch per connection of type `vpn` or `wireguard`
  (activate, deactivate). *Add VPN from a file…* opens a file dialog
  over the desktop portal's `FileChooser`, which the Appearance page's
  planned *Import* can then use too:
  - `.conf`: WireGuard, parsed by `ri3` (`[Interface]` `PrivateKey`,
    `Address`, `DNS`, `ListenPort`; `[Peer]` `PublicKey`,
    `PresharedKey`, `Endpoint`, `AllowedIPs`,
    `PersistentKeepalive`) and added with `AddConnection`. An unknown
    key or a bad value names its line and adds nothing.
  - `.ovpn`: `nmcli connection import type openvpn file <path>`
    **(proposal, open question 2)**.
  - *Delete* with a confirmation in the row.
- **Details…:** the connection details of the spec; IPv4 and IPv6
  method (automatic, manual, off), addresses with prefix, gateway, DNS
  servers, search domains, metered, connect automatically, MAC address
  (*device*, *random*, *stable*, or a fixed one). *Save* is enabled
  while every field is valid; it calls `Update` with the secrets kept
  as `wifi::nm` does, then `Reapply` on the device if it is active.
- **Quick panel:** the Wi-Fi panel's *Airplane mode* row as in
  [wifi.md](../spec/wifi.md#quick-panel); "No Wi-Fi adapter" gets
  *All settings…*, which opens this page.
- Polkit refusing a change shows *Not allowed* next to it.

### Date and time page

Over `org.freedesktop.timedate1` (system bus), calls off the UI loop:

- **Now:** date and time, local, updated every second.
- **Automatic time:** `NTP` and `SetNTP`; hidden when `CanNTP` is
  false. Shows *synchronised* or *not synchronised*
  (`NTPSynchronized`).
- **Manual time:** with automatic time off, a date and a time field;
  *Set* calls `SetTime` (microseconds since 1970, absolute).
- **Time zone:** *Change…* opens a search over `ListTimezones`, matched
  on the name and the city part (`Berlin`), each with its offset now.
  `SetTimezone`. Without `timedated`: the zone from `/etc/localtime`,
  read-only, and "timedated is not running".
- **Clock in the bar:** writes `format` of the first `clock` block in
  `[[bar.blocks]]`, or of the default blocks by adding them. Choices
  build the format: 24-hour `%H:%M`, 12-hour `%I:%M %p`, *Seconds*
  adds `:%S`, *Date* puts `%a %-d %b ` in front. A format the choices
  can't make shows *Custom* with the format in a field. A preview shows
  it now.
- The bar's clock follows a new time zone within a second, without a
  restart. chrono's `Local` reads `/etc/localtime` again when it
  changes; a test proves it, and if it does not, `ri3-status` reloads
  the zone when `timedated`'s `Timezone` changes.
- Polkit refusing a change shows *Not allowed*.

### Notification server

In `ri3-status`, on the session bus:

- Takes the name `org.freedesktop.Notifications` without replacing and
  without queueing. If another program has it, the server does not
  run, the page says "Notifications are shown by `<program>`", and it
  tries again when the name is free.
- `GetCapabilities`: `body`, `actions`, `persistence`.
  `GetServerInformation`: `ri3`, `ri3`, version, `1.2`.
- `Notify`: the summary is the title, the body the text (markup
  removed: tags dropped, entities decoded), the app name in front of
  the title in `text-muted`. `replaces_id` updates that notification
  in place. Drawn and stacked as [Notices](../spec/status-bar.md#notices);
  urgency low and normal are `info`, critical is `error` (stays until
  clicked).
- Timeout: `expire_timeout` -1 is `[notices] timeout`, 0 never, else
  its milliseconds, at most 600 s. The pointer holds the timer, as for
  notices.
- Actions: a click runs the `default` action if there is one, else
  closes; up to 3 other actions as buttons under the text.
  `ActionInvoked`, then `NotificationClosed` with reason 2.
- `CloseNotification`; `NotificationClosed` with reason 1 (expired),
  2 (dismissed), 3 (closed by call).
- Limits: summary 200 and body 2 000 characters, cut with "…";
  at most 50 kept notifications per program, older ones dropped.

### Do not disturb and the Notifications page

- `[notices]` gains `position`, `do-not-disturb`, `quiet-hours` and
  `[notices.apps."<app name>"]` with `enabled` and `urgent-in-quiet`
  **(proposal, open question 3)**. They apply to `ri3`'s notices too,
  except that `error` notices from `ri3` always show.
- Do not disturb (the switch, or inside the quiet hours): notifications
  are not shown and are closed with reason 1 at once; critical ones and
  those of programs with `urgent-in-quiet` still show.
- `do-not-disturb on|off|toggle` is a command, so it can be bound to a
  key; it writes the config like the page. A bar block for it is
  later.
- **Programs:** every app name that has sent a notification, kept in
  `$XDG_STATE_HOME/ri3/notification-apps` (one per line, at most 200),
  sorted by name, with the two switches. Switches write
  `[notices.apps."<name>"]`, leaving out defaults.
- *Send a test notification* shows one through the server.

## Dependencies

None new: `zbus` serves the bus and calls the portal.

## Testing

- WireGuard `.conf` parsing: every key, bad lines named, IPv6 peers.
- Connection details: validation of addresses, prefixes and DNS; the
  settings map `Update` gets.
- Airplane mode: which radios are saved and restored (pure function).
- Clock: formats from the choices and back, *Custom*; the time zone
  test with `TZ` and a temporary zone file.
- Time zone search: name and city matching.
- Server: `Notify` with `replaces_id`, timeouts, markup removal,
  urgency to level, actions, close reasons, the limits; on a private
  session bus (`dbus-daemon` in a temporary directory), skipped when it
  is not installed.
- Do not disturb: quiet hours across midnight, critical and
  `urgent-in-quiet`, `ri3` errors always shown.
- Pages: view-model tests for each control, as the other pages.
- Manual: `notify-send` with and without actions, Firefox and
  Thunderbird notifications, `mako` running first; a VPN import of
  each kind; changing the time zone with the bar visible.

## Implementation plan

1. **Network page: overview, Ethernet, airplane mode**
   - Status: todo
   - Files: `ri3-services/src/network/` (from `wifi::nm`),
     `ri3-settings/src/pages/network.rs`, `ri3-status/src/panels/wifi.rs`,
     `spec/settings.md`, `spec/wifi.md`
   - Result: the page lists devices; Ethernet and airplane switches
     work, also in the panel.
   - Tests: airplane save and restore, device rows.
2. **Network page: connection details**
   - Status: todo
   - Files: `ri3-services/src/network/`, `ri3-settings/src/pages/network.rs`
   - Result: *Details…* edits and saves any connection.
   - Tests: validation, settings maps.
3. **Network page: VPN**
   - Status: todo
   - Files: as step 2, `readme.md`
   - Result: VPN switches, import of `.conf` and `.ovpn`, delete.
   - Tests: WireGuard parsing.
4. **Date and time page**
   - Status: todo
   - Files: `ri3-services/src/time.rs`,
     `ri3-settings/src/pages/date_time.rs`, `ri3-status/src/blocks/clock.rs`,
     `spec/settings.md`, `spec/status-bar.md`, `readme.md`
   - Result: time zone, automatic and manual time, clock format.
   - Tests: formats, zone search, the clock following a zone change.
5. **Notification server**
   - Status: todo
   - Files: `ri3-status/src/notifications.rs`, `ri3-status/src/notices.rs`,
     `spec/status-bar.md`, `readme.md`
   - Result: programs' notifications show as notices.
   - Tests: the server tests above.
6. **Do not disturb and the Notifications page**
   - Status: todo
   - Files: `ri3-core` config and command, `ri3-status`,
     `ri3-settings/src/pages/notifications.rs`, `spec/`, `readme.md`,
     `todo.md`
   - Result: the page, quiet hours, per-program switches, the command;
     done.
   - Tests: do-not-disturb rules, config writing.

## Open questions

1. Proxy: NetworkManager stores only *none* or *automatic (PAC URL)*
   per connection, not the manual HTTP/SOCKS proxy the spec describes;
   that would need environment variables and GNOME's `gsettings`.
   **(proposal: leave proxy out; change the spec to say so)**
2. OpenVPN import needs the NetworkManager OpenVPN plugin; running
   `nmcli` for it is simplest. **(proposal: use `nmcli`; hide `.ovpn`
   in the dialog when `nmcli` or the plugin is missing)**
3. Settings for notifications in `[notices]` or in a new
   `[notifications]` table? **(proposal: `[notices]`, since both share
   one look and one place on screen)**
4. Changing the time zone or the time asks polkit, which by default
   wants a password, and `ri3` has no polkit agent; without one the
   page can only show *Not allowed*. **(proposal: a polkit agent in
   its own RFC; until then the page names the missing agent and
   `ri3-tool doctor` warns about it)**
5. `settings date-time` as the page's command name, or `settings time`?
   **(proposal: `date-time`, with "time" and "clock" finding it)**
