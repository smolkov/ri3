# ri3

A tiling Wayland compositor in Rust, a drop-in replacement for i3. See
[`spec/`](spec/readme.md) for what it does and [`rfcs/`](rfcs/readme.md)
for how it is built.

## Status bar

`ri3` starts its own bar, `ri3-status`, on every output. With no
`[bar]` section in `~/.config/ri3/config` it shows at the top:

```
 1  2  3   resize   foot — ~/ws/ri3          BAT 87%   Sat 06 Dec 14:05
```

```toml
[bar]
enabled  = true             # false: no built-in bar (use waybar)
position = "top"            # or "bottom"
height   = 26               # pixels
font     = "Inter 10"       # family and size in points

[[bar.blocks]]
type     = "command"
command  = "curl -s 'wttr.in/?format=%t'"
interval = 600              # seconds
on-click = "xdg-open https://wttr.in"

[[bar.blocks]]
type = "battery"

[[bar.blocks]]
type   = "clock"
format = "%a %d %b %H:%M"
```

- Click a workspace to switch to it; scroll over the workspaces for the
  next or previous one.
- A `command` block shows the first line its command prints. Exit
  status 33 shows it in the warning colour, 34 as critical.
- `ri3msg reload` applies a changed `[bar]` at once.
- If the bar crashes, `ri3` starts it again.

All options: [`spec/status-bar.md`](spec/status-bar.md).
