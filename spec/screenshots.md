# Screenshots

Part of the [ri3 specification](readme.md). Built by
[RFC 0022](../rfcs/0022-screenshots.md).

`ri3` takes pictures of an area, a window or an output itself, and
copies them to the clipboard or saves them as PNG files. A notice says
what became of one. Other programs cannot read the screen: no protocol
for that is offered.

## Command

`screenshot [area|window|output] [--clipboard|--file|--both]`

- Defaults: `area`, `--clipboard`. Two destinations at once, or an
  unknown word, is a parse error.
- `window` is the focused window's content, without `ri3`'s border and
  title bar, as it shows on the screen: what covers it is in the
  picture. `output` is the focused output.
- `area` answers when the selection opens; `window` and `output` when
  the picture is taken. Later errors (encoding, writing) are notices.
- Errors: `session is locked`; `no window is focused`; `a screenshot is
  already being selected`; `cannot read the screen: <reason>`.
- A headless `ri3` draws nothing: its picture is the theme's background
  colour, which lets tests check the rest.
- The agent's default rules deny `ri3_command(screenshot *)`, or the
  denied `screenshot` tool could be got around.

## Keys

| Keys | Takes | Goes to |
|------|-------|---------|
| `Print` or `Mod+Shift+s` | selected area | clipboard |
| `Shift+Print` | selected area | file |
| `Ctrl+Print` | focused output | clipboard |
| `Ctrl+Shift+Print` | focused output | file |
| `Alt+Print` | focused window | clipboard |

- These are default bindings like any other:
  `[keys.bindings]` replaces or removes each one,
  `default-bindings = false` removes all, and a binding can run
  `screenshot` with any arguments.
- The keys while selecting (`Enter`, `Escape`) are fixed.

## Command panel

- The command registry has one entry per action, so the panel lists
  them, each with a description, and runs them without more typing:
  `screenshot area`, `screenshot area --file`, `screenshot window`,
  `screenshot window --file`, `screenshot output` and
  `screenshot output --file`. `--both` can be typed.
- The row shows its key as for other commands: `Print` (`screenshot`)
  and `screenshot area --clipboard` are the same command.
- The panel is not in the picture. It closes after running the command,
  which may be too late, so `ri3` leaves the panel's surface
  (`ri3-commands`) out of a screenshot asked for over IPC. One taken
  with a key shows it.
- `window` takes the window that had the focus before the panel opened.

## Picture

- The picture is what the output shows, in physical pixels: 1920 × 1080
  logical at scale 2 gives 3840 × 2160. The pointer is not in it.
- `ri3` draws the output's elements off screen and reads the pixels
  back. `area` does this for every output when it opens: that is the
  frozen image, and the result is cut out of it. So menus and tooltips
  stay in the picture, and it shows the moment the key was pressed.
- The other parts (cutting, PNG, file) need no renderer. PNG encoding
  and writing run in a thread, never on the event loop.

## Selecting

- While it is open all keys and pointer events go to the selection: no
  bindings run and no window gets input. `Ctrl+Alt+F<n>` still switches
  the virtual terminal. Windows keep running behind the frozen image.
- It is drawn above everything: the frozen image, 50 % black outside
  the area, a 1 pixel border in `accent`, the size in physical pixels.
  Before dragging, the window under the pointer is the bright area.
- A drag stays on the output it began on; the pointer beyond its edge
  selects up to the edge. Edges are rounded to physical pixels.
- A drag of less than 4 logical pixels both ways is a click: it takes
  the window under it, or the output where there is none.
- It is cancelled, with everything freed and no notice, by `Escape`, the
  right button, locking, switching the virtual terminal, the screens
  turning off, and any output added, removed or changed.

## Clipboard

- `ri3` offers the clipboard as `image/png` and keeps the PNG until
  another program sets it. The primary selection does not change.
- Wayland programs, clipboard tools (`wl-paste`) and X11 programs can
  all read it. Each read is written by a thread, so a slow reader
  cannot hold up the session; a reader that closes early is not an
  error.
- Xwayland clears only a clipboard that an X11 program set, and gets a
  screenshot from `ri3` instead of from a Wayland client.

## File

- `[screenshot] directory`: absolute, or starting with `~/`; anything
  else rejects the config. Default: `Screenshots` in the user's
  pictures directory (`XDG_PICTURES_DIR` in `user-dirs.dirs`), else
  `~/Pictures/Screenshots`. It is created when missing.
- `[screenshot] name`: a `strftime` format, filled in with the local
  time; default `%Y-%m-%d-%H%M%S`. An empty name, an invalid format or a
  `/` in it rejects the config. `.png` is added.
- When the name is taken, `-2`, `-3` up to `-99` is added, so a name
  without a time works too. An existing file is never overwritten.
- `reload` applies both to the next screenshot.
- Mode `0600`: screenshots may show private things. A file that cannot
  be written completely is removed, and an error notice gives the path
  and reason. With `--both` the clipboard still gets the picture.
