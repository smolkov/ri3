# Softer focus border and mouse warping

- RFC: 0017
- Status: done
- Spec: [`theme.md`](../spec/theme.md) (Colour roles, Overrides),
  [`window-management.md`](../spec/window-management.md) (Borders, focus),
  [`workspaces.md`](../spec/workspaces.md) (switching to another output)

## Summary

Two small changes to how focus looks and feels. The border of the
focused window is drawn softer by default: the accent colour mixed with
the background, not the full accent. And when the focus moves to another
display by a key (switching to a workspace shown there, `focus left`
across the edge, `move … follow`), the mouse pointer jumps along, to the
middle of the newly focused window.

## Motivation

- The focused border is drawn in full `accent` (`#5e9ee6` in
  `ri3-dark`). Next to the dark background it is too bright; it pulls
  the eye away from the window content. A user can set
  `focused-border = "#rrggbb"` today, but then it no longer follows
  the theme.
- With two displays, `Mod+2` moves the focus to workspace 2 on the other
  display, but the pointer stays behind. The next scroll or click lands
  on the old display. i3 solves this with `mouse_warping output`, its
  default; users coming from i3 expect it.

## Scope

In:

- A colour value that mixes a role with the background: `"accent 60%"`.
- New default `focused-border = "accent 60%"`.
- `[windows] mouse-warping = "output" | "none"`, default `"output"`.
- The settings window: the option on the Windows part, the strength as a
  slider on the Appearance page.

Out:

- Warping within one display (i3's `mouse_warping container`): see open
  questions.
- Hiding the pointer while typing.
- Animated or glowing borders.

## Guide-level explanation

```toml
[theme.windows]
focused-border = "accent 60%"   # default: 60 % accent, 40 % background
# focused-border = "accent"     # the bright border of before
# focused-border = "#4a7fb8"    # a fixed colour, as before

[windows]
mouse-warping = "output"        # default; "none" leaves the pointer alone
```

With two displays, workspace 1 on the left and 2 on the right, the
pointer on the left: `Mod+2` focuses workspace 2 and the pointer appears
in the middle of its focused window. `Mod+1` brings it back. On a single
display nothing changes.

## Reference-level explanation

Built; the behaviour is in the spec:

- Mixed colours and the defaults: [Theme](../spec/theme.md), "Colour
  roles".
- Mouse warping: [Mouse warping](../spec/window-management.md#mouse-warping).
- The settings window: [Settings](../spec/settings.md), Appearance page.

## Decisions

The open questions of the draft, answered when it was built:

- The default is 60 %, for every built-in theme; `"accent"` gives the
  bright border back.
- Only the border is softer. `focused-title` keeps the full accent: its
  text is drawn in `background`, which would lose contrast on a mixed
  title.
- `border-width` stays 2.
- A mix always uses the main palette's `background`, also in
  `[theme.bar]`, `[theme.panels]` and `[theme.lock]`: a role there means
  the main palette's colour, so its mix does too. `background` itself
  cannot be mixed.
- `mouse-warping` is `output` by default, as in i3. `container` (warp on
  every focus change) is left for later.
- The pointer goes to the middle of the focused window, border
  included, as in i3; to the middle of the usable area on an empty
  workspace.
- Warping happens after commands from keys and IPC, by comparing the
  focused output before and after; the tree needs no report of its own.

## Testing

- `ri3-core` theme: parsing of `"<role> <n>%"` and the rejected forms,
  the mix at 0, 60 and 100 % and its rounding, the new default in
  `ri3-dark` and `ri3-light`, mixes in `[theme.bar]`.
- `ri3-core` config: `[windows] mouse-warping`, its default and error.
- `ri3-core` style: the warp decision (other output, already inside,
  `none`, an empty rectangle).
- `ri3-settings`: the strength slider and the `mouse-warping` drop-down
  write the right keys.
- No headless test: IPC does not show the pointer. Checked by hand on
  two displays (`todo.md`, Manual tests).

## Implementation plan

1. **Mixed colours and the softer default**
   - Status: done
   - Files: `crates/ri3-core/src/theme/`, `spec/theme.md`, `readme.md`
   - Result: `"accent 60%"` works everywhere a role does; the focused
     border is softer by default.
   - Tests: parsing, mixing, defaults.
2. **Mouse warping**
   - Status: done
   - Files: `crates/ri3-core/src/config/`, `crates/ri3-core/src/tree/`,
     `crates/ri3-wm/src/state.rs`, `spec/window-management.md`,
     `spec/workspaces.md`, `readme.md`
   - Result: the pointer follows the focus to another display.
   - Tests: the decision function, the config.
3. **Settings window**
   - Status: done
   - Files: `crates/ri3-settings/src/pages/appearance.rs`,
     `spec/settings.md`
   - Result: mouse warping as a drop-down; the border strength as a
     slider.
   - Tests: the edits both write.
