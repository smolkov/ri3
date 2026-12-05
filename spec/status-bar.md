# Status bar

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- One bar per output, at the top or bottom, set in the config.
- Shows workspaces (clickable), the focused window's title, and blocks.
- A block is a piece of text with an optional icon: clock, battery,
  volume, network, Bluetooth, or the output of a command run on an interval.
- The bar can be turned off to use an external bar.
- Built with iced and `iced_layershell`. See [UI toolkit](architecture.md#ui-toolkit).
