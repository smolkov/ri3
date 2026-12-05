//! Turning the tree into rectangles.

use std::collections::HashMap;

use serde::Serialize;

use super::{Layout, NodeId, NodeKind, Tree, WindowId};
use crate::geometry::Rect;

/// One visible window and where it goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Frame {
    pub node: NodeId,
    pub window: WindowId,
    /// The window with its border.
    pub rect: Rect,
    /// The window's own surface, inside the border.
    pub content: Rect,
    /// The window, or a container holding it, is focused.
    pub focused: bool,
    pub floating: bool,
    pub fullscreen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleState {
    /// Focus is inside this tab.
    Focused,
    /// The tab shown in its container, which does not have focus.
    Active,
    Inactive,
}

/// A tab or stack title of a tabbed or stacked container.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TitleBar {
    /// The child the title belongs to.
    pub node: NodeId,
    pub rect: Rect,
    pub title: String,
    pub state: TitleState,
}

/// Everything drawn on one output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputLayout {
    /// Tiled windows first, then floating ones from bottom to top.
    pub frames: Vec<Frame>,
    pub title_bars: Vec<TitleBar>,
    /// The rectangle of every visible node, containers included.
    pub rects: HashMap<NodeId, Rect>,
}

impl Tree {
    /// Lays out the visible workspace of `output`.
    pub fn layout(&self, output: NodeId) -> OutputLayout {
        let mut out = OutputLayout::default();
        let rect = self.output_rect(output);
        out.rects.insert(output, rect);
        let Some(ws) = self.visible_workspace(output) else {
            return out;
        };
        let usable = self.output_usable(output);
        out.rects.insert(ws, usable);

        if let Some(fs) = self.fullscreen_of(ws) {
            out.rects.insert(fs, rect);
            out.frames.push(Frame {
                node: fs,
                window: self.node(fs).window_id().expect("fullscreen is a window"),
                rect,
                content: rect,
                focused: self.is_within(self.focused, fs),
                floating: self.is_floating(fs),
                fullscreen: true,
            });
            return out;
        }

        self.layout_children(ws, usable, &mut out);
        for &f in &self.node(ws).floating {
            if let NodeKind::Window {
                id,
                floating: Some(r),
                ..
            } = self.node(f).kind
            {
                out.rects.insert(f, r);
                out.frames.push(self.frame(f, id, r, true));
            }
        }
        out
    }

    /// [`Tree::layout`] for every real output.
    pub fn layout_all(&self) -> Vec<(NodeId, OutputLayout)> {
        self.outputs()
            .into_iter()
            .map(|o| (o, self.layout(o)))
            .collect()
    }

    fn frame(&self, node: NodeId, window: WindowId, rect: Rect, floating: bool) -> Frame {
        Frame {
            node,
            window,
            rect,
            content: rect.shrink(self.options.border_width),
            focused: self.is_within(node, self.focused),
            floating,
            fullscreen: false,
        }
    }

    fn layout_node(&self, id: NodeId, rect: Rect, out: &mut OutputLayout) {
        out.rects.insert(id, rect);
        match self.node(id).kind {
            NodeKind::Window { id: w, .. } => out.frames.push(self.frame(id, w, rect, false)),
            _ => self.layout_children(id, rect, out),
        }
    }

    fn layout_children(&self, id: NodeId, rect: Rect, out: &mut OutputLayout) {
        let node = self.node(id);
        let children = &node.children;
        let n = children.len() as i32;
        if n == 0 {
            return;
        }
        let th = self.options.title_height;
        match node.layout {
            Layout::SplitH => {
                for (i, &c) in children.iter().enumerate() {
                    let (x0, x1) = share(rect.width, n, i as i32);
                    let r = Rect::new(rect.x + x0, rect.y, x1 - x0, rect.height);
                    self.layout_node(c, r, out);
                }
            }
            Layout::SplitV => {
                for (i, &c) in children.iter().enumerate() {
                    let (y0, y1) = share(rect.height, n, i as i32);
                    let r = Rect::new(rect.x, rect.y + y0, rect.width, y1 - y0);
                    self.layout_node(c, r, out);
                }
            }
            Layout::Tabbed => {
                let active = self.active_child(id);
                for (i, &c) in children.iter().enumerate() {
                    let (x0, x1) = share(rect.width, n, i as i32);
                    let bar = Rect::new(rect.x + x0, rect.y, x1 - x0, th);
                    out.title_bars.push(self.title_bar(c, bar, active));
                }
                let body = Rect::new(rect.x, rect.y + th, rect.width, (rect.height - th).max(0));
                self.layout_node(active, body, out);
            }
            Layout::Stacked => {
                let active = self.active_child(id);
                for (i, &c) in children.iter().enumerate() {
                    let bar = Rect::new(rect.x, rect.y + th * i as i32, rect.width, th);
                    out.title_bars.push(self.title_bar(c, bar, active));
                }
                let top = th * n;
                let body = Rect::new(rect.x, rect.y + top, rect.width, (rect.height - top).max(0));
                self.layout_node(active, body, out);
            }
        }
    }

    /// The tiled child shown in a tabbed or stacked container.
    fn active_child(&self, id: NodeId) -> NodeId {
        let node = self.node(id);
        node.focus
            .iter()
            .copied()
            .find(|c| node.children.contains(c))
            .unwrap_or(node.children[0])
    }

    fn title_bar(&self, child: NodeId, rect: Rect, active: NodeId) -> TitleBar {
        let state = if self.is_within(self.focused, child) {
            TitleState::Focused
        } else if child == active {
            TitleState::Active
        } else {
            TitleState::Inactive
        };
        TitleBar {
            node: child,
            rect,
            title: self.title(child),
            state,
        }
    }

    /// A window's title, or for a container a summary like `V[foot firefox]`.
    pub fn title(&self, id: NodeId) -> String {
        let node = self.node(id);
        match &node.kind {
            NodeKind::Window { info, .. } if !info.title.is_empty() => info.title.clone(),
            NodeKind::Window { info, .. } => info.app_id.clone(),
            _ => {
                let inner: Vec<String> = node
                    .children
                    .iter()
                    .map(|&c| match &self.node(c).kind {
                        NodeKind::Window { info, .. } if !info.app_id.is_empty() => {
                            info.app_id.clone()
                        }
                        _ => self.title(c),
                    })
                    .collect();
                format!("{}[{}]", node.layout.letter(), inner.join(" "))
            }
        }
    }
}

/// Start and end of piece `i` when `total` pixels are split into `n` equal
/// pieces. Leftover pixels go to the later pieces, so the pieces fill
/// `total` exactly.
const fn share(total: i32, n: i32, i: i32) -> (i32, i32) {
    (total * i / n, total * (i + 1) / n)
}
