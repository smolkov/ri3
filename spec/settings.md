# Settings UI

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- A window for options people change often: displays, keyboards,
  mice and touchpads, theme and background, power, idle and lock
  times.
- **Pages:** Appearance, Display, Keys, Input, Power, Network, Wi-Fi,
  Bluetooth, Sound, and **(later)** Agent. A list on the left of the window
  switches between them.
- Opened by the `settings` command, from the command panel or a key
  binding. `settings <page>` opens it on one page, such as
  `settings display` or `settings network`. If the window is already
  open, it is focused and switches to that page.
- The command registry has `settings` and one entry per built page
  (`settings display`, `settings keys`, `settings input`,
  `settings keyboard`, `settings mouse`, `settings touchpad`,
  `settings power`, `settings wifi`, `settings bluetooth`,
  `settings sound`), each with its own description, so the command
  panel finds a page by name or by what it sets, such as "resolution",
  and the Keys page describes a binding to one. A page not built yet
  is not listed; `settings <page>` on it says it is not built yet.
- **Appearance page:** the theme, its colours, and the desktop
  background. `settings appearance` opens it.
  - **Theme:**
    - A grid of every theme: the built-in ones, then the files in
      `themes/`, sorted by name. Each is shown as a small preview of a
      window, the bar and a panel, with its name. The current theme is
      marked; a theme file that fails to load is shown with its error
      and cannot be picked.
    - Clicking a theme applies it everywhere at once and writes
      `[theme] name`, as `theme <name> save` does.
    - **Light and dark:** two drop-downs pick the themes `theme toggle`
      switches between (`[theme] light` and `[theme] dark`), each
      listing the themes of its kind, with a button that toggles now.
      **(proposal, later)** A choice *Switch
      automatically*: *Never* (default), *At set times* (two times of
      day, `[theme] light-at` and `dark-at`), or *Sunset and sunrise*
      for a location typed in as latitude and longitude, so nothing is
      looked up over the network (`[theme] location`).
    - **Manage themes:** the buttons act on the current theme.
      *Duplicate* copies its palette to a new file in `themes/`, named
      `<name>-copy`, and applies the copy to edit it; *Rename* and
      *Delete* work on theme files only, never on built-in themes.
      Deleting asks first and switches to the default. **(later)**
      *Import* copies a `.toml` theme file chosen in a file dialog into
      `themes/`, after checking that it loads. *Open folder* opens
      `themes/` with `xdg-open`, creating it if needed.
    - A button opens the [theme panel](panels.md#theme-panel) for a
      quick switch.
  - **Colours:**
    - Edits the eight palette colours: clicking a colour opens its hex
      field and sliders for hue, saturation and lightness. A preview
      beside them shows a window's border and title bar, the bar and a
      panel in the new colours; *Apply* applies them everywhere,
      *Revert* goes back to the colours in use. A note warns when
      `text` on `background` or `surface`, or `text-muted` on
      `background`, has a contrast below 4.5:1; it does not stop
      *Apply*.
    - Edited colours are written to `[theme.palette]` in the config,
      which wins over the theme file, as [Theme](theme.md) says. A
      changed colour is marked, with *Reset* to take the theme's.
    - **Overrides:** a collapsed section for `[theme.windows]` (with
      the border width as a slider), `[theme.bar]`, `[theme.panels]`
      and `[theme.lock]`. Each value is *Default*, a palette role picked
      from a list, or its own colour typed in. A role mixed with the
      background (`accent 60%`) shows as its role and the percent.
      *Focused border*, a slider 0 to 100 %, sets how much of its role
      the focused border has (RFC 0017); it keeps the role, writes the
      plain role at 100 % and nothing at the default; it is hidden
      while the border has a colour of its own.
  - **Background (later):** with `[background]`, in an RFC of its own.
    - Warns when text and its background fall below 4.5:1 contrast,
      naming the pair and the part where it is used.
    - *Save as theme* writes the colours to `themes/<name>.toml`, makes
      it the current theme, and removes the edited colours from the
      config.
  - **Windows and text:** border width, whether title bars are shown,
    and the font, picked from the installed fonts with a size.
    - Four drop-downs, built in RFC 0015 and 0017: *Tiled windows* and
      *Floating windows* (`normal`, `pixel`, `none`), *Hide edge
      borders* (`none`, `smart`, `both`) and *Pointer follows the
      focus* (`output`, `none`). They write
      [`[windows]`](window-management.md#borders), leaving out a value
      that is the default, and apply at once. Window rules are edited
      in the config file only.
  - **Workspaces** (RFC 0016): the bar's label format as a drop-down
    (`1: web`, `1 <icon> web`, `1 web`, `web`, `1`; a format the config
    sets otherwise is named), then one row per workspace `1` to `10`
    with fields for name and icon (written on *Enter*), a layout
    drop-down (*default* by the output's shape, `splith`, `splitv`,
    `tabbed`, `stacked`) and an *Always in the bar* switch
    (`persistent`). They write
    [`[workspace.<n>]`](workspaces.md#config) and `[bar.workspaces]
    label`; an empty field or a default value removes the key. Output
    stays on the Display page.
- The settings window opens floating, 900 × 640, centred, by a
  [built-in rule](window-management.md#window-rules).
  - **Background (proposal):** what the desktop shows where no window
    covers it, on every display.
    - **Kind:** *Colour* or *Image*.
    - **Colour:** a colour picker, or a palette role so it follows the
      theme. The default is the theme's `background`.
    - **Image:** picked in a file dialog, or from a grid of the images
      in `$XDG_CONFIG_HOME/ri3/backgrounds/` and
      `/usr/share/backgrounds/`. PNG, JPEG and WebP. *Add* copies an
      image into `backgrounds/` so the config does not point into a
      folder that may go away.
    - **Fit:** *Fill* (cover the display, cropping the edges; default),
      *Fit* (whole image, the rest in the colour), *Center* (unscaled),
      *Tile*, or *Stretch*. Each choice shows a small picture.
    - **Per display:** a switch *Same on every display*. When off, the
      displays are shown as boxes in their layout, as on the Display
      page; clicking one picks its own image, fit and colour,
      written to `[background."<match>"]` with the same matching and
      merging as `[output]`, into the
      [host file](configuration.md#host-file).
    - **(later)** *Slideshow*: a folder and an interval, changing the
      image in order or at random.
    - **Lock screen:** a switch *Use the background on the lock screen*,
      blurred or dimmed as picked (`[lock] background`). Off keeps
      the theme's `background` colour.
    - A missing or unreadable image falls back to the colour, with a
      warning in the log and on this page.
    - Drawn by `ri3` itself under every window, so no other program is
      needed. The image is decoded and scaled off the main loop, once
      per display size, and kept until it or the size changes. With
      `[background] kind = "none"` `ri3` draws nothing, for users who
      run their own background program (such as `swaybg`) as a
      layer-shell client.
  - Config written by this page:

    ```toml
    [theme]
    name     = "ri3-dark"
    light    = "ri3-light"
    dark     = "ri3-dark"
    light-at = "07:00"          # (proposal)
    dark-at  = "19:00"          # (proposal)

    [background]                # (proposal)
    kind  = "image"             # colour, image, none
    image = "~/.config/ri3/backgrounds/hills.jpg"
    fit   = "fill"              # fill, fit, center, tile, stretch
    colour = "background"       # a palette role or a hex colour

    [background."eDP-1"]        # (proposal) one display, matched as [output]
    image = "~/.config/ri3/backgrounds/sea.jpg"

    [lock]
    background = "blur"         # (proposal) none, plain, blur, dim
    ```

    See [Theme](theme.md). The keys marked **(proposal)** move into
    [Theme](theme.md) and [Configuration](configuration.md) when they
    are agreed and built.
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
    scale, rotation and **(later)** adaptive sync.
  - Marks the primary display: the one the bar, runner and new
    workspaces open on first. Written as `primary = true` in its
    `[output]` table.
  - **(later)** "Identify" shows each display's name in large text on
    that display; the settings window cannot draw on other displays, so
    it needs a helper surface from `ri3`.
  - Changes that may leave the screen unreadable (mode, scale, rotation,
    disabling a display) apply at once with the `output` command but ask
    "Keep these settings?" and revert after 15 seconds without an
    answer. Only *Keep* writes them; going back is a `reload`. Closing
    the window goes back too, and if `ri3-settings` dies with a change
    not kept, `ri3` reloads.
  - Position and primary are safe and written at once. A move writes
    the position of every display that is on, so the layout does not
    depend on the automatic placement.
  - Writes `[output."<make> <model> <serial>"]` tables, so the settings
    follow the display across ports. See [Displays](configuration.md#displays).
    They go into the [host file](configuration.md#host-file),
    with `[workspace] output` and `[workspace.<n>] output`.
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
    next key combination pressed becomes the new binding; modifiers
    alone wait for a key. `Escape` cancels. While recording, `ri3`
    passes the keys to the settings window instead of running their
    bindings: the window sends the `record_keys` request, and `ri3`
    answers with one `keys` event. Recording stops when the window
    closes or another page is shown. VT switching keys are taken by
    `ri3` before recording, so they cannot be bound.
  - **Changing the command:** the command field offers completion from
    the command registry, with the same argument choices as the
    [command panel](panels.md#command-panel). An unknown command is
    marked next to the field and is not saved.
  - **Adding and removing:** a row above the list records the keys and
    takes the command of a new binding; *Add binding* writes it.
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
  - **Cheat sheet (later):** *Show all keys* opens a printable overview of
    every binding, grouped as above.
- The Keys page writes the `[keys]` section, keeping the file's own
  spelling of a combination and writing new ones with `Mod`. See
  [Keys](configuration.md#keys). A change applies as soon as it is
  made: the window writes the file and sends `reload`. A new mode gets
  `Escape` → `mode default`, so it can always be left; a mode that
  another binding switches to cannot be removed until that binding
  changes, and renaming a mode renames those bindings too.
- **Input page:** keyboards, mice, touchpads and touch screens on one
  page. `settings input` opens it; `settings keyboard`,
  `settings mouse` and `settings touchpad` open it with that kind
  selected.
  - **Selecting a device:** a list on the left, grouped as
    *Keyboards*, *Mice*, *Touchpads* and *Touch screens*. Each group
    starts with an *All …* entry, then one row per connected device
    with its name as libinput gives it. Groups with no device are
    hidden. The controls on the right apply to the selected entry.
    - *All keyboards* writes `[keyboard]`; *All mice*, *All touchpads*
      and *All touch screens* write `[input."type:pointer"]`,
      `[input."type:touchpad"]` and `[input."type:touch"]`.
    - A device row writes `[input."<device name>"]`, so its settings
      follow the device across ports and plugs. Into the
      [host file](configuration.md#host-file).
    - **Find a device:** pressing a key, moving a pointer or touching a
      touchpad highlights the row of the device that sent it, so two
      mice with similar names can be told apart.
    - Devices that have a table in the config but are not connected are
      listed dimmed under *Not connected*, and their table can be
      removed.
  - **Inherited values:** on a device row, a control that the device
    does not set shows the value it gets from its *All …* entry or from
    `[input."*"]`, marked *inherited*. Changing it sets the value for
    this device only; *Reset* next to it removes the key so it is
    inherited again. The same merge order as in
    [Input devices](configuration.md#input-devices).
  - **Supported controls only:** a control the selected device does not
    support is hidden, such as tap on a mouse or natural scroll on a
    mouse without a wheel. An *All …* entry shows every control of its
    kind. `get_inputs` gives `supported`, the list of keys the device
    supports, so the window does not have to guess.
  - **Enabled:** a switch for every device and *All …* entry.
    **(later)** Turning off the last enabled keyboard, or the last
    enabled mouse or touchpad, asks "Keep these settings?" and reverts
    after 15 seconds without an answer, as on the Display page.
  - **Keyboard:**
    - **Layouts:** a list of keyboard layouts with their variants,
      added from a searchable list of XKB layouts and ordered by
      moving them up. The first is the default. At least one stays.
      **(later)** A preview shows the selected layout's keys.
    - **Switching layouts:** picks the key combination that switches
      to the next layout from common choices (`Alt+Shift`, both `Shift`
      keys, `Caps Lock`), written as an XKB `grp:` option in
      `[keyboard] options`. A choice that clashes with a binding on the
      Keys page shows that binding. Any other combination is a binding
      to `keyboard-layout next` on the Keys page.
    - **Options:** common XKB options as switches, such as *Caps Lock
      as Escape*, *Caps Lock as Ctrl* and *Compose key*. Other options
      can be typed in.
    - **Repeat:** sliders for repeat delay and rate, with a test field
      to try them.
    - **Num Lock** on at start, as a switch.
    - Layouts, switching, options, repeat and Num Lock are set on
      *All keyboards*. **(later)** Layout, variant and options per
      device, once `[input."<device name>"]` supports them; until then
      a keyboard row shows only *Enabled*.
  - **Mouse:**
    - **Pointer speed:** a slider from slow to fast (`accel-speed`,
      -1.0 to 1.0, middle is 0).
    - **Acceleration:** a switch; on is `adaptive`, off is `flat`
      (`accel-profile`), for those who want the pointer to move the
      same distance at any speed.
    - **Primary button:** *Left* or *Right* (`left-handed`).
    - **Natural scrolling:** a switch (`natural-scroll`).
    - **Scroll speed:** a slider (`scroll-factor`, 0.1 to 10.0, default
      1.0).
    - **Middle click by pressing both buttons:** a switch
      (`middle-emulation`).
    - **Scroll by holding a button:** a switch for
      `scroll-method = "on-button-down"`, for trackballs and
      trackpoints.
    - **Test area:** a field that shows clicks of each button, double
      clicks and scrolling, to try the settings at once.
  - **Touchpad:**
    - **Tap to click:** a switch (`tap`), on by default.
    - **Tap and drag:** a switch (`tap-drag`), with **Drag lock**
      (`tap-drag-lock`) below it: lifting the finger during a drag
      does not end it. Both are shown only when tap to click is on.
    - **Click method:** *Bottom areas*: the bottom right corner is a
      right click (`button-areas`); or *Number of fingers*: a click with
      two fingers is a right click, with three a middle click
      (`clickfinger`). Each choice has a small picture.
    - **Scrolling:** *Two fingers*, *Edge* or *Off* (`scroll-method`),
      **Natural scrolling** (`natural-scroll`, on by default) and
      **Scroll speed** (`scroll-factor`).
    - **Pointer speed** and **Acceleration**, as for a mouse.
    - **Disable while typing:** a switch (`disable-while-typing`).
    - **Primary button** and **Middle click by pressing both buttons**,
      as for a mouse.
    - **Test area**, as for a mouse, which also shows taps and the
      number of fingers.
  - **Touch screen:** only *Enabled*. **(later)** Mapping a touch screen
    to a display.
  - **Nested:** in `ri3 --nested` the session around `ri3` owns the
    devices, so the page shows them read-only with a note saying so.
  - Writes `[keyboard]` and `[input."…"]`. See
    [Keys](configuration.md#keys) and
    [Input devices](configuration.md#input-devices). A change applies
    as soon as it is made, with no `reload` needed. An *All …* entry
    left at libinput's defaults writes no keys.
- **Power page:** battery, power mode, brightness, idle times, and what
  the lid and the power button do. `settings power` opens it.
  - **Battery:** shown only when there is one.
    - Each battery with its level, state (*Charging*, *Discharging*,
      *Full*, *Not charging*) and the time until full or empty where
      the system reports it. Several batteries are listed one under the
      other, with the total on top.
    - Whether the power adapter is plugged in.
    - **Health:** the full capacity now against the design capacity,
      as a percentage, and the charge cycles where known.
    - Read from `/sys/class/power_supply`, as the bar's
      [battery block](status-bar.md) does, every 30 seconds and on a
      change of the adapter.
  - **Power mode:** *Power saver*, *Balanced* or *Performance*, from
    `power-profiles-daemon` over D-Bus. Hidden when the daemon is not
    running. Stored by the daemon, not in the `ri3` config.
    **(proposal)** A `power-mode` command (`power-mode next`,
    `power-mode saver` …) for a key binding.
  - **Brightness:** a slider per display with a backlight, such as a
    laptop screen, set through logind's `SetBrightness`, so `ri3` needs
    no root. Not stored in the config: the system keeps the last value.
    Hidden without a backlight. **(later)** External monitors over
    DDC/CI.
  - **Idle and lock:** the times of [Lock screen](lock-screen.md), each
    picked from *1*, *2*, *5*, *10*, *15*, *30* minutes, *1 hour* or
    *Never*, or typed in.
    - **Lock after** writes `[idle] lock`.
    - **Turn screens off after** writes `[idle] screens-off`.
    - **(proposal)** **Suspend after** writes `[idle] suspend`.
    - **Lock before sleep:** a switch for `[lock] before-sleep`.
    - **Lock screen program:** `ri3-lock` or a command typed in, for
      `[lock] command`. *Lock now* tries it.
    - A note under the times when they do not fit together: suspend
      without a lock before it leaves the session open after resume;
      suspend set earlier than lock means lock never runs on idle.
  - **On battery (proposal):** a switch *Use other times on battery*.
    When on, a second set of the times above is shown, written as
    `[idle.battery]`. They apply while the adapter is unplugged and
    each key not set there comes from `[idle]`.
  - **Lid and power button (proposal):** from a TTY, `ri3` takes
    logind's `handle-lid-switch` and `handle-power-key` inhibitors and
    acts itself, so the choices here win over `logind.conf`.
    - **When the lid is closed:** *Suspend* (default), *Lock*,
      *Turn the laptop screen off* or *Do nothing* (`[power] lid`).
    - **When the lid is closed with another display connected:** the
      same choices, default *Turn the laptop screen off*
      (`[power] lid-docked`). The laptop screen is turned off as
      `enabled = false` does, so its workspaces move, and it comes back
      when the lid opens.
    - **When the power button is pressed:** *Suspend*, *Hibernate*,
      *Power off*, *Ask* (default: the
      [session dialog](status-bar.md#session-dialog)) or *Do nothing*
      (`[power] power-button`).
    - *Hibernate* is offered only when logind says the system can
      (`CanHibernate`).
  - **Low battery (proposal):** below `[power] critical-battery`
    percent (default 5) while discharging, `ri3` runs the chosen
    action: *Hibernate* (default where possible, else *Suspend*),
    *Suspend*, *Power off* or *Do nothing*
    (`[power] critical-action`). A panel warns 60 seconds before, and
    plugging in the adapter cancels it.
  - Without logind, the brightness, lid, power button and low battery
    parts are hidden with a note; idle times still work.
  - Config written by this page:

    ```toml
    [lock]
    command      = "ri3-lock"
    before-sleep = true

    [idle]
    lock        = 300
    screens-off = 600
    suspend     = 1800          # (proposal) 0 never

    [idle.battery]              # (proposal) while unplugged
    screens-off = 120
    suspend     = 600

    [power]                     # (proposal)
    lid              = "suspend"      # suspend, lock, screen-off, nothing
    lid-docked       = "screen-off"
    power-button     = "ask"          # suspend, hibernate, poweroff, ask, nothing
    critical-battery = 5              # percent
    critical-action  = "hibernate"    # hibernate, suspend, poweroff, nothing
    ```

    The keys marked **(proposal)** are not in the config yet; they
    move into [Lock screen](lock-screen.md) and
    [Configuration](configuration.md) when they are agreed and built.
- **Network page:**
  - **Overview:** every network device (Wi-Fi, Ethernet, VPN) with its
    state, connection name, IP address and speed where known.
  - **Airplane mode:** one switch that turns off Wi-Fi and Bluetooth
    radios, and turns them back on as they were.
  - **Wi-Fi:** on/off and the current network; *Manage* opens the
    Wi-Fi page.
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
- **Wi-Fi page:** the [Wi-Fi management UI](wifi.md). `settings wifi`
  opens it, and so does *All settings…* in the
  [Wi-Fi quick panel](wifi.md#quick-panel).
  - **Top:** a switch turns Wi-Fi on and off. With more than one Wi-Fi
    adapter, a drop-down picks the one the page shows.
  - **Current connection:** network name, signal bars, band (2.4, 5 or
    6 GHz), security, IP address and link speed, and the state:
    *Connected*, *Connecting…*, *No internet* or *Disconnected*.
    Buttons: *Disconnect*, **(later)** *Details* (the connection details
    of the Network page) and **(proposal)** *Share*, which shows a QR code
    other devices scan to join, and the password after a click.
  - **Available networks:** every network from the last scan,
    strongest first, saved ones before unsaved ones of the same
    strength. Each row shows signal bars, the name, a lock for
    secured networks and the band; one name seen on several bands is
    one row.
    - Clicking an open or saved network connects to it. Clicking a
      secured network that isn't saved opens a password field in its
      row, with a switch that shows the typed text. `Enter` or *Connect*
      connects; *Cancel* closes the field.
    - **Enterprise networks** (WPA2/WPA3 Enterprise) ask for the method
      (*PEAP* or *TTLS*), the user name and password, and optionally a
      CA certificate file. **(later)** *TLS* with a user certificate.
    - A connection in progress shows a spinner in its row; a failure
      shows the reason there, as in [Wi-Fi](wifi.md).
    - Scans when the page opens, every 30 seconds while it is shown,
      and on *Scan*.
    - *Hidden network…* asks for the name, the security (*None*,
      *WPA/WPA2/WPA3 Personal*, *Enterprise*) and the password, and
      connects.
  - **Saved networks:** every network NetworkManager has saved, last
    used first, with a search field when there are more than ten. For
    each one:
    - *Connect automatically*, a switch.
    - *Priority*: networks with a higher one are joined first when
      several are in range.
    - *Metered*: *Yes*, *No* or *Automatic*.
    - **(later)** *Details*: the connection details of the Network page.
    - *Forget*, after a confirmation.
    - Changing a saved network keeps the password NetworkManager
      stores for it. A change polkit refuses shows *Not allowed*.
  - **Hotspot (proposal):** shares this computer's other connection as
    a Wi-Fi network, with a name, a password (generated, can be
    changed) and the band. Turning it on disconnects from Wi-Fi, after
    a confirmation.
  - **Airplane mode (later):** the same switch as on the Network page.
  - **No adapter:** the page shows "No Wi-Fi adapter" and **(later)** a
    link to the Network page. Without NetworkManager it shows
    "NetworkManager is not running".
  - **Wi-Fi off:** the lists are empty and show "Wi-Fi is off" with a
    button to turn it on.
- **Bluetooth page:** the [Bluetooth management UI](bluetooth.md).
  `settings bluetooth` opens it.
  - **Top:** a switch turns Bluetooth on and off. With more than one
    adapter, a drop-down picks the one the page shows.
  - **This computer:** its name as other devices see it, editable.
    **Visible to other devices:** on only while the page is shown, so
    the computer is not left discoverable; a note says so. It is asked
    for 3 minutes at a time and asked again every 2 minutes, so a window
    that dies leaves it visible 3 minutes at most. Leaving the page or
    closing the window turns it off.
  - **My devices:** paired devices, connected ones first, then by name.
    Each row shows the type icon (headphones, keyboard, mouse, phone,
    …), the name, *Connected* or *Not connected*, and the battery level
    when the device reports it.
    - Clicking a row opens it, and clicking it again closes it; an
      arrow at its end shows which. While a device connects or
      disconnects the row says so, and a failure shows the reason in
      the row.
    - The open row shows: the address, the type, the profiles it
      offers (audio, input, file transfer, network), and:
      - *Connect* or *Disconnect*; while it works the button shows
        *Connecting…* or *Disconnecting…* and can't be pressed.
      - *Rename*: a name of the user's own, kept by BlueZ.
      - *Trusted*: connects without asking.
      - *Blocked*: refuses every connection from it.
      - *Sound settings*, for audio devices: opens the
        [Sound page](sound.md#bluetooth-audio) on this device.
      - *Remove*, after a confirmation; it must be paired again to be
        used.
  - **Add a device:** *Add device…* opens a pairing view in the page,
    which walks through four stages: prepare, choose, pair, set up.
    - **Prepare:** a short hint to put the device in pairing mode, by
      kind: *Headphones and speakers: hold the power or Bluetooth
      button until the light blinks*; *Keyboards and mice: press the
      pairing or connect button*; *Phones: open Bluetooth settings on
      the phone*. Bluetooth is turned on if it was off, and the
      computer is visible to other devices while the view is open.
      The hint stays above the list of the next stage, so prepare and
      choose are one view.
    - **Choose:** scanning starts at once and lists nearby devices that
      are not paired yet, as they are found.
      - Each row shows the type icon, the name, the signal strength as
        bars, and the kind in words (*Headphones*, *Speaker*,
        *Headset*, *Keyboard*, *Mouse*, *Game controller*, *Phone*,
        *Computer*, *Other*), from the device's class and the
        services it offers.
      - Sorted strongest first, so the device next to the computer is
        on top; a new device does not move the row under the pointer.
      - A filter above the list: *All*, *Audio*, *Input*, *Phones*,
        *Other*.
      - Unnamed devices are hidden unless *Show unnamed devices* is on;
        they are shown by address.
      - Scanning stops after 60 seconds, when the view is closed, or on
        *Stop*; *Scan again* restarts it. With nothing found, the view
        repeats the hint for pairing mode.
    - **Pair:** clicking a row pairs it, trusts it and connects it, with
      a spinner and the stage in words (*Pairing…*, *Connecting…*).
      *Cancel* stops it.
      - **Codes**, as the device asks:
        - *Confirm*: "Does the device show 123456?" with *Yes* and
          *No*, for phones and computers.
        - *Type on the device*: the PIN shown large, for keyboards,
          with each typed digit marked as the keyboard reports it, and
          "Press Enter on the keyboard".
        - *Enter a PIN*: a field, for old devices; it offers `0000`
          and `1234`, the usual fixed PINs of older headsets and
          speakers.
        - Most headphones, speakers and mice pair with no code.
      - **Failures** with the reason and what to try: *Wrong PIN*;
        *The device did not answer — check that it is in pairing mode
        and close by*; *The device refused — it may be paired with
        another computer; reset it or remove it there*; *Already
        paired* (offers to remove and pair again). *Try again* stays in
        the view.
    - **Set up**, after a device is connected, by kind:
      - **Headphones, headsets and speakers:**
        - *Use for sound now*: on by default; makes it the default
          output, and for a headset with a microphone also the default
          input, as the [Sound page](sound.md#bluetooth-audio) does.
        - *Sound quality*: *High quality* (A2DP, no microphone) or
          *Headset* (HFP, with microphone, lower quality), for devices
          with a microphone. **(later)** *Switch automatically when an
          app uses the microphone*; WirePlumber's own setting applies
          until then.
        - *Test sound* plays a short sound on it, left then right.
        - The codec in use (SBC, AAC, aptX, LDAC …) is shown.
      - **Keyboards:** a test field to type in. Its layout follows the
        Input page, where the new keyboard now has a row.
      - **Mice and game controllers:** "Move the device to try it"; the
        pointer moves, and its row on the Input page lights up.
      - **Phones:** what the phone offers, such as *Audio from the
        phone* (the computer plays the phone's sound) or *Internet*
        (tethering). **(later)** A switch for each where the system
        supports it.
      - **Every device:** its name, editable, and *Connect
        automatically* (trusted), on by default.
      - *Done* closes the view and shows the device in *My devices*;
        *Pair another* goes back to choose.
  - **Reconnecting:** trusted devices connect when they come in range or
    are turned on, and at start of the session. A connected audio
    device follows *Use for sound now* as set on the
    [Sound page](sound.md#bluetooth-audio).
  - **Devices that pair once but connect to several computers**, such as
    headphones with multipoint: *Connect* in *My devices* takes the
    device over; the page does not ask the other computer to let go.
  - **LE Audio (later):** devices that speak Bluetooth LE Audio (LC3)
    are listed and paired like the others; their profile choice comes
    when PipeWire supports it widely.
  - **Requests from other devices** to pair or connect appear in the
    page while it is shown. **(proposal)** While the window is closed,
    `ri3-status`, which always runs, holds the BlueZ pairing agent and
    shows them as a popup with *Accept* and *Reject*; unanswered after
    30 seconds, a request is rejected.
  - **Airplane mode (later):** the same switch as on the Network page.
  - **No adapter:** the page shows "No Bluetooth adapter"; without
    BlueZ, "Bluetooth service is not running". The page
    stays in the list, so the window does not change shape when a
    USB adapter is plugged in.
  - **(later)** Sending and receiving files.
- **Sound page:** the [Sound management UI](sound.md). `settings sound`
  opens it, and so does *All settings…* in the
  [sound quick panel](sound.md#quick-panel).
  - **Output:**
    - **Default output:** a list of the output devices (speakers,
      headphones, HDMI and DisplayPort audio, USB and Bluetooth
      devices), each with its icon and name. A radio button marks the
      default; picking another makes it the default and moves the
      playing apps to it. Monitors of outputs are not listed. The
      controls below are those of the default device.
    - **Volume:** a slider for the default device, 0 to 100 %, with
      the percentage, and a mute button. `volume up`, `volume down`
      and scrolling move it by `[sound] step`.
    - **Above 100 % (proposal):** a switch *Allow louder than 100 %*
      lets the slider go to `[sound] max-volume` (100 to 150, default
      100), marked past 100 % as it may distort.
    - **Balance:** a slider from left to right, centre in the middle,
      for devices with two or more channels. It keeps the volume and
      lowers the other side. A double-click centres it.
    - **Port:** where the device has more than one, such as *Speakers*
      and *Headphones* on one card, a drop-down picks it. A port that
      is not plugged in is marked *unplugged*.
    - **Test:** *Test sound* plays a short sound on each channel in
      turn (*Front left*, *Front right*, …), and its name is shown
      while it plays, to check balance and wiring.
  - **Input:**
    - **Default input:** a list of the microphones and other inputs,
      with the same radio buttons. Picking another moves recording
      apps to it.
    - **Volume** and mute for the selected input, as for outputs, with
      the same switch for above 100 %.
    - **Level meter:** a live meter of the selected input, running only
      while the page is shown, so the user sees that the microphone
      picks up sound.
    - **Port**, as for outputs, such as *Internal microphone* and
      *Headset microphone*.
  - **Devices:** a section per sound card with its **profile** in a
    drop-down, such as *Analog stereo*, *HDMI*, *Analog stereo output
    + input* or *Off*. *Off* frees the card for other programs.
    Bluetooth cards show the profile and codec choices of
    [Bluetooth audio](sound.md#bluetooth-audio).
  - **Apps:**
    - **Playing:** each app that plays sound now, with its icon and
      name, its own volume slider, mute, and a drop-down to move it to
      another output. An app that stops playing leaves the list after
      5 seconds, so the list does not jump.
    - **Recording:** each app that records now, with a microphone icon,
      the input it records from and a drop-down to move it, so the user
      always sees which apps listen.
    - Shown as "No app is playing sound" when empty.
  - **Behaviour:**
    - **Switch to new devices:** when headphones are plugged in or a
      USB or Bluetooth device connects, it becomes the default, and
      unplugging goes back to the one before. A switch, on by default
      (`[sound] follow-new-devices`) **(proposal)**.
    - **Volume step:** a slider for `[sound] step`, 1 to 25 %.
  - **Live updates:** a change made elsewhere, such as a media key,
    plugging in headphones or another program, shows at once.
  - **No sound:** the same messages and *Restart sound* button as the
    [quick panel](sound.md#quick-panel).
  - Devices, defaults, volumes, balance, ports and profiles are stored
    by PipeWire and WirePlumber, not in the `ri3` config, so they stay
    after a restart and other tools see them. Only `[sound]` keys are
    written to the config.
  - **(later)** Renaming devices, hiding a device, mono audio, and
    noise suppression for the microphone.
- Wi-Fi, Bluetooth, sound and the network settings are stored by their
  services (NetworkManager, BlueZ, PipeWire), not in the `ri3` config,
  so other tools see the same settings. Their calls run off the UI
  loop, so a slow scan, connect, pairing or sound server never freezes
  the window.
- **(later)** Has an Agent page for the AI agent's provider, model,
  permissions and history. See [Agent](agent.md#settings). Not shown
  until the agent exists.
- Changes apply at once and are written back to the config file, and
  everything the window writes there can also be set by hand. The
  exceptions are settings other services store: the Network, Wi-Fi,
  Bluetooth and Sound pages (except `[sound]`), and the power mode and
  brightness on the Power page.
- A normal iced window. See [UI toolkit](architecture.md#ui-toolkit).
