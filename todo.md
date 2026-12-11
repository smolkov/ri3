# TODO

Tasks and their status. `[x]` is done, `[ ]` is open. A milestone is
built by its RFC ([`rfcs/`](rfcs/readme.md)); open tasks are grouped
by area.

## Milestones

- [x] First implementation (RFC 0001)
- [x] Status bar (RFC 0002)
- [x] Quick panels (RFC 0003)
- [x] Application runner (RFC 0004)
- [x] Command panel (RFC 0005)
- [x] Lock screen (RFC 0006)
- [x] Outputs and input devices (RFC 0007)
- [x] Settings window: Display, Keys, Input and Power pages (RFC 0008)
- [x] Wi-Fi, Bluetooth and Sound settings (RFC 0009)
- [x] Themes (RFC 0010)
- [ ] Desktop background: `[background]` colour or image, on the
      Appearance page (needs an RFC)
- [ ] Network page, with airplane mode (RFC 0020, draft)
- [ ] Date and time page: time zone, automatic time, clock format
      (RFC 0020, draft)
- [ ] Notifications page and do not disturb (RFC 0020, draft)
- [x] Wired network in the bar block and the Wi-Fi panel: `LAN` with a
      cable connected, an Ethernet section in the panel (RFC 0019)
- [x] Screenshots: area selected with the mouse, window or output, to the
      clipboard or a file (RFC 0022)
- [ ] Screenshots: the manual tests of RFC 0022 on real screens (TTY,
      rotated and scaled displays, two displays, paste into programs)
- [ ] Titles of title bars are cut off at a scale above 1:
      `title_element` draws its buffer without a source size
- [ ] Agent and agent panel (`spec/agent.md`, needs an RFC)
- [x] `ri3-tool`: `init` (default config, session), `import` of i3 and sway
      configs, backup, sync between machines (host file), diff, restore
      and setup of the desktop config
      with git, GitHub and GitLab; `doctor`; clap with dynamic shell
      completion (RFC 0011)
- [x] Installation: from source for all users, a Debian package, built
      and published by a release tag (RFC 0012)
- [x] Default config written at the first start of `ri3` when the user
      has none (`spec/configuration.md`, "First start")
- [x] Notices (reload result, startup errors, `notify`) and the session
      dialog on `Mod+Shift+e` (RFC 0013)
- [x] `ri3-tool`: Debian packages in the backup, `backup add` and `backup remove` of
      files, directories and packages (RFC 0014)
- [x] `ri3-tool`: backup settings in their own file, `backup.toml`;
      `doctor config --fix` moves `[backup]` out of the config (RFC 0021)
- [x] `ri3-tool`: `backup list` shows the files and packages in the
      backup; `status` no longer shows files taken with `--allow` as `D`
      (RFC 0023)
- [x] The config file is `config.toml`; an old `config` is renamed once
- [x] Window management improvements: border styles, `[floating]`,
      window rules, the settings window floats (RFC 0015)
- [x] Workspace settings: name, icon, output, layout, labels in the bar (RFC 0016)
- [ ] Workspaces: `exec` per workspace, `floating` per workspace, a
      `rename workspace` command (open questions of RFC 0016; need an RFC)
- [x] Softer focus border and mouse warping to another display (RFC 0017)
- [ ] Move and resize floating windows with the mouse (`Mod` + drag;
      needs an RFC)
- [x] Xwayland, a shared clipboard with X11 programs (VirtualBox), and
      client fullscreen requests (RFC 0018)
- [x] Clipboard tools without a window (`ext-data-control`,
      `wlr-data-control`): a terminal selection copied through `wl-copy`
      no longer flickers the screen and is kept
- [ ] Sharp X11 windows on scaled displays; drag and drop between X11
      and Wayland; keyboard grabs for X11 programs
      (`xwayland-keyboard-grab`) (out of RFC 0018; need an RFC)
- [ ] Notification server (`org.freedesktop.Notifications`) in
      `ri3-status`, drawn like the RFC 0013 notices (RFC 0020, draft)

## Manual tests

- [ ] Wired network on a real machine (RFC 0019): plug and unplug a
      cable with Wi-Fi on, off and connected; the block shows `LAN`,
      `connecting…` or the Wi-Fi state, and the panel's Ethernet section
      follows. Start a Wi-Fi connection while plugging the cable in: it
      neither fails nor succeeds because of the cable.

- [ ] VirtualBox on a real screen (RFC 0018): copy and paste between
      the host and a guest both ways; `Host+F` fullscreen and `Host+C`
      scaled mode fill the display and leave it again; an X11 program
      (`xterm`) types and its menus open where they belong; at scale 1
      and at a fractional scale.

- [ ] Dialogs on a real screen: VS Code's *Open Folder* and message
      dialogs, a portal file chooser (Firefox *Save as*) and a GTK 4
      dialog float centred on their window, without an ri3 border.
- [ ] Focus border and mouse warping on real screens (RFC 0017): the
      softer border in a dark and a light theme; with two displays,
      `Mod+<n>` to a workspace on the other one moves the pointer to
      its focused window, `mouse-warping = "none"` does not.
- [ ] Workspace labels on a real screen (RFC 0016): Nerd Font icons in
      the bar with a Nerd Font `[bar] font`, `min-width`, persistent
      workspaces in `text-muted` on the right output

- [ ] Borders and rules on a real screen (RFC 0015): title bars of
      `normal` windows, `hide-edge-borders`, the settings window
      floating; a file chooser floats over its window; Firefox with a
      primary password set and with the keyring locked; `gpg --sign`
      with `pinentry-gnome3`; the Appearance page drop-downs.

- [ ] Notices and the session dialog on a real screen (RFC 0013): a
      notice and the dialog over a fullscreen video; keys go nowhere
      else while the dialog is open, `Escape` gives the focus back to
      the window; *Suspend*, *Reboot* and *Power off* through logind
      from a TTY session; the bar at the bottom puts notices there.

- [ ] `ri3-tool setup` on a fresh Debian trixie VM installs the listed
      packages through `sudo apt-get` (RFC 0014).

- [ ] Look at the Appearance page and the theme panel on a real screen.
- [ ] `gsettings` colour scheme follows `theme toggle` in a TTY session.
- [ ] Wi-Fi: WPA2, hidden and enterprise networks.
- [ ] Bluetooth: pair headphones, a headset, a speaker, a keyboard and a
      phone.
- [ ] Sound: balance and the test sound; moving apps; an HDMI profile.
- [ ] `ri3-tool init` with GDM (AccountsService `SetSession`), with SDDM
      and with no display manager (the `~/.profile` lines on tty1).
- [ ] `ri3-tool login` and `remote github|gitlab` against real accounts:
      a classic and a fine-grained GitHub token, a GitLab token, a taken
      name, a bad token; the keyring with GNOME Keyring and KeePassXC.
- [ ] `ri3-tool sync` and `setup` over SSH and HTTPS remotes.
- [ ] The release workflow on a first tag `v0.1.0`: the package is
      built, tested and attached to the release.
- [ ] The Debian package on a trixie machine with a new user: the first
      login writes `~/.config/ri3/config.toml`.
- [ ] The Debian package on a trixie machine with GDM: log in to ri3,
      lock the screen, share the screen in a browser; `ci/install.sh`
      the same.

## Settings window

- [ ] Display page: *Identify*.
- [ ] Display page: adaptive sync (`adaptive-sync` loads but does
      nothing).
- [ ] Input page: keep or go back after turning off the last keyboard
      or pointer.
- [ ] Input page: a preview of a layout's keys.
- [ ] Input page: per-device keyboard layouts.
- [ ] Keys page: the cheat sheet (*Show all keys*).
- [ ] Power page: battery, power mode, brightness, suspend and the other
      `(proposal)` keys of `spec/settings.md`.
- [ ] Appearance page: *Import* a theme file through a file dialog.
- [ ] Appearance page: switch light and dark by the time of day or at
      sunset.

## Performance

- [x] Scrolling the settings window is slow on a large screen
      (software drawing of the whole window): the UIs but the bar draw
      with `wgpu`; `ri3` offers `linux-dmabuf`.
- [ ] Check `wgpu` on a real screen: the settings window, the runner
      and the lock screen, on the laptop with Intel and NVIDIA GPUs
      (`RI3_LOG=info` shows the renderer chosen). A start in software
      after a panic is logged as "the GPU renderer failed".
- [ ] How much longer the runner takes to start with `wgpu` (it logs
      its first frame).

## Themes

- [ ] Theme panel: preview when the mouse moves over a row.
- [ ] `[theme.windows] title-bar = false` (loads with a warning).
- [ ] Urgent borders: draw `urgent-border` (needs urgent windows).

## Wi-Fi

- [ ] The *Details* button (with the Network page).
- [ ] *Share*: a QR code and the password.
- [ ] Hotspot.

## Bluetooth

- [ ] *Switch automatically when an app uses the microphone*.
- [ ] Phone switches: audio from the phone, tethering.
- [ ] Sending files.
- [ ] The bar's Bluetooth block.
- [ ] `bluetooth on|off|toggle|connect|disconnect` commands.
- [ ] Pairing popup in `ri3-status` for requests while the settings
      window is closed.

## Sound

- [ ] *Allow louder than 100 %* (proposal).
- [ ] *Switch to new devices* (proposal).

## Config

- [ ] `[[startup]]` `floating`, `restart`, `on-reload` and `delay`
      (load with a warning). `restart` giving up shows an error notice
      (RFC 0013).
- [ ] `[startup-options]` (loads with a warning).

## ri3-tool

- [ ] `import`: turn `bindcode` into the key symbol of the current XKB
      layout (now reported).
- [ ] `diff --apply-check`: compare the live config with what `ri3` has
      loaded (now an "unsupported" error).
- [ ] `diff`: files taken with `backup --allow` are shown as gone, as
      `status` did before RFC 0023.
- [ ] `doctor`: warn when two machines with the same host name write to
      one repository.
- [ ] Backup page in the settings window, `ri3` commands `backup` and
      `backup restore`, and the backup timer (`spec/tool.md`, "Later").

## Tooling

- [x] `ci/check.sh` (format check and `clippy`) and `ci/test.sh`
      (tests), which `AGENTS.md` names.
- [x] `ci/audit.sh`: the dependencies' advisories, licences and sources
      with `cargo-deny`, and its `deny.toml`.
- [x] Harden the pipelines against malicious dependencies (RFC 0024): the
      write token, pinned actions, audit, verifiable releases.
- [ ] RFC 0024, by the owner: the repository settings in
      `spec/security.md`, once CI passes on `main`; then check the first
      Dependabot run and `gh attestation verify` on the next release.
- [ ] Replace `chrono`, which is unmaintained (RUSTSEC-2026-0543; ignored
      in `deny.toml` until 2027-03-10).
- [ ] Update the yanked `owned_ttf_parser` 0.25.1 to 0.25.3 once that is
      seven days old (ignored in `deny.toml` until 2026-12-18).
- [x] Update `serde_json` to 1.0.157 or later (RUSTSEC-2026-0650: a
      stack overflow on untrusted input) and replace the yanked `serde`
      1.0.229, by 1.0.228: 1.0.230 was two days old.
- [x] Pasting more than once from a Wayland program into an X11 window
      (VirtualBox): `smithay` patched in `vendor/`.
- [ ] Remove `vendor/smithay` once a release after 0.7.0 has the fix;
      until then look for its advisories by hand.
- [ ] `dev/rfc-summary.sh`, which `rfcs/template.md` names.

## User

- [x] Dialog window form gpg password is to big and decorated incorrectly