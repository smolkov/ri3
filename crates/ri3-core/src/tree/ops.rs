//! Changes to the tree, one per command or compositor event.

use super::style::{self, BorderCommand, Insets};
use super::{
    Border, BorderStyle, Layout, NodeId, NodeKind, Placement, Tree, TreeError, WORKSPACES,
    WindowId, WindowInfo,
};
use crate::geometry::{Direction, Rect};

/// Which workspace a workspace command means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceTarget {
    Number(u8),
    Next,
    Prev,
    BackAndForth,
}

impl WorkspaceTarget {
    /// Parses `3`, `next`, `prev` or `back-and-forth`.
    pub fn parse(s: &str) -> Result<Self, TreeError> {
        match s {
            "next" => Ok(Self::Next),
            "prev" => Ok(Self::Prev),
            "back-and-forth" => Ok(Self::BackAndForth),
            _ => match s.parse::<u8>() {
                Ok(n) if (1..=WORKSPACES).contains(&n) => Ok(Self::Number(n)),
                _ => Err(TreeError::InvalidWorkspace(s.to_owned())),
            },
        }
    }
}

impl Tree {
    // ---- outputs -------------------------------------------------------

    /// A new output. It gets back the workspaces it had before it was
    /// unplugged; the first output also takes every waiting workspace.
    /// Otherwise it shows the lowest free workspace.
    pub fn add_output(&mut self, name: &str, rect: Rect) -> NodeId {
        if let Some(existing) = self.output_by_name(name) {
            self.set_output_rect(existing, rect);
            return existing;
        }
        let first = self.outputs().is_empty();
        let output = self.alloc(
            NodeKind::Output {
                name: name.to_owned(),
                rect,
                usable: None,
                visible: None,
                real: true,
            },
            Layout::SplitH,
        );
        self.attach(output, self.root, None);

        let returning: Vec<NodeId> = self
            .workspaces()
            .into_iter()
            .filter(|&ws| {
                matches!(&self.node(ws).kind,
                    NodeKind::Workspace { home_output: Some(h), .. } if h == name)
                    || (first && self.output_of(ws) == self.fallback)
            })
            .collect();
        let had_focus = returning.iter().any(|&ws| self.is_within(self.focused, ws));
        let mut show = None;
        for ws in returning {
            let was_visible = self.is_visible(ws);
            self.move_workspace_node(ws, output);
            if let NodeKind::Workspace { home_output, .. } = &mut self.node_mut(ws).kind {
                *home_output = None;
            }
            if was_visible || show.is_none() {
                show = Some(ws);
            }
        }
        let show = match show {
            Some(ws) => ws,
            None => {
                let num = self.free_workspace_for(output).unwrap_or(WORKSPACES);
                self.create_workspace(num, output)
            }
        };
        self.show_workspace(show);
        self.fill_empty_outputs();
        if had_focus || first {
            self.set_focus(self.descend(show));
        }
        output
    }

    pub fn remove_output(&mut self, name: &str) -> Result<(), TreeError> {
        let output = self
            .output_by_name(name)
            .ok_or_else(|| TreeError::UnknownOutput(name.to_owned()))?;
        let target = self
            .outputs()
            .into_iter()
            .find(|&o| o != output)
            .unwrap_or(self.fallback);
        let had_focus = self.focused_output() == output;
        let workspaces = self.node(output).children.clone();
        for ws in workspaces {
            if let NodeKind::Workspace { home_output, .. } = &mut self.node_mut(ws).kind {
                *home_output = Some(name.to_owned());
            }
            self.move_workspace_node(ws, target);
            if self.visible_workspace(target).is_none() {
                self.show_workspace(ws);
            }
        }
        self.detach(output);
        self.delete(output);
        if had_focus {
            let ws = self
                .visible_workspace(target)
                .expect("the target output shows a workspace");
            self.set_focus(self.descend(ws));
        }
        Ok(())
    }

    /// Sets the part of the output left by panels; `None` is all of it.
    /// It is cut to the output, and an empty result counts as all of it.
    pub fn set_output_usable(&mut self, output: NodeId, area: Option<Rect>) {
        let full = self.output_rect(output);
        let area = area.and_then(|a| a.intersect(full)).filter(|a| *a != full);
        if let NodeKind::Output { usable, .. } = &mut self.node_mut(output).kind {
            *usable = area;
        }
    }

    pub fn set_output_rect(&mut self, output: NodeId, new: Rect) {
        let old = self.output_rect(output);
        if let NodeKind::Output { rect, usable, .. } = &mut self.node_mut(output).kind {
            *rect = new;
            *usable = None;
        }
        // Floating windows keep their place relative to the output.
        let (dx, dy) = (new.x - old.x, new.y - old.y);
        let floating: Vec<NodeId> = self
            .node(output)
            .children
            .iter()
            .flat_map(|&ws| self.node(ws).floating.clone())
            .collect();
        for f in floating {
            if let NodeKind::Window {
                floating: Some(r), ..
            } = &mut self.node_mut(f).kind
            {
                *r = r.translate(dx, dy);
            }
        }
    }

    /// Moves a workspace node to another output, not visible there.
    fn move_workspace_node(&mut self, ws: NodeId, to: NodeId) {
        let from = self.output_of(ws);
        if let NodeKind::Output { visible, .. } = &mut self.node_mut(from).kind
            && *visible == Some(ws)
        {
            *visible = None;
        }
        self.detach(ws);
        self.attach_workspace(ws, to);
        let (old, new) = (self.output_rect(from), self.output_rect(to));
        let floating = self.node(ws).floating.clone();
        for f in floating {
            if let NodeKind::Window {
                floating: Some(r), ..
            } = &mut self.node_mut(f).kind
            {
                *r = r.translate(new.x - old.x, new.y - old.y);
            }
        }
    }

    /// Gives every real output without a visible workspace one to show.
    fn fill_empty_outputs(&mut self) {
        for output in self.outputs() {
            if self.visible_workspace(output).is_some() {
                continue;
            }
            let ws = match self.node(output).children.first() {
                Some(&ws) => ws,
                None => match self.free_workspace_for(output) {
                    Some(num) => self.create_workspace(num, output),
                    None => continue,
                },
            };
            self.show_workspace(ws);
        }
    }

    /// The nearest output in `dir` from `output`.
    fn output_in_direction(&self, output: NodeId, dir: Direction) -> Option<NodeId> {
        let from = self.output_rect(output);
        self.outputs()
            .into_iter()
            .filter(|&o| o != output)
            .filter_map(|o| {
                let r = self.output_rect(o);
                let gap = dir.gap(&from, &r)?;
                dir.overlaps_across(&from, &r)
                    .then_some((gap, dir.distance_across(&from, &r), o))
            })
            .min()
            .map(|(_, _, o)| o)
    }

    // ---- windows -------------------------------------------------------

    /// A new window opens next to the focused one and takes focus.
    pub fn add_window(&mut self, window: WindowId, info: WindowInfo) -> NodeId {
        self.add_window_placed(window, info, &Placement::default())
    }

    /// A new window opens on workspace `num` (created on the focused output
    /// if needed). On the focused workspace this is [`Tree::add_window`];
    /// elsewhere the window becomes that workspace's focus, while the
    /// user's focus stays where it is.
    pub fn add_window_on(
        &mut self,
        window: WindowId,
        info: WindowInfo,
        num: u8,
    ) -> Result<NodeId, TreeError> {
        if !(1..=WORKSPACES).contains(&num) {
            return Err(TreeError::InvalidWorkspace(num.to_string()));
        }
        let placement = Placement {
            workspace: Some(num),
            ..Placement::default()
        };
        Ok(self.add_window_placed(window, info, &placement))
    }

    /// A new window opens as `placement` says: tiled next to the focused
    /// window or floating, on the focused workspace or another one. On the
    /// focused workspace, or with `focus`, it takes the focus; elsewhere it
    /// becomes that workspace's focus while the user's focus stays. A
    /// workspace number out of range is ignored.
    pub fn add_window_placed(
        &mut self,
        window: WindowId,
        info: WindowInfo,
        placement: &Placement,
    ) -> NodeId {
        if let Some(existing) = self.window_node(window) {
            return existing;
        }
        let border = placement.border.map(|style| Border { style, width: None });
        let id = self.alloc(
            NodeKind::Window {
                id: window,
                info,
                floating: None,
                border,
            },
            Layout::SplitH,
        );
        let focused_ws = self.focused_workspace();
        let ws = match placement.workspace.filter(|n| (1..=WORKSPACES).contains(n)) {
            Some(num) if num != self.workspace_num(focused_ws) => match self.find_workspace(num) {
                Some(ws) => ws,
                None => self.create_workspace(num, self.home_of(num, self.focused_output())),
            },
            _ => focused_ws,
        };
        let takes_focus = ws == focused_ws || placement.focus;
        if takes_focus && let NodeKind::Workspace { fullscreen, .. } = &mut self.node_mut(ws).kind {
            *fullscreen = None;
        }
        if placement.floating {
            let rect = self.floating_rect(id, ws, placement);
            if let NodeKind::Window { floating, .. } = &mut self.node_mut(id).kind {
                *floating = Some(rect);
            }
            self.attach_floating(id, ws);
        } else {
            self.insert_tiled(id, ws);
        }
        if takes_focus {
            self.set_focus(id);
        } else {
            self.bump(id, true);
        }
        id
    }

    /// Makes the tiled `window` float as `placement` says, with its border:
    /// a window that turns out to be a dialog after it was placed, when it
    /// gets a parent or becomes modal (`spec/window-management.md`,
    /// "Floating windows"). A floating window, or a placement that does
    /// not float, changes nothing.
    pub fn float_placed(
        &mut self,
        window: WindowId,
        placement: &Placement,
    ) -> Result<(), TreeError> {
        let id = self.window_node(window).ok_or(TreeError::NotAWindow)?;
        if !placement.floating || self.is_floating(id) {
            return Ok(());
        }
        let was_focused = self.focused == id;
        let ws = self.workspace_of(id);
        let old_parent = self.detach(id).ok_or(TreeError::NotAWindow)?;
        self.cleanup(old_parent);
        if let NodeKind::Window { border, .. } = &mut self.node_mut(id).kind
            && let Some(style) = placement.border
        {
            *border = Some(Border { style, width: None });
        }
        let rect = self.floating_rect(id, ws, placement);
        if let NodeKind::Window { floating, .. } = &mut self.node_mut(id).kind {
            *floating = Some(rect);
        }
        self.attach_floating(id, ws);
        if was_focused {
            self.set_focus(id);
        }
        Ok(())
    }

    /// Floating window `window` got a fixed size, or another one. The
    /// `first` time it is placed as if it had opened with it, with the
    /// border of `placement` unless it has its own; later it keeps its
    /// centre. Nothing happens to a tiled window.
    pub fn refit_floating(
        &mut self,
        window: WindowId,
        placement: &Placement,
        first: bool,
    ) -> Result<(), TreeError> {
        let id = self.window_node(window).ok_or(TreeError::NotAWindow)?;
        if first
            && let NodeKind::Window {
                border,
                floating: Some(_),
                ..
            } = &mut self.node_mut(id).kind
            && border.is_none()
            && let Some(style) = placement.border
        {
            *border = Some(Border { style, width: None });
        }
        let ws = self.workspace_of(id);
        let rect = self.floating_rect(id, ws, placement);
        let area = self.output_usable(self.output_of(ws));
        if let NodeKind::Window {
            floating: Some(current),
            ..
        } = &mut self.node_mut(id).kind
        {
            *current = if first {
                rect
            } else {
                let size = (rect.width, rect.height);
                style::place(size, style::Position::Center, area, Some(*current))
            };
        }
        Ok(())
    }

    /// The rectangle, border included, of window `id` floating on `ws`:
    /// its size from `placement`, `[floating]` or the window, clamped by
    /// `[floating]`, and placed by `placement.position`.
    fn floating_rect(&self, id: NodeId, ws: NodeId, placement: &Placement) -> Rect {
        let output = self.output_of(ws);
        let area = self.output_usable(output);
        let base = placement
            .preferred
            .unwrap_or((area.width / 2, area.height / 2));
        let (w, h) = self.options.floating.clamp(placement.size, base, area);
        let (w, h) = placement
            .min_size
            .map_or((w, h), |(mw, mh)| (w.max(mw), h.max(mh)));
        let insets = self.insets(id, true, false);
        let outer = (
            w + insets.left + insets.right,
            h + insets.top + insets.bottom,
        );
        let parent = placement
            .parent
            .and_then(|p| self.window_node(p))
            .filter(|&p| self.contains(p) && self.output_of(p) == output)
            .and_then(|p| self.layout(output).rects.get(&p).copied());
        style::place(outer, placement.position, area, parent)
    }

    /// The border style and width window `id` is drawn with, floating or
    /// tiled: its own, else `[windows]`'s and the theme's.
    pub fn border_of(&self, id: NodeId, floating: bool) -> (BorderStyle, i32) {
        let own = match self.get(id).map(|n| &n.kind) {
            Some(NodeKind::Window { border, .. }) => *border,
            _ => None,
        };
        let default = if floating {
            self.options.floating_border
        } else {
            self.options.border
        };
        let style = own.map_or(default, |b| b.style);
        let width = own
            .and_then(|b| b.width)
            .unwrap_or(self.options.border_width)
            .clamp(0, style::MAX_BORDER_WIDTH);
        (style, width)
    }

    /// The decoration around window `id`. In a tabbed or stacked split a
    /// `normal` window has its tab as title, so it draws a border only.
    pub(super) fn insets(&self, id: NodeId, floating: bool, in_tabs: bool) -> Insets {
        let (style, w) = self.border_of(id, floating);
        match style {
            BorderStyle::Normal if !in_tabs => Insets {
                left: w,
                top: self.options.title_height,
                right: w,
                bottom: w,
            },
            BorderStyle::Normal | BorderStyle::Pixel => Insets {
                left: w,
                top: w,
                right: w,
                bottom: w,
            },
            BorderStyle::None => Insets::default(),
        }
    }

    /// `border normal|pixel [<n>]|none|toggle` on the focused window.
    pub fn set_border(&mut self, command: BorderCommand) -> Result<(), TreeError> {
        let cur = self.focused;
        let floating = self.is_floating(cur);
        let (style, _) = self.border_of(cur, floating);
        let NodeKind::Window { border, .. } = &mut self.node_mut(cur).kind else {
            return Err(TreeError::NotAWindow);
        };
        *border = Some(match command {
            BorderCommand::Set(style) => Border { style, width: None },
            BorderCommand::Pixel(n) => Border {
                style: BorderStyle::Pixel,
                width: Some(n.clamp(0, style::MAX_BORDER_WIDTH)),
            },
            BorderCommand::Toggle => Border {
                style: style.next(),
                width: border.and_then(|b| b.width),
            },
        });
        Ok(())
    }

    /// Puts a detached node into `ws`'s tiling, after the workspace's most
    /// recently focused tiled window, or at the end.
    fn insert_tiled(&mut self, id: NodeId, ws: NodeId) {
        let anchor = if self.workspace_of(self.focused) == ws && !self.is_floating(self.focused) {
            self.focused
        } else {
            self.descend_tiled(ws)
        };
        let anchor_node = self.node(anchor);
        if anchor_node.is_window() {
            let parent = anchor_node.parent.expect("window has a parent");
            let index = self.index_in(anchor, parent) + 1;
            self.attach(id, parent, Some(index));
        } else {
            self.attach(id, anchor, None);
        }
    }

    fn index_in(&self, child: NodeId, parent: NodeId) -> usize {
        self.node(parent)
            .children
            .iter()
            .position(|&c| c == child)
            .expect("child of parent")
    }

    /// A window closed. Focus goes where it went before that window.
    pub fn remove_window(&mut self, window: WindowId) -> Result<(), TreeError> {
        let id = self
            .window_node(window)
            .ok_or(TreeError::UnknownWindow(window))?;
        let ws = self.workspace_of(id);
        let ancestors = self.ancestors(id);
        let parent = self.detach(id).expect("window has a parent");
        self.delete(id);
        self.cleanup(parent);
        if !self.contains(self.focused) {
            let alive = ancestors
                .into_iter()
                .find(|&a| self.contains(a))
                .expect("the workspace survives");
            self.set_focus(self.descend(alive));
        }
        self.remove_if_unused(ws);
        Ok(())
    }

    fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = self.node(id).parent;
        while let Some(c) = cur {
            out.push(c);
            cur = self.node(c).parent;
        }
        out
    }

    pub fn set_window_info(&mut self, window: WindowId, new: WindowInfo) -> Result<(), TreeError> {
        let id = self
            .window_node(window)
            .ok_or(TreeError::UnknownWindow(window))?;
        if let NodeKind::Window { info, .. } = &mut self.node_mut(id).kind {
            *info = new;
        }
        Ok(())
    }

    /// Focuses a window, for a click or an activation request.
    pub fn focus_window(&mut self, window: WindowId) -> Result<(), TreeError> {
        let id = self
            .window_node(window)
            .ok_or(TreeError::UnknownWindow(window))?;
        self.set_focus(id);
        Ok(())
    }

    /// Focuses the workspace shown on `output`, for a click on an empty
    /// output or the pointer entering it.
    pub fn focus_output(&mut self, output: NodeId) {
        if self.focused_output() == output {
            return;
        }
        if let Some(ws) = self.visible_workspace(output) {
            self.set_focus(self.descend(ws));
        }
    }

    // ---- focus ---------------------------------------------------------

    /// `focus <dir>`: the nearest container on screen in that direction.
    /// In a tabbed or stacked container it moves between tabs first.
    pub fn focus_direction(&mut self, dir: Direction) {
        let cur = self.focused;
        let ws = self.workspace_of(cur);
        if self.fullscreen_of(ws).is_some() {
            return;
        }
        if let Some(target) = self.tab_neighbour(cur, dir) {
            self.set_focus(self.descend(target));
            return;
        }
        if self.is_floating(cur) {
            if let Some(target) = self.floating_neighbour(cur, dir) {
                self.set_focus(target);
            }
            return;
        }

        let layouts = self.layout_all();
        let Some(from) = layouts.iter().find_map(|(_, l)| l.rects.get(&cur).copied()) else {
            return;
        };
        // Candidates: visible tiled windows, and empty visible workspaces.
        let mut candidates = Vec::new();
        for (output, l) in &layouts {
            for f in l.frames.iter().filter(|f| !f.floating) {
                if !self.is_within(f.node, cur) {
                    candidates.push((f.node, f.rect));
                }
            }
            let ws = self
                .visible_workspace(*output)
                .expect("output shows a workspace");
            if self.node(ws).children.is_empty() && ws != cur {
                candidates.push((ws, self.output_rect(*output)));
            }
        }
        // Nearest first; among equally near ones, the most recently focused.
        let best = candidates
            .iter()
            .filter_map(|&(n, r)| {
                let gap = dir.gap(&from, &r)?;
                let across = if dir.overlaps_across(&from, &r) { 0 } else { 1 };
                Some(((across, gap, self.recency(n)), n))
            })
            .min()
            .map(|(_, n)| n);
        if let Some(target) = best {
            self.set_focus(target);
            return;
        }
        if self.options.focus_wrap {
            let output = self.output_of(cur);
            let back = dir.opposite();
            let farthest = candidates
                .iter()
                .filter(|&&(n, _)| self.output_of(n) == output)
                .filter_map(|&(n, r)| {
                    let gap = back.gap(&from, &r)?;
                    dir.overlaps_across(&from, &r).then_some((
                        gap,
                        -dir.distance_across(&from, &r),
                        n,
                    ))
                })
                .max()
                .map(|(_, _, n)| n);
            if let Some(target) = farthest {
                self.set_focus(target);
            }
        }
    }

    /// Sorts nodes by how recently they were focused: smaller is more
    /// recent. It is the node's position in each focus list from the root
    /// down.
    fn recency(&self, id: NodeId) -> Vec<usize> {
        let mut key = Vec::new();
        let mut child = id;
        while let Some(parent) = self.node(child).parent {
            let pos = self.node(parent).focus.iter().position(|&c| c == child);
            key.push(pos.unwrap_or(usize::MAX));
            child = parent;
        }
        key.reverse();
        key
    }

    /// The next tab in `dir` within the nearest tabbed (left/right) or
    /// stacked (up/down) container around `id`.
    fn tab_neighbour(&self, id: NodeId, dir: Direction) -> Option<NodeId> {
        let wanted = match dir {
            Direction::Left | Direction::Right => Layout::Tabbed,
            Direction::Up | Direction::Down => Layout::Stacked,
        };
        let mut child = id;
        while let Some(parent) = self.node(child).parent {
            let p = self.node(parent);
            if matches!(p.kind, NodeKind::Output { .. }) {
                return None;
            }
            if p.layout.axis() == dir.axis() && p.children.contains(&child) {
                let i = self.index_in(child, parent) as isize;
                let j = if dir.is_forward() { i + 1 } else { i - 1 };
                let next = usize::try_from(j)
                    .ok()
                    .and_then(|j| p.children.get(j).copied());
                match (p.layout == wanted, next) {
                    (true, Some(n)) => return Some(n),
                    // A plain split with a neighbour: the screen search finds it.
                    (false, Some(_)) => return None,
                    _ => {}
                }
            }
            child = parent;
        }
        None
    }

    fn floating_neighbour(&self, id: NodeId, dir: Direction) -> Option<NodeId> {
        let ws = self.workspace_of(id);
        let rect_of = |n: NodeId| match self.node(n).kind {
            NodeKind::Window {
                floating: Some(r), ..
            } => r,
            _ => Rect::default(),
        };
        let from = rect_of(id);
        let (fx, fy) = from.center();
        self.node(ws)
            .floating
            .iter()
            .copied()
            .filter(|&n| n != id)
            .filter_map(|n| {
                let (x, y) = rect_of(n).center();
                let (along, across) = match dir {
                    Direction::Left => (fx - x, (fy - y).abs()),
                    Direction::Right => (x - fx, (fy - y).abs()),
                    Direction::Up => (fy - y, (fx - x).abs()),
                    Direction::Down => (y - fy, (fx - x).abs()),
                };
                (along > 0).then_some((along, across, n))
            })
            .min()
            .map(|(_, _, n)| n)
    }

    /// `focus parent`.
    pub fn focus_parent(&mut self) {
        let cur = self.focused;
        if self.node(cur).is_workspace() {
            return;
        }
        let parent = self.node(cur).parent.expect("has a parent");
        if self.node(parent).is_workspace() && self.node(parent).children.len() <= 1 {
            return;
        }
        if !self.is_floating(cur) {
            self.set_focus(parent);
        }
    }

    /// `focus child`.
    pub fn focus_child(&mut self) {
        if let Some(&child) = self.node(self.focused).focus.first() {
            self.set_focus(child);
        }
    }

    /// `focus mode toggle`: between tiled and floating windows.
    pub fn focus_mode_toggle(&mut self) {
        let ws = self.focused_workspace();
        let want_floating = !self.is_floating(self.focused);
        let node = self.node(ws);
        let target = node
            .focus
            .iter()
            .copied()
            .find(|c| node.floating.contains(c) == want_floating);
        if let Some(t) = target {
            self.set_focus(self.descend(t));
        }
    }

    // ---- moving --------------------------------------------------------

    /// `move <dir>`: see `spec/window-management.md`, Move by direction.
    pub fn move_direction(&mut self, dir: Direction) -> Result<(), TreeError> {
        let cur = self.focused;
        if self.node(cur).is_workspace() {
            return Err(TreeError::NothingFocused);
        }
        let ws = self.workspace_of(cur);
        if self.fullscreen_of(ws).is_some() {
            return Ok(());
        }
        if self.is_floating(cur) {
            let step = self.options.floating_step;
            let (dx, dy) = match dir {
                Direction::Left => (-step, 0),
                Direction::Right => (step, 0),
                Direction::Up => (0, -step),
                Direction::Down => (0, step),
            };
            if let NodeKind::Window {
                floating: Some(r), ..
            } = &mut self.node_mut(cur).kind
            {
                *r = r.translate(dx, dy);
            }
            return Ok(());
        }

        let axis = dir.axis();
        let mut child = cur;
        loop {
            let parent = self.node(child).parent.expect("has a parent");
            if self.node(parent).layout.axis() == axis {
                let i = self.index_in(child, parent);
                if child == cur {
                    let len = self.node(parent).children.len();
                    let j = if dir.is_forward() {
                        i + 1
                    } else {
                        i.wrapping_sub(1)
                    };
                    if j < len {
                        self.node_mut(parent).children.swap(i, j);
                        return Ok(());
                    }
                } else {
                    // `cur` leaves its split and goes next to `child`.
                    let old_parent = self.detach(cur).expect("has a parent");
                    let i = self.index_in(child, parent);
                    let at = if dir.is_forward() { i + 1 } else { i };
                    self.attach(cur, parent, Some(at));
                    self.cleanup(old_parent);
                    self.set_focus(cur);
                    return Ok(());
                }
            }
            if parent == ws {
                break;
            }
            child = parent;
        }

        if self.node(ws).layout.axis() == axis {
            // At the edge of the workspace: on to the next output, if any.
            let output = self.output_of(ws);
            if let Some(next) = self.output_in_direction(output, dir) {
                let target = self
                    .visible_workspace(next)
                    .expect("output shows a workspace");
                let old_parent = self.detach(cur).expect("has a parent");
                // Entering from the left means arriving at the left end.
                let at = dir.is_forward().then_some(0);
                self.attach(cur, target, at);
                self.cleanup(old_parent);
                self.set_focus(cur);
            }
            return Ok(());
        }

        // The workspace runs the other way: its contents become one split,
        // and `cur` goes beside it.
        if self.node(ws).children == [cur] {
            return Ok(());
        }
        let old_parent = self.detach(cur).expect("has a parent");
        self.cleanup(old_parent);
        let rest = self.node(ws).children.clone();
        if rest.len() > 1 {
            let wrapper = self.alloc(NodeKind::Split, self.node(ws).layout);
            let focus_order = self.node(ws).focus.clone();
            for &c in &rest {
                self.detach(c);
                self.attach(c, wrapper, None);
            }
            // Keep the focus order inside the new split.
            self.node_mut(wrapper)
                .focus
                .sort_by_key(|c| focus_order.iter().position(|f| f == c));
            self.attach(wrapper, ws, None);
        }
        self.node_mut(ws).layout = Layout::split(axis);
        let at = if dir.is_forward() { None } else { Some(0) };
        self.attach(cur, ws, at);
        self.set_focus(cur);
        Ok(())
    }

    // ---- layouts -------------------------------------------------------

    /// `split horizontal|vertical`: the next window opens beside the
    /// focused one in that direction.
    pub fn split(&mut self, layout: Layout) -> Result<(), TreeError> {
        let cur = self.focused;
        if self.node(cur).is_workspace() {
            self.node_mut(cur).layout = layout;
            return Ok(());
        }
        if self.is_floating(cur) {
            return Ok(());
        }
        let parent = self.node(cur).parent.expect("has a parent");
        if self.node(parent).children.len() == 1 {
            self.node_mut(parent).layout = layout;
            return Ok(());
        }
        let split = self.alloc(NodeKind::Split, layout);
        let i = self.index_in(cur, parent);
        let p = self.node_mut(parent);
        p.children[i] = split;
        let f = p.focus.iter().position(|&c| c == cur).expect("in focus");
        p.focus[f] = split;
        self.node_mut(split).parent = Some(parent);
        self.node_mut(cur).parent = None;
        self.attach(cur, split, None);
        self.set_focus(cur);
        Ok(())
    }

    /// The container whose layout `layout` commands change: the parent of
    /// the focused container, or the focused workspace itself.
    fn layout_target(&self) -> NodeId {
        let cur = self.focused;
        if self.node(cur).is_workspace() || self.is_floating(cur) {
            self.workspace_of(cur)
        } else {
            self.node(cur).parent.expect("has a parent")
        }
    }

    /// `layout splith|splitv|tabbed|stacked`.
    pub fn set_layout(&mut self, layout: Layout) {
        let target = self.layout_target();
        self.node_mut(target).layout = layout;
    }

    /// `layout toggle split`.
    pub fn toggle_split(&mut self) {
        let target = self.layout_target();
        let n = self.node_mut(target);
        n.layout = match n.layout {
            Layout::SplitH => Layout::SplitV,
            _ => Layout::SplitH,
        };
    }

    // ---- floating and fullscreen ---------------------------------------

    /// `floating enable|disable|toggle`; `None` toggles.
    pub fn set_floating(&mut self, enable: Option<bool>) -> Result<(), TreeError> {
        let cur = self.focused;
        if !self.node(cur).is_window() {
            return Err(TreeError::NotAWindow);
        }
        let floating = self.is_floating(cur);
        let enable = enable.unwrap_or(!floating);
        if enable == floating {
            return Ok(());
        }
        let ws = self.workspace_of(cur);
        if enable {
            let output = self.output_of(ws);
            let area = self.output_usable(output);
            let tiled = self
                .layout(output)
                .frames
                .iter()
                .find(|f| f.node == cur)
                .map(|f| f.content)
                .unwrap_or_default();
            let placement = Placement {
                floating: true,
                preferred: Some((
                    tiled.width.clamp(100, (area.width * 2 / 3).max(100)),
                    tiled.height.clamp(100, (area.height * 2 / 3).max(100)),
                )),
                ..Placement::default()
            };
            let old_parent = self.detach(cur).ok_or(TreeError::NotAWindow)?;
            self.cleanup(old_parent);
            let rect = self.floating_rect(cur, ws, &placement);
            if let NodeKind::Window { floating, .. } = &mut self.node_mut(cur).kind {
                *floating = Some(rect);
            }
            self.attach_floating(cur, ws);
        } else {
            self.detach(cur);
            if let NodeKind::Window { floating, .. } = &mut self.node_mut(cur).kind {
                *floating = None;
            }
            // Goes back next to the most recent tiled window.
            self.focused = self.descend_tiled(ws);
            self.insert_tiled(cur, ws);
        }
        self.set_focus(cur);
        Ok(())
    }

    /// `fullscreen toggle`.
    pub fn fullscreen_toggle(&mut self) -> Result<(), TreeError> {
        let cur = self.focused;
        if !self.node(cur).is_window() {
            return Err(TreeError::NotAWindow);
        }
        let ws = self.workspace_of(cur);
        if let NodeKind::Workspace { fullscreen, .. } = &mut self.node_mut(ws).kind {
            *fullscreen = if *fullscreen == Some(cur) {
                None
            } else {
                Some(cur)
            };
        }
        Ok(())
    }

    /// A window's own request to be fullscreen (`enable`) or to leave
    /// it. Fullscreen is on the window's workspace; a fullscreen window
    /// there leaves it. Focus and the shown workspace stay. Returns
    /// whether anything changed.
    pub fn set_window_fullscreen(
        &mut self,
        window: WindowId,
        enable: bool,
    ) -> Result<bool, TreeError> {
        let id = self
            .window_node(window)
            .ok_or(TreeError::UnknownWindow(window))?;
        let ws = self.workspace_of(id);
        let NodeKind::Workspace { fullscreen, .. } = &mut self.node_mut(ws).kind else {
            return Ok(false);
        };
        let new = match (enable, *fullscreen == Some(id)) {
            (true, false) => Some(id),
            (false, true) => None,
            _ => return Ok(false),
        };
        *fullscreen = new;
        Ok(true)
    }

    /// Whether `window` is the fullscreen window of its workspace.
    pub fn is_window_fullscreen(&self, window: WindowId) -> bool {
        self.window_node(window)
            .is_some_and(|id| self.fullscreen_of(self.workspace_of(id)) == Some(id))
    }

    // ---- workspaces ----------------------------------------------------

    /// Resolves `next`, `prev` and `back-and-forth` to a number.
    fn resolve_workspace(&self, target: WorkspaceTarget) -> Option<u8> {
        let cur_ws = self.focused_workspace();
        let cur = self.workspace_num(cur_ws);
        match target {
            WorkspaceTarget::Number(n) => Some(n),
            WorkspaceTarget::BackAndForth => self.prev_workspace,
            WorkspaceTarget::Next | WorkspaceTarget::Prev => {
                let output = self.output_of(cur_ws);
                let nums: Vec<u8> = self
                    .node(output)
                    .children
                    .iter()
                    .map(|&w| self.workspace_num(w))
                    .collect();
                let i = nums.iter().position(|&n| n == cur)?;
                let len = nums.len();
                let j = if target == WorkspaceTarget::Next {
                    (i + 1) % len
                } else {
                    (i + len - 1) % len
                };
                Some(nums[j])
            }
        }
    }

    /// `workspace <target>`.
    pub fn switch_workspace(&mut self, target: WorkspaceTarget) {
        let cur = self.workspace_num(self.focused_workspace());
        let Some(mut num) = self.resolve_workspace(target) else {
            return;
        };
        if num == cur {
            if target != WorkspaceTarget::Number(num) || !self.options.auto_back_and_forth {
                return;
            }
            match self.prev_workspace {
                Some(prev) => num = prev,
                None => return,
            }
        }
        let ws = match self.find_workspace(num) {
            Some(ws) => ws,
            None => self.create_workspace(num, self.home_of(num, self.focused_output())),
        };
        self.prev_workspace = Some(cur);
        self.set_focus(self.descend(ws));
    }

    /// `move container to workspace <target> [follow]`.
    pub fn move_to_workspace(
        &mut self,
        target: WorkspaceTarget,
        follow: bool,
    ) -> Result<(), TreeError> {
        let cur = self.focused;
        if self.node(cur).is_workspace() {
            return Err(TreeError::NothingFocused);
        }
        let src_ws = self.workspace_of(cur);
        let Some(num) = self.resolve_workspace(target) else {
            return Ok(());
        };
        if num == self.workspace_num(src_ws) {
            return Ok(());
        }
        let dst_ws = match self.find_workspace(num) {
            Some(ws) => ws,
            None => self.create_workspace(num, self.home_of(num, self.output_of(src_ws))),
        };

        let floating = self.is_floating(cur);
        let old_parent = self.detach(cur).expect("has a parent");
        self.cleanup(old_parent);
        if floating {
            let (from, to) = (
                self.output_rect(self.output_of(src_ws)),
                self.output_rect(self.output_of(dst_ws)),
            );
            if let NodeKind::Window {
                floating: Some(r), ..
            } = &mut self.node_mut(cur).kind
            {
                *r = r.translate(to.x - from.x, to.y - from.y);
            }
            self.attach_floating(cur, dst_ws);
        } else {
            let anchor = self.descend_tiled(dst_ws);
            if self.node(anchor).is_window() {
                let parent = self.node(anchor).parent.expect("has a parent");
                let i = self.index_in(anchor, parent);
                self.attach(cur, parent, Some(i + 1));
            } else {
                self.attach(cur, anchor, None);
            }
        }
        self.bump(cur, true);

        if follow {
            self.prev_workspace = Some(self.workspace_num(src_ws));
            self.set_focus(cur);
        } else {
            self.set_focus(self.descend(src_ws));
        }
        Ok(())
    }

    /// `move workspace to output <dir>`.
    pub fn move_workspace_to_output(&mut self, dir: Direction) {
        let ws = self.focused_workspace();
        let from = self.output_of(ws);
        let Some(to) = self.output_in_direction(from, dir) else {
            return;
        };
        let focused = self.focused;
        self.move_workspace_node(ws, to);
        self.show_workspace(ws);
        self.fill_empty_outputs();
        self.set_focus(focused);
    }
}
