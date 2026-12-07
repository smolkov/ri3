# Outputs and input devices

- RFC: 0007
- Status: done
- Spec: [displays](../spec/configuration.md#displays),
  [input devices](../spec/configuration.md#input-devices),
  [workspaces](../spec/workspaces.md),
  [IPC](../spec/architecture.md#ipc)

## Summary

Build the `[output]` and `[input]` config sections. Outputs get their
mode, scale, position, transform and on/off from the config, matched by
connector or by make, model and serial; `[workspace] output` ties
workspaces to them; the `output` command changes them at runtime.
Pointers and touchpads get their libinput settings (tap, natural
scroll, acceleration …) from `[input]`.

## Motivation

Today every display runs its preferred mode at scale 1, placed left to
right by connector name, and every touchpad has libinput's defaults:
tap to click is off and scrolling is not natural. A HiDPI laptop screen
is unreadable, a second monitor cannot be put to the left, and the
config sections the spec describes are accepted and ignored with a
warning.

## Scope

In:

- `[output."<match>"]`: `mode`, `scale`, `position`, `transform`,
  `enabled`, `primary`, as the spec says; matching by make, model and
  serial read from EDID.
- `[workspace] output`.
- Command `output`; IPC `get_outputs` with the new fields, `get_inputs`.
- Fractional scale: `wp_fractional_scale_v1`, scaled rendering.
- `[input."<match>"]` for pointers, touchpads and touch screens.

Out, for later RFCs:

- `adaptive-sync`: accepted with a warning, as today.
- Keyboard layouts per device (`[input."…"] layout`): one keymap for
  the seat stays.
- The settings window's display page and its "Keep these settings?".
- Scaling Xwayland windows sharply: they are drawn scaled up.

## Guide-level explanation

```toml
[output."eDP-1"]
scale = 1.5

[output."Dell Inc. DELL U2720Q 3ZPBZ63"]
mode     = "3840x2160@60"
scale    = 2.0
position = [-1920, 0]       # left of the laptop screen
primary  = true

[workspace]
output = { 1 = "Dell Inc. DELL U2720Q 3ZPBZ63", 9 = "eDP-1" }

[input."type:touchpad"]
tap            = true
natural-scroll = true

[input."Logitech G502"]
accel-profile = "flat"
accel-speed   = -0.3
```

`ri3msg -t get_outputs` lists each display with the name to match it
by; `ri3msg -t get_inputs` lists the input devices.
`ri3msg output eDP-1 scale 2` tries a value until the next `reload`.

## Reference-level explanation

**Matching outputs**

- Make, model and serial come from the EDID (manufacturer name, monitor
  name descriptor, serial descriptor or the serial number). A missing
  part is `Unknown`; the match string is `"<make> <model> <serial>"`.
- An output's settings are merged key by key: `"*"`, then the connector
  table, then the make/model/serial table, each overriding the one
  before, as the spec says.

**Applying**

- Mode, scale, position and transform as the
  [spec](../spec/configuration.md#displays) says. Scale is 1.0 to 4.0,
  rounded to a multiple of 1/120 (the protocol's unit); other values are
  an error with their line.
- Outputs without `position` are placed after the others, left to
  right in connector name order, top-aligned at `y = 0` to the right of
  the rightmost one.
- Overlap is checked against the outputs connected now: `reload`
  rejects the file; at start and on hotplug the later output (by name)
  is moved to the right instead, with a warning.
- A mode the output does not offer: `reload` rejects the file with the
  modes it offers; at start and on hotplug the preferred mode is used,
  with a warning. A mode that fails to set (the driver refuses) falls
  back to the preferred one, logged.
- `enabled = false`: the output is turned off and removed from the
  tree, so its workspaces move, as on unplug. If every output would be
  off, the first by connector name stays on, with a warning.
- `primary`: at start the focus is on it and workspace 1 opens there;
  new outputs never take the focus. When several are primary, the
  first by name wins, with a warning. Without one, the first by name.
- `reload` applies the changes to connected outputs; an unchanged
  output is not touched (no mode set, no flicker).
- `[workspace] output`: as [Workspaces](../spec/workspaces.md) says; the
  value is a connector name or a match string.
- Backends: on a TTY everything applies. In `ri3 --nested` only `scale`
  applies, to the one window output. The headless backend reads its
  outputs from `RI3_HEADLESS_OUTPUTS` (`"A=1920x1080,B=2560x1440"`,
  default one `headless` output) so tests can place several.

**Scale**

- Layout, positions and window sizes are in logical pixels; each
  output is drawn at its scale: borders, title bars, text and the
  cursor too.
- Surfaces get `wl_output.scale` rounded up, and the preferred
  fractional scale through `wp_fractional_scale_v1` with
  `wp_viewporter` (already there). A surface whose buffer scale is
  lower is drawn scaled up.
- `ri3-status`, `ri3-run` and the panels follow the scale they get from
  the protocol; if `iced_layershell` does not use fractional scale,
  they draw at the rounded-up scale and are scaled down.

**`output` command**

- `output <name> mode <mode>`, `scale <s>`, `position <x> <y>`,
  `transform <t>`, `enable`, `disable`, `toggle`. `<name>` is a
  connector name, a match string, or `current` (the focused output).
  The same checks as the config, as command errors.
  "Change a display until the next reload."

**IPC**

- `get_outputs` gains `make`, `model`, `serial`, `match`,
  `enabled`, `primary`, `scale`, `transform`, `current_mode`
  (`{"width","height","refresh"}`, refresh in mHz) and `modes`.
  Disabled outputs are listed with `enabled: false` and no `rect`.
- `get_inputs`: `[{"name": "SynPS/2 Synaptics TouchPad", "type":
  "touchpad", "settings": {...}}]`, with the settings in effect.

**Input devices**

- `[input."<match>"]` where the match is a device name as libinput
  gives it, `"type:pointer"`, `"type:touchpad"`, `"type:touch"`,
  `"type:keyboard"`, or `"*"`. Merged key by key: `"*"`, then the type,
  then the name.
- Keys (all optional; unset means libinput's default):

| Key | Values | For |
|-----|--------|-----|
| `enabled` | bool | all |
| `tap`, `tap-drag`, `tap-drag-lock` | bool | touchpad |
| `natural-scroll` | bool | pointer, touchpad |
| `accel-profile` | `adaptive`, `flat` | pointer, touchpad |
| `accel-speed` | -1.0 to 1.0 | pointer, touchpad |
| `left-handed` | bool | pointer, touchpad |
| `middle-emulation` | bool | pointer, touchpad |
| `disable-while-typing` | bool | touchpad |
| `click-method` | `button-areas`, `clickfinger`, `none` | touchpad |
| `scroll-method` | `two-finger`, `edge`, `on-button-down`, `none` | pointer, touchpad |
| `scroll-factor` | 0.1 to 10.0, applied by `ri3` | pointer, touchpad |

- An unknown key or a value out of range rejects the file. A key the
  device does not support is logged once per device and skipped.
- Settings apply when a device is added and on `reload`.
- `type:touchpad` gets `tap = true` and `natural-scroll = true` by
  default **(proposal)**; everything else keeps libinput's defaults.

## Dependencies

- None new. The draft named `libdisplay-info` for the EDID; built
  instead is a small parser in `ri3-core/src/edid.rs` (base block:
  manufacturer id, product code, serial number, the monitor name and
  serial string descriptors) with the names of about 25 common makers,
  else the three-letter id. It needs no C library, and the names it
  gives are the ones `libdisplay-info` gives for those makers.

## Testing

- **`ri3-core`:** `[output]`, `[input]` and `[workspace] output`
  parsing and errors; merging; mode choice; placement and overlap;
  primary; the `output` command; scale rounding.
- **Smoke tests:** headless with `RI3_HEADLESS_OUTPUTS`: positions,
  scale and transform in `get_outputs`; `enabled = false` moves the
  workspaces; `[workspace] output` and `primary`; `output … disable`
  and `reload` bringing it back; a window's size is logical.
- **Manual:** on a TTY with a laptop and an external monitor: modes,
  positions left and above, scale 1.5 on the laptop (text sharp in
  foot and the bar), rotation, unplug and replug, touchpad tap and
  natural scroll, a mouse with a flat profile; `get_inputs`.

## Implementation plan

1. **Config and pure placement**
   - Status: done
   - Files: `ri3-core/src/config/`, `ri3-core/src/outputs.rs`
   - Result: the sections parse; given outputs and their modes, a pure
     function gives each output's mode, scale, position, transform and
     state, or the errors.
   - Tests: core unit tests.
2. **Applying outputs**
   - Status: done
   - Files: `ri3-wm/src/backend/tty.rs`, `headless.rs`, `state.rs`,
     `ipc.rs`
   - Result: EDID, modes, positions, transform, on/off, primary,
     `[workspace] output`, hotplug and `reload`; `get_outputs` fields.
   - Tests: smoke tests; manual.
3. **`output` command**
   - Status: done
   - Files: `ri3-core/src/command.rs`, `ri3-wm/src/`
   - Result: runtime changes until `reload`; listed in the command panel.
   - Tests: core and smoke tests.
4. **Scale**
   - Status: done
   - Files: `ri3-wm/src/render/`, `handlers.rs`, `state.rs`
   - Result: integer and fractional scale, sharp for clients that
     support it.
   - Tests: smoke test of logical sizes; manual.
5. **Input devices**
   - Status: done
   - Files: `ri3-core/src/config/`, `ri3-wm/src/input.rs`,
     `backend/tty.rs`
   - Result: libinput settings and `get_inputs`. The guide moves into
     `readme.md`, the behaviour into `spec/configuration.md`.
   - Tests: core unit tests; manual.

## Open questions

Answered when the RFC was accepted, with its proposals:

1. Scale is step 4 of this RFC.
2. EDID: a small parser here, with the names of common makers (see
   Dependencies).
3. Touchpads default to `tap` and `natural-scroll` on.
4. `primary` means only the start focus and workspace 1, for now.

## Notes from building

- `click-method = "none"` was dropped: the libinput binding has no such
  method.
- Several `primary` and "every output off" only warn on `reload`; a
  mode not offered and overlaps reject the file.
- `output <name> …` refuses only problems the change itself brings, so
  a display already at a fallback mode can still be changed.
- Clients get `wl_surface.preferred_buffer_scale` and the fractional
  scale of the output their window is on; a new surface gets the
  focused output's until it is shown.
