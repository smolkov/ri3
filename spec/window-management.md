# Window management

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- Each output shows one of the 10 [workspaces](workspaces.md).
- A workspace holds a tree. A split container places its children in one
  of four layouts: horizontal, vertical, tabbed, stacked.
- A new window opens next to the focused one, in the focused split.
- Windows can be floating: placed above the tree, moved and resized with
  the mouse or keys.
- A window can be fullscreen on its output.
- Focus moves by direction (`focus left`) or by click. Focus follows the
  mouse is a config option, off by default.
- Rules in the config match windows by app id, title or class and set
  where they open, whether they float, and their size.

## Focus and move keys

Focus and movement use the vi keys `h`, `j`, `k`, `l`. The arrow keys
do the same, for users who do not use vi.

| Keys | Command | Does |
|------|---------|------|
| `Mod+h` / `Mod+Left` | `focus left` | Focus the container to the left. |
| `Mod+j` / `Mod+Down` | `focus down` | Focus the container below. |
| `Mod+k` / `Mod+Up` | `focus up` | Focus the container above. |
| `Mod+l` / `Mod+Right` | `focus right` | Focus the container to the right. |
| `Mod+Shift+h` / `Mod+Shift+Left` | `move left` | Move the focused container left. |
| `Mod+Shift+j` / `Mod+Shift+Down` | `move down` | Move the focused container down. |
| `Mod+Shift+k` / `Mod+Shift+Up` | `move up` | Move the focused container up. |
| `Mod+Shift+l` / `Mod+Shift+Right` | `move right` | Move the focused container right. |
| `Mod+a` | `focus parent` | Focus the split that holds the focused container. |
| `Mod+Shift+a` | `focus child` | Focus back down into the split. |
| `Mod+space` | `focus mode toggle` | Switch focus between tiled and floating windows. |

**Focus by direction:**

- Picks the nearest container in that direction on the screen, not in
  the tree, so focus goes where the user looks.
- In a tabbed or stacked split, `left`/`right` (tabbed) or `up`/`down`
  (stacked) move between its tabs.
- At the edge of an output, focus moves to the neighbouring output in
  that direction, if there is one. Otherwise it wraps to the other side
  of the workspace; the config option `focus.wrap` (`true` by default)
  turns this off.
- Focus on a floating window moves between floating windows by their
  position.

**Move by direction:**

- Swaps the container with its neighbour in a split of the same
  direction. At the end of a split, the container leaves it and goes
  into the parent split, as in i3.
- At the edge of an output, the container moves to the neighbouring
  output's visible workspace.
- A floating container moves by 20 pixels instead; the step is set in
  the config.

**Changed defaults:** i3 uses `j`, `k`, `l`, `;`. `ri3` uses the vi keys
`h`, `j`, `k`, `l`, so `Mod+h` is no longer *split horizontal* as in
i3. Split bindings move to `Mod+b` (`split horizontal`) and `Mod+v`
(`split vertical`).
