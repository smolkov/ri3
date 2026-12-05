# Status bar

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- One bar per output, at the top or bottom, set in the config.
- Shows workspaces (clickable), the focused window's title, and blocks.
- A block is a piece of text with an optional icon: clock, battery,
  volume, network, Bluetooth, or the output of a command run on an interval.
- The bar can be turned off to use an external bar.
- Built with iced and `iced_layershell`. See [UI toolkit](architecture.md#ui-toolkit).

## Quick panels

Both quick panels open from the bar, from their block:

| Block | Left click | Middle click | Scroll |
|-------|------------|--------------|--------|
| Network | Opens the [Wi-Fi quick panel](wifi.md#quick-panel). | — | — |
| Volume | Opens the [sound quick panel](sound.md#quick-panel). | Mutes or unmutes the output. | Changes the output volume. |

- **Position:** a panel opens directly under its block, or above it
  when the bar is at the bottom. It is on the output whose bar was
  clicked, and is moved in if it would go past the output's edge.
- **One at a time:** opening one quick panel closes the other, like
  menus in a menu bar. Clicking the open panel's block again closes
  it.
- **Switching by hovering:** while one panel is open, moving the
  pointer onto the other block opens that block's panel in its place,
  without another click.
- **Active block:** the block whose panel is open is drawn in the
  theme's `accent` colour.
- **Commands:** `wifi-panel` and `sound-panel` open the same panels
  from the [command panel](panels.md#command-panel), a key binding or
  a script. They open under the block on the focused output's bar,
  and take keyboard focus so they can be used without the mouse. If that bar is turned off or has no such
  block, they open at the top-right corner of the focused output.
- **External bar:** with the built-in bar turned off, an external bar
  can open the panels by running `ri3msg wifi-panel` or
  `ri3msg sound-panel` on click.
