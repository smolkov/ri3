# Screenshots

- RFC: 0022
- Status: done
- Spec: [screenshots](../spec/screenshots.md);
  [keybindings](../spec/keybindings.md),
  [configuration](../spec/configuration.md),
  [command panel](../spec/panels.md#command-panel),
  [architecture, Commands](../spec/architecture.md#commands),
  [agent, Default rules](../spec/agent.md#default-rules)

## Summary

A `screenshot` command takes a picture of an area selected with the
mouse, of the focused window, or of a whole output, and copies it to the
clipboard or saves it as a PNG file. `ri3` does it itself, without
another program.

## Motivation

- There is no way to take a screenshot: `grim` needs `wlr-screencopy`,
  which `ri3` does not offer.
- `ri3` draws the screen and owns the clipboard, so it can do both
  without a protocol, and the picture stays in the clipboard without a
  program that keeps it there.

## Scope

In: the `screenshot` command, selecting with the mouse, clipboard and
file, default keys, a `[screenshot]` section.

Out: video; drawing on the picture; a delay; screenshots of the lock
screen; a *Screenshot* page in the settings window; `wlr-screencopy` or
`ext-image-copy-capture` for other programs (`grim`, screen sharing
through the portal), which needs an RFC of its own because it lets
programs read the screen.

## Guide-level explanation

The default keys:

| Keys | Takes | Goes to |
|------|-------|---------|
| `Print` or `Mod+Shift+s` | selected area | clipboard |
| `Shift+Print` | selected area | file |
| `Ctrl+Print` | focused output | clipboard |
| `Ctrl+Shift+Print` | focused output | file |
| `Alt+Print` | focused window | clipboard |

`Print` freezes the screen and dims it. Drag with the left button; the
selected area is bright, with its size next to it:

```
░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
░░░░┌──────────────────┐░░░░░
░░░░│  bright area     │░░░░░
░░░░└──────────────────┘░░░░░
░░░░░░░░░░░░░░░640 × 360░░░░░
```

Letting go takes the picture. A click without dragging takes the window
under the pointer; `Enter` takes the whole output; `Escape` or the right
button cancels. A notice then says "Screenshot copied" or
"Screenshot saved: ~/Pictures/Screenshots/2026-12-09-203105.png".

The command panel (`Mod+Shift+p`) has a row for each: type "screenshot".
From a script: `ri3msg screenshot output --file`.

The keys and the place of the files are set in the config:

```toml
[keys.bindings]
"Print" = "screenshot area --both"         # another action on a key
"Mod+p" = "screenshot window --file"       # another key
"Alt+Print" = ""                           # no key

[screenshot]
directory = "~/Pictures/Screenshots"       # where files go
name = "%Y-%m-%d-%H%M%S"                   # their name, without `.png`
```

The keys can also be changed on the *Keys* page of the settings window.

## Reference-level explanation

Moved to the [screenshots spec](../spec/screenshots.md):
[command](../spec/screenshots.md#command),
[keys](../spec/screenshots.md#keys),
[command panel](../spec/screenshots.md#command-panel),
[picture](../spec/screenshots.md#picture),
[selecting](../spec/screenshots.md#selecting),
[clipboard](../spec/screenshots.md#clipboard) and
[file](../spec/screenshots.md#file).

## Dependencies

- `png`: encoding, in pure Rust.
- `chrono`: local time for the name; `ri3-status` uses it already.

`ci/audit.sh` is to pass with both; it does not exist yet (`todo.md`).

## Testing

- `ri3-core`: parsing of the command and `[screenshot]`, with bad
  directories and names; a user binding replacing a default key; every
  registry entry parses, and the default keys match theirs; the selection
  as pure data (drag in every direction, clamping, click, fractional
  scale); file names.
- `ri3-wm`: cutting a picture, also at its edges; PNG decoded again;
  taken names; an unwritable directory leaves no file.
- Smoke tests (headless, where the picture is one colour): files,
  their names and errors; the clipboard read by a Wayland and an X11
  client; `session is locked` while locked.
- Manual, on real screens: area over an open menu; fractional scale and
  a rotated output; two displays; each row of the command panel, which is
  not in the picture; paste into Firefox, GIMP and an X11
  program; `Escape`; a fullscreen video; time to freeze a 4K screen.

## Implementation plan

1. **Whole output and window to a file**
   - Status: done
   - Files: `ri3-core/src/command.rs`, `ri3-core/src/config`,
     `ri3-wm/src/screenshot.rs`, `ri3-wm/src/backend`, `Cargo.lock`,
     `spec/screenshots.md`, `spec/agent.md`
   - Result: `screenshot output --file` and `window --file` work from
     the TTY and nested, also from the command panel.
   - Tests: parsing, cutting, PNG, names, the smoke test.
2. **Clipboard**
   - Status: done
   - Files: `ri3-wm/src/{screenshot,handlers,xwayland}.rs`
   - Result: `--clipboard` and `--both`; Wayland and X11 programs paste.
   - Tests: a screenshot's data read by a Wayland and an X11 client in
     the smoke tests.
3. **Selecting with the mouse**
   - Status: done
   - Files: `ri3-core/src/screenshot.rs`, `ri3-wm/src/screenshot.rs`,
     `ri3-wm/src/input.rs`, `ri3-wm/src/render`
   - Result: `screenshot area`; the default keys; all rows of
     the command panel; the readme.
   - Tests: the selection's unit tests; the manual tests.

## Open questions

None. Decided when built: `Print` copies only, and the screen is frozen
while selecting.
