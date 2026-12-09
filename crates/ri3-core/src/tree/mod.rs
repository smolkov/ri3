//! The window tree: outputs, workspaces, splits and windows, and focus.
//!
//! The tree is pure data. The compositor tells it about outputs and windows,
//! commands change it, and [`Tree::layout`] turns it into rectangles. See
//! `spec/window-management.md` and `spec/workspaces.md`.
//!
//! Shape: root → outputs → workspaces → splits and windows. A workspace and a
//! split both lay out their `children` by their [`Layout`]. Floating windows
//! hang off their workspace's `floating` list instead.
//!
//! Every container keeps its children in `focus` order, most recent first.
//! Focusing a node moves it to the front of each list on its way to the root,
//! so "where focus goes next" is always the first entry.

use std::collections::HashMap;
use std::fmt;

use serde::Serialize;

use crate::geometry::{Axis, Rect};

mod layout;
mod ops;
pub mod style;
#[cfg(test)]
mod tests;

pub use layout::{Frame, OutputLayout, TitleBar, TitleState};
pub use ops::WorkspaceTarget;
pub use style::{
    Border, BorderCommand, BorderStyle, FloatingOptions, HideEdgeBorders, Length, MouseWarping,
    Placement, Position, Size2,
};

/// Number of workspaces. They are numbered `1..=WORKSPACES`.
pub const WORKSPACES: u8 = 10;

/// A node of the tree. Ids are never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct NodeId(u64);

impl NodeId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A window as the compositor knows it. Chosen by the compositor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct WindowId(pub u64);

/// How a workspace or split places its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    SplitH,
    SplitV,
    Tabbed,
    Stacked,
}

impl Layout {
    /// The axis children follow each other on. Tabs run left to right,
    /// stacks top to bottom.
    pub const fn axis(self) -> Axis {
        match self {
            Self::SplitH | Self::Tabbed => Axis::Horizontal,
            Self::SplitV | Self::Stacked => Axis::Vertical,
        }
    }

    pub const fn split(axis: Axis) -> Self {
        match axis {
            Axis::Horizontal => Self::SplitH,
            Axis::Vertical => Self::SplitV,
        }
    }

    pub const fn letter(self) -> char {
        match self {
            Self::SplitH => 'H',
            Self::SplitV => 'V',
            Self::Tabbed => 'T',
            Self::Stacked => 'S',
        }
    }

    /// The layout's name in commands and the config.
    pub const fn name(self) -> &'static str {
        match self {
            Self::SplitH => "splith",
            Self::SplitV => "splitv",
            Self::Tabbed => "tabbed",
            Self::Stacked => "stacked",
        }
    }

    /// The layout named `s`, as [`Layout::name`] writes it.
    pub fn from_name(s: &str) -> Option<Self> {
        [Self::SplitH, Self::SplitV, Self::Tabbed, Self::Stacked]
            .into_iter()
            .find(|l| l.name() == s)
    }
}

/// What the compositor knows about a window's identity.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WindowInfo {
    pub app_id: String,
    pub title: String,
}

#[derive(Clone, Debug)]
pub enum NodeKind {
    Root,
    Output {
        name: String,
        rect: Rect,
        /// The part of `rect` not taken by panels such as a status bar,
        /// where tiled windows go; `None` is all of it. Fullscreen windows
        /// still cover `rect`.
        usable: Option<Rect>,
        visible: Option<NodeId>,
        /// False only for the hidden output that holds workspaces while no
        /// real output exists.
        real: bool,
    },
    Workspace {
        num: u8,
        /// The output this workspace was on before that output went away;
        /// it goes back there when the output returns.
        home_output: Option<String>,
        fullscreen: Option<NodeId>,
    },
    Split,
    Window {
        id: WindowId,
        info: WindowInfo,
        /// `Some` while the window floats: its rectangle.
        floating: Option<Rect>,
        /// Its own border, from the `border` command or a rule.
        border: Option<Border>,
    },
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub kind: NodeKind,
    /// Used by workspaces and splits.
    pub layout: Layout,
    /// Tiled children, in screen order.
    pub children: Vec<NodeId>,
    /// Floating windows; only workspaces have them.
    pub floating: Vec<NodeId>,
    /// `children` and `floating`, most recently focused first.
    pub focus: Vec<NodeId>,
}

impl Node {
    pub const fn is_window(&self) -> bool {
        matches!(self.kind, NodeKind::Window { .. })
    }

    pub const fn is_workspace(&self) -> bool {
        matches!(self.kind, NodeKind::Workspace { .. })
    }

    pub const fn window_id(&self) -> Option<WindowId> {
        match self.kind {
            NodeKind::Window { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// Settings from the config that change how the tree behaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeOptions {
    /// `focus.wrap`: focus wraps to the other side of the workspace.
    pub focus_wrap: bool,
    /// `workspace.auto-back-and-forth`.
    pub auto_back_and_forth: bool,
    pub border_width: i32,
    pub title_height: i32,
    /// `[windows] border`: the style of tiled windows.
    pub border: BorderStyle,
    /// `[windows] floating-border`.
    pub floating_border: BorderStyle,
    /// `[windows] hide-edge-borders`.
    pub hide_edge_borders: HideEdgeBorders,
    /// `[windows] mouse-warping`; used by the compositor, not the tree.
    pub mouse_warping: MouseWarping,
    /// Pixels a floating window moves per `move` command.
    pub floating_step: i32,
    /// `[floating]` sizes and dialogs.
    pub floating: FloatingOptions,
    /// `[workspace.<n>]` and `[workspace] output`, by workspace number.
    pub workspaces: std::collections::BTreeMap<u8, WorkspaceSettings>,
}

/// What `[workspace.<n>]` says about one workspace (RFC 0016,
/// `spec/workspaces.md`). Empty strings and lists are unset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceSettings {
    /// Shown in the bar's label; nothing looks a workspace up by it.
    pub name: String,
    pub icon: String,
    /// Output names or match strings; the workspace opens on the first
    /// one connected.
    pub outputs: Vec<String>,
    /// The layout it is created with; `None` follows the output's shape.
    pub layout: Option<Layout>,
}

impl Default for TreeOptions {
    fn default() -> Self {
        Self {
            focus_wrap: true,
            auto_back_and_forth: false,
            border_width: 2,
            title_height: 20,
            border: BorderStyle::Pixel,
            floating_border: BorderStyle::Normal,
            hide_edge_borders: HideEdgeBorders::None,
            mouse_warping: MouseWarping::Output,
            floating_step: 20,
            floating: FloatingOptions::default(),
            workspaces: std::collections::BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeError {
    InvalidWorkspace(String),
    NothingFocused,
    NotAWindow,
    UnknownOutput(String),
    UnknownWindow(WindowId),
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidWorkspace(s) => {
                write!(
                    f,
                    "workspace must be a number from 1 to {WORKSPACES}, got `{s}`"
                )
            }
            Self::NothingFocused => f.write_str("no window or container is focused"),
            Self::NotAWindow => f.write_str("the focused container is not a window"),
            Self::UnknownOutput(name) => write!(f, "no output named `{name}`"),
            Self::UnknownWindow(id) => write!(f, "no window with id {}", id.0),
        }
    }
}

impl std::error::Error for TreeError {}

const FALLBACK_OUTPUT: &str = "__ri3_none__";
const FALLBACK_RECT: Rect = Rect::new(0, 0, 1920, 1080);

#[derive(Clone, Debug)]
pub struct Tree {
    nodes: HashMap<NodeId, Node>,
    windows: HashMap<WindowId, NodeId>,
    next_id: u64,
    root: NodeId,
    /// Holds workspaces while no real output exists.
    fallback: NodeId,
    focused: NodeId,
    prev_workspace: Option<u8>,
    pub options: TreeOptions,
    /// Output names to the match strings they are also known by.
    output_matches: std::collections::HashMap<String, String>,
}

impl Tree {
    /// An empty tree: no outputs, workspace 1 waiting for the first one.
    pub fn new(options: TreeOptions) -> Self {
        let mut tree = Self {
            nodes: HashMap::new(),
            windows: HashMap::new(),
            next_id: 1,
            root: NodeId(0),
            fallback: NodeId(0),
            focused: NodeId(0),
            prev_workspace: None,
            options,
            output_matches: std::collections::HashMap::new(),
        };
        tree.root = tree.alloc(NodeKind::Root, Layout::SplitH);
        tree.fallback = tree.alloc(
            NodeKind::Output {
                name: FALLBACK_OUTPUT.into(),
                rect: FALLBACK_RECT,
                usable: None,
                visible: None,
                real: false,
            },
            Layout::SplitH,
        );
        tree.attach(tree.fallback, tree.root, None);
        let ws = tree.create_workspace(1, tree.fallback);
        tree.show_workspace(ws);
        tree.focused = ws;
        tree.bump(ws, false);
        tree
    }

    // ---- reading -------------------------------------------------------

    pub const fn root(&self) -> NodeId {
        self.root
    }

    /// The focused node: a window, a split (after `focus parent`), or an
    /// empty workspace.
    pub const fn focused(&self) -> NodeId {
        self.focused
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[&id]
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub fn contains(&self, id: NodeId) -> bool {
        self.nodes.contains_key(&id)
    }

    pub fn window_node(&self, window: WindowId) -> Option<NodeId> {
        self.windows.get(&window).copied()
    }

    /// The window that gets keyboard input.
    pub fn keyboard_focus(&self) -> Option<WindowId> {
        self.node(self.descend(self.focused)).window_id()
    }

    pub fn workspace_of(&self, id: NodeId) -> NodeId {
        self.ancestor_where(id, Node::is_workspace)
            .expect("every window and split is inside a workspace")
    }

    pub fn output_of(&self, id: NodeId) -> NodeId {
        self.ancestor_where(id, |n| matches!(n.kind, NodeKind::Output { .. }))
            .expect("every node below the root is inside an output")
    }

    pub fn focused_workspace(&self) -> NodeId {
        self.workspace_of(self.focused)
    }

    pub fn focused_output(&self) -> NodeId {
        self.output_of(self.focused)
    }

    /// Real outputs, in the order they were added.
    pub fn outputs(&self) -> Vec<NodeId> {
        self.node(self.root)
            .children
            .iter()
            .copied()
            .filter(|&o| matches!(self.node(o).kind, NodeKind::Output { real: true, .. }))
            .collect()
    }

    pub fn output_by_name(&self, name: &str) -> Option<NodeId> {
        self.outputs()
            .into_iter()
            .find(|&o| self.output_name(o) == name)
    }

    pub fn output_name(&self, output: NodeId) -> &str {
        match &self.node(output).kind {
            NodeKind::Output { name, .. } => name,
            _ => panic!("{output} is not an output"),
        }
    }

    pub fn output_rect(&self, output: NodeId) -> Rect {
        match self.node(output).kind {
            NodeKind::Output { rect, .. } => rect,
            _ => panic!("{output} is not an output"),
        }
    }

    /// The part of the output for tiled windows: without panels.
    pub fn output_usable(&self, output: NodeId) -> Rect {
        match self.node(output).kind {
            NodeKind::Output { rect, usable, .. } => usable.unwrap_or(rect),
            _ => panic!("{output} is not an output"),
        }
    }

    pub fn visible_workspace(&self, output: NodeId) -> Option<NodeId> {
        match self.node(output).kind {
            NodeKind::Output { visible, .. } => visible,
            _ => panic!("{output} is not an output"),
        }
    }

    /// Every workspace that exists, by number.
    pub fn workspaces(&self) -> Vec<NodeId> {
        let mut all: Vec<NodeId> = self
            .node(self.root)
            .children
            .iter()
            .flat_map(|&o| self.node(o).children.iter().copied())
            .collect();
        all.sort_by_key(|&ws| self.workspace_num(ws));
        all
    }

    pub fn find_workspace(&self, num: u8) -> Option<NodeId> {
        self.workspaces()
            .into_iter()
            .find(|&ws| self.workspace_num(ws) == num)
    }

    pub fn workspace_num(&self, ws: NodeId) -> u8 {
        match self.node(ws).kind {
            NodeKind::Workspace { num, .. } => num,
            _ => panic!("{ws} is not a workspace"),
        }
    }

    pub fn is_visible(&self, ws: NodeId) -> bool {
        self.visible_workspace(self.output_of(ws)) == Some(ws)
    }

    pub fn fullscreen_of(&self, ws: NodeId) -> Option<NodeId> {
        match self.node(ws).kind {
            NodeKind::Workspace { fullscreen, .. } => fullscreen,
            _ => None,
        }
    }

    pub fn is_floating(&self, id: NodeId) -> bool {
        matches!(
            self.node(id).kind,
            NodeKind::Window {
                floating: Some(_),
                ..
            }
        )
    }

    pub fn window_info(&self, id: NodeId) -> Option<&WindowInfo> {
        match &self.node(id).kind {
            NodeKind::Window { info, .. } => Some(info),
            _ => None,
        }
    }

    /// Whether `ancestor` is `id` or one of its ancestors.
    pub fn is_within(&self, id: NodeId, ancestor: NodeId) -> bool {
        let mut cur = Some(id);
        while let Some(c) = cur {
            if c == ancestor {
                return true;
            }
            cur = self.node(c).parent;
        }
        false
    }

    /// Every window in the tree.
    pub fn windows(&self) -> impl Iterator<Item = (WindowId, NodeId)> + '_ {
        self.windows.iter().map(|(&w, &n)| (w, n))
    }

    fn ancestor_where(&self, id: NodeId, pred: impl Fn(&Node) -> bool) -> Option<NodeId> {
        let mut cur = Some(id);
        while let Some(c) = cur {
            let node = self.node(c);
            if pred(node) {
                return Some(c);
            }
            cur = node.parent;
        }
        None
    }

    /// Follows the most recent focus down from `id` to a window, or to an
    /// empty container.
    pub fn descend(&self, mut id: NodeId) -> NodeId {
        while let Some(&next) = self.node(id).focus.first() {
            id = next;
        }
        id
    }

    /// Like [`Tree::descend`], but only through tiled children.
    fn descend_tiled(&self, mut id: NodeId) -> NodeId {
        loop {
            let node = self.node(id);
            match node.focus.iter().find(|c| node.children.contains(c)) {
                Some(&next) => id = next,
                None => return id,
            }
        }
    }

    // ---- low-level changes -------------------------------------------

    fn alloc(&mut self, kind: NodeKind, layout: Layout) -> NodeId {
        let id = NodeId(self.next_id);
        self.next_id += 1;
        if let NodeKind::Window { id: w, .. } = kind {
            self.windows.insert(w, id);
        }
        self.nodes.insert(
            id,
            Node {
                id,
                parent: None,
                kind,
                layout,
                children: Vec::new(),
                floating: Vec::new(),
                focus: Vec::new(),
            },
        );
        id
    }

    fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.nodes.get_mut(&id).expect("node exists")
    }

    /// Adds `child` to `parent`'s tiled children at `index` (or the end),
    /// as the least recently focused.
    fn attach(&mut self, child: NodeId, parent: NodeId, index: Option<usize>) {
        let p = self.node_mut(parent);
        let index = index.unwrap_or(p.children.len()).min(p.children.len());
        p.children.insert(index, child);
        p.focus.push(child);
        self.node_mut(child).parent = Some(parent);
    }

    fn attach_floating(&mut self, child: NodeId, ws: NodeId) {
        let p = self.node_mut(ws);
        p.floating.push(child);
        p.focus.push(child);
        self.node_mut(child).parent = Some(ws);
    }

    /// Takes `child` out of its parent. Returns the old parent.
    fn detach(&mut self, child: NodeId) -> Option<NodeId> {
        let parent = self.node_mut(child).parent.take()?;
        let p = self.node_mut(parent);
        p.children.retain(|&c| c != child);
        p.floating.retain(|&c| c != child);
        p.focus.retain(|&c| c != child);
        if let NodeKind::Workspace { fullscreen, .. } = &mut p.kind
            && *fullscreen == Some(child)
        {
            *fullscreen = None;
        }
        Some(parent)
    }

    /// Removes a detached node and everything below it.
    fn delete(&mut self, id: NodeId) {
        let node = self.nodes.remove(&id).expect("node exists");
        if let Some(w) = node.window_id() {
            self.windows.remove(&w);
        }
        for c in node.children.into_iter().chain(node.floating) {
            self.delete(c);
        }
    }

    /// Tidies up after a child left `start`: removes empty splits, and
    /// replaces a split that holds one child with that child.
    fn cleanup(&mut self, start: NodeId) {
        let mut id = start;
        loop {
            let Some(node) = self.get(id) else { return };
            if !matches!(node.kind, NodeKind::Split) {
                return;
            }
            let parent = node.parent.expect("a split has a parent");
            match node.children.len() {
                0 => {
                    self.detach(id);
                    self.delete(id);
                    id = parent;
                }
                1 => {
                    let only = node.children[0];
                    self.replace(id, only);
                    return;
                }
                _ => return,
            }
        }
    }

    /// Puts `new` where `old` is in `old`'s parent, keeping its place in
    /// the focus order, and deletes `old`. `new` must be a child of `old`.
    fn replace(&mut self, old: NodeId, new: NodeId) {
        let parent = self.node(old).parent.expect("has a parent");
        self.detach(new);
        let p = self.node_mut(parent);
        let i = p.children.iter().position(|&c| c == old).expect("child");
        p.children[i] = new;
        let f = p.focus.iter().position(|&c| c == old).expect("in focus");
        p.focus[f] = new;
        self.node_mut(new).parent = Some(parent);
        self.node_mut(old).parent = None;
        self.delete(old);
    }

    /// Moves `id` to the front of each focus list on the way up. Stops below
    /// the workspace when `within_workspace` is set, so the rest of the tree
    /// does not see the change.
    fn bump(&mut self, id: NodeId, within_workspace: bool) {
        let mut child = id;
        while let Some(parent) = self.node(child).parent {
            if within_workspace && self.node(child).is_workspace() {
                return;
            }
            let p = self.node_mut(parent);
            p.focus.retain(|&c| c != child);
            p.focus.insert(0, child);
            child = parent;
        }
    }

    /// Focuses `id`, and shows its workspace if it is hidden.
    fn set_focus(&mut self, id: NodeId) {
        let old_ws = self
            .contains(self.focused)
            .then(|| self.focused_workspace());
        self.focused = id;
        self.bump(id, false);
        let ws = self.workspace_of(id);
        if !self.is_visible(ws) {
            self.show_workspace(ws);
        }
        if let Some(old) = old_ws
            && old != ws
        {
            self.remove_if_unused(old);
        }
    }

    /// Makes `ws` the visible workspace of its output. The workspace shown
    /// before is removed if it is empty.
    fn show_workspace(&mut self, ws: NodeId) {
        let output = self.output_of(ws);
        let old = self.visible_workspace(output);
        if let NodeKind::Output { visible, .. } = &mut self.node_mut(output).kind {
            *visible = Some(ws);
        }
        if let Some(old) = old
            && old != ws
        {
            self.remove_if_unused(old);
        }
    }

    fn create_workspace(&mut self, num: u8, output: NodeId) -> NodeId {
        let rect = self.output_rect(output);
        let layout = self
            .options
            .workspaces
            .get(&num)
            .and_then(|w| w.layout)
            .unwrap_or(if rect.width >= rect.height {
                Layout::SplitH
            } else {
                Layout::SplitV
            });
        let ws = self.alloc(
            NodeKind::Workspace {
                num,
                home_output: None,
                fullscreen: None,
            },
            layout,
        );
        self.attach_workspace(ws, output);
        ws
    }

    /// Adds `ws` to `output`, keeping the output's workspaces sorted.
    fn attach_workspace(&mut self, ws: NodeId, output: NodeId) {
        let num = self.workspace_num(ws);
        let index = self
            .node(output)
            .children
            .iter()
            .position(|&w| self.workspace_num(w) > num);
        self.attach(ws, output, index);
    }

    /// Removes `ws` if it is empty, not visible, and not focused.
    fn remove_if_unused(&mut self, ws: NodeId) {
        let Some(node) = self.get(ws) else { return };
        if !node.children.is_empty() || !node.floating.is_empty() {
            return;
        }
        if self.is_visible(ws) || self.is_within(self.focused, ws) {
            return;
        }
        self.detach(ws);
        self.delete(ws);
    }

    /// The lowest workspace number not in use.
    fn free_workspace_number(&self) -> Option<u8> {
        (1..=WORKSPACES).find(|&n| self.find_workspace(n).is_none())
    }

    /// Gives an output the match string it is also known by
    /// (`"<make> <model> <serial>"`), for `[workspace] output`.
    pub fn set_output_match(&mut self, name: &str, matches: &str) {
        self.output_matches
            .insert(name.to_owned(), matches.to_owned());
    }

    /// The connected output workspace `num` is tied to, if any: the
    /// first of its outputs that is connected.
    pub fn tied_output(&self, num: u8) -> Option<NodeId> {
        let wants = &self.options.workspaces.get(&num)?.outputs;
        let outputs = self.outputs();
        wants.iter().find_map(|want| {
            outputs.iter().copied().find(|&o| {
                let name = self.output_name(o);
                name == want || self.output_matches.get(name) == Some(want)
            })
        })
    }

    /// The name and icon of workspace `num` from `[workspace.<n>]`;
    /// empty when not set.
    pub fn workspace_label(&self, num: u8) -> (&str, &str) {
        self.options
            .workspaces
            .get(&num)
            .map_or(("", ""), |w| (w.name.as_str(), w.icon.as_str()))
    }

    /// Where a new workspace `num` opens: its tied output, else `default`.
    pub(crate) fn home_of(&self, num: u8, default: NodeId) -> NodeId {
        self.tied_output(num).unwrap_or(default)
    }

    /// A free workspace for `output` to show: the first one tied to it,
    /// else the lowest one not tied to another connected output, else the
    /// lowest free one.
    fn free_workspace_for(&self, output: NodeId) -> Option<u8> {
        let free = || (1..=WORKSPACES).filter(|&n| self.find_workspace(n).is_none());
        free()
            .find(|&n| self.tied_output(n) == Some(output))
            .or_else(|| free().find(|&n| self.tied_output(n).is_none()))
            .or_else(|| self.free_workspace_number())
    }
}
