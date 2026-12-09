use std::collections::HashSet;

use super::*;
use crate::geometry::Direction::{self, *};

const HD: Rect = Rect::new(0, 0, 1920, 1080);

fn tree() -> Tree {
    let mut t = Tree::new(TreeOptions::default());
    t.add_output("DP-1", HD);
    t
}

fn info(app: &str) -> WindowInfo {
    WindowInfo {
        app_id: app.into(),
        title: format!("{app} title"),
    }
}

/// Opens windows 1..=n named a, b, c, …
fn open(t: &mut Tree, n: u64) {
    for i in 1..=n {
        let name = char::from(b'a' + (i - 1) as u8).to_string();
        t.add_window(WindowId(i), info(&name));
        check(t);
    }
}

fn win(t: &Tree, w: u64) -> NodeId {
    t.window_node(WindowId(w)).expect("window exists")
}

fn focused_window(t: &Tree) -> Option<u64> {
    t.keyboard_focus().map(|w| w.0)
}

fn ws_num(t: &Tree) -> u8 {
    t.workspace_num(t.focused_workspace())
}

/// The tree as text, such as `H[1 V[2 3]]`; windows by id.
fn shape(t: &Tree, id: NodeId) -> String {
    let n = t.node(id);
    match n.kind {
        NodeKind::Window { id, .. } => id.0.to_string(),
        _ => {
            let inner: Vec<String> = n.children.iter().map(|&c| shape(t, c)).collect();
            format!("{}[{}]", n.layout.letter(), inner.join(" "))
        }
    }
}

fn ws_shape(t: &Tree) -> String {
    shape(t, t.focused_workspace())
}

fn rect_of(t: &Tree, w: u64) -> Rect {
    let output = t.output_of(win(t, w));
    t.layout(output)
        .frames
        .iter()
        .find(|f| f.window == WindowId(w))
        .expect("window visible")
        .rect
}

/// Checks the tree's invariants.
fn check(t: &Tree) {
    let mut seen = HashSet::new();
    check_node(t, t.root(), None, &mut seen);
    assert_eq!(seen.len(), t.nodes.len(), "every node is reachable");
    for (w, n) in t.windows() {
        assert_eq!(t.node(n).window_id(), Some(w), "window index");
    }
    assert!(t.contains(t.focused()), "focused node exists");
    for o in t.outputs() {
        let ws = t
            .visible_workspace(o)
            .expect("every output shows a workspace");
        assert_eq!(t.output_of(ws), o);
    }
}

fn check_node(t: &Tree, id: NodeId, parent: Option<NodeId>, seen: &mut HashSet<NodeId>) {
    assert!(seen.insert(id), "{id} reached twice");
    let n = t.node(id);
    assert_eq!(n.parent, parent, "parent of {id}");
    let mut all: Vec<NodeId> = n.children.iter().chain(&n.floating).copied().collect();
    let mut focus = n.focus.clone();
    all.sort();
    focus.sort();
    assert_eq!(all, focus, "focus list of {id} matches its children");
    if matches!(n.kind, NodeKind::Split) {
        assert!(!n.children.is_empty(), "split {id} is empty");
    }
    if !n.is_workspace() {
        assert!(n.floating.is_empty());
    }
    for &c in n.children.iter().chain(&n.floating) {
        check_node(t, c, Some(id), seen);
    }
}

// ---- outputs and workspaces --------------------------------------------

#[test]
fn first_output_shows_workspace_1() {
    let t = tree();
    check(&t);
    assert_eq!(ws_num(&t), 1);
    assert_eq!(t.keyboard_focus(), None);
}

#[test]
fn second_output_shows_lowest_free_workspace() {
    let mut t = tree();
    let o2 = t.add_output("HDMI-A-1", Rect::new(1920, 0, 1920, 1080));
    check(&t);
    let ws = t.visible_workspace(o2).unwrap();
    assert_eq!(t.workspace_num(ws), 2);
    assert_eq!(ws_num(&t), 1, "focus stays on the first output");
}

#[test]
fn unplugged_output_gives_workspaces_back_when_it_returns() {
    let mut t = tree();
    t.add_output("HDMI-A-1", Rect::new(1920, 0, 1920, 1080));
    t.switch_workspace(WorkspaceTarget::Number(2));
    open(&mut t, 1);
    t.remove_output("HDMI-A-1").unwrap();
    check(&t);
    assert_eq!(t.output_name(t.output_of(win(&t, 1))), "DP-1");
    assert_eq!(ws_num(&t), 1, "focus moves to the remaining output");

    let o2 = t.add_output("HDMI-A-1", Rect::new(1920, 0, 1920, 1080));
    check(&t);
    assert_eq!(t.output_of(win(&t, 1)), o2);
}

#[test]
fn last_output_unplugged_keeps_windows() {
    let mut t = tree();
    open(&mut t, 2);
    t.remove_output("DP-1").unwrap();
    check(&t);
    assert!(t.outputs().is_empty());
    t.add_output("DP-2", HD);
    check(&t);
    assert_eq!(ws_shape(&t), "H[1 2]");
    assert_eq!(focused_window(&t), Some(2));
}

#[test]
fn switching_away_removes_an_empty_workspace() {
    let mut t = tree();
    t.switch_workspace(WorkspaceTarget::Number(3));
    check(&t);
    assert_eq!(ws_num(&t), 3);
    assert!(t.find_workspace(1).is_none(), "empty workspace 1 is gone");
    t.switch_workspace(WorkspaceTarget::Number(1));
    assert!(t.find_workspace(3).is_none());
}

#[test]
fn workspace_with_windows_stays_when_hidden() {
    let mut t = tree();
    open(&mut t, 1);
    t.switch_workspace(WorkspaceTarget::Number(2));
    check(&t);
    assert!(t.find_workspace(1).is_some());
    t.switch_workspace(WorkspaceTarget::Number(1));
    assert_eq!(
        focused_window(&t),
        Some(1),
        "focus comes back to the window"
    );
}

#[test]
fn back_and_forth_and_auto_back_and_forth() {
    let mut t = tree();
    open(&mut t, 1);
    t.switch_workspace(WorkspaceTarget::Number(4));
    open(&mut t, 1);
    t.switch_workspace(WorkspaceTarget::BackAndForth);
    assert_eq!(ws_num(&t), 1);
    t.switch_workspace(WorkspaceTarget::Number(1));
    assert_eq!(ws_num(&t), 1, "same workspace does nothing by default");
    t.options.auto_back_and_forth = true;
    t.switch_workspace(WorkspaceTarget::Number(1));
    assert_eq!(ws_num(&t), 4);
}

#[test]
fn next_and_prev_cycle_existing_workspaces_on_the_output() {
    let mut t = tree();
    for n in [1, 3, 7] {
        t.switch_workspace(WorkspaceTarget::Number(n));
        t.add_window(WindowId(u64::from(n)), info("x"));
    }
    t.switch_workspace(WorkspaceTarget::Next);
    assert_eq!(ws_num(&t), 1, "wraps after the last");
    t.switch_workspace(WorkspaceTarget::Next);
    assert_eq!(ws_num(&t), 3);
    t.switch_workspace(WorkspaceTarget::Prev);
    t.switch_workspace(WorkspaceTarget::Prev);
    assert_eq!(ws_num(&t), 7);
}

#[test]
fn switching_to_a_workspace_on_another_output_moves_focus_there() {
    let mut t = tree();
    let o2 = t.add_output("HDMI-A-1", Rect::new(1920, 0, 1920, 1080));
    t.switch_workspace(WorkspaceTarget::Number(2));
    check(&t);
    assert_eq!(t.focused_output(), o2);
    assert!(
        t.find_workspace(1).is_some(),
        "workspace 1 is still visible on DP-1"
    );
}

#[test]
fn workspace_target_parsing() {
    assert_eq!(
        WorkspaceTarget::parse("10"),
        Ok(WorkspaceTarget::Number(10))
    );
    assert_eq!(WorkspaceTarget::parse("next"), Ok(WorkspaceTarget::Next));
    assert!(WorkspaceTarget::parse("0").is_err());
    assert!(WorkspaceTarget::parse("11").is_err());
    assert!(WorkspaceTarget::parse("web").is_err());
}

// ---- windows and layout -------------------------------------------------

#[test]
fn new_windows_open_after_the_focused_one() {
    let mut t = tree();
    open(&mut t, 2);
    t.focus_window(WindowId(1)).unwrap();
    t.add_window(WindowId(3), info("c"));
    check(&t);
    assert_eq!(ws_shape(&t), "H[1 3 2]");
    assert_eq!(focused_window(&t), Some(3));
}

#[test]
fn horizontal_split_shares_width_exactly() {
    let mut t = tree();
    open(&mut t, 3);
    let widths: Vec<i32> = (1..=3).map(|w| rect_of(&t, w).width).collect();
    assert_eq!(widths.iter().sum::<i32>(), 1920);
    assert_eq!(rect_of(&t, 1), Rect::new(0, 0, 640, 1080));
    assert_eq!(rect_of(&t, 3).right(), 1920);
}

#[test]
fn content_is_inside_the_border() {
    let mut t = tree();
    open(&mut t, 1);
    let l = t.layout(t.focused_output());
    assert_eq!(l.frames[0].content, Rect::new(2, 2, 1916, 1076));
    assert!(l.frames[0].focused);
}

#[test]
fn closing_focuses_the_previously_focused_window() {
    let mut t = tree();
    open(&mut t, 3);
    t.focus_window(WindowId(1)).unwrap();
    t.focus_window(WindowId(3)).unwrap();
    t.remove_window(WindowId(3)).unwrap();
    check(&t);
    assert_eq!(focused_window(&t), Some(1));
}

#[test]
fn closing_the_last_window_of_a_split_removes_the_split() {
    let mut t = tree();
    open(&mut t, 2);
    t.split(Layout::SplitV).unwrap();
    t.add_window(WindowId(3), info("c"));
    assert_eq!(ws_shape(&t), "H[1 V[2 3]]");
    t.remove_window(WindowId(3)).unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "H[1 2]", "single-child split is flattened");
    t.remove_window(WindowId(2)).unwrap();
    t.remove_window(WindowId(1)).unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "H[]");
    assert_eq!(t.keyboard_focus(), None);
}

#[test]
fn closing_a_window_on_a_hidden_workspace_removes_the_workspace() {
    let mut t = tree();
    open(&mut t, 1);
    t.switch_workspace(WorkspaceTarget::Number(2));
    t.remove_window(WindowId(1)).unwrap();
    check(&t);
    assert!(t.find_workspace(1).is_none());
    assert_eq!(ws_num(&t), 2);
}

#[test]
fn split_on_a_single_window_changes_the_workspace_layout() {
    let mut t = tree();
    open(&mut t, 1);
    t.split(Layout::SplitV).unwrap();
    t.add_window(WindowId(2), info("b"));
    check(&t);
    assert_eq!(ws_shape(&t), "V[1 2]");
    assert_eq!(rect_of(&t, 2), Rect::new(0, 540, 1920, 540));
}

#[test]
fn tabbed_layout_shows_one_child_under_title_bars() {
    let mut t = tree();
    open(&mut t, 3);
    t.set_layout(Layout::Tabbed);
    let l = t.layout(t.focused_output());
    assert_eq!(l.frames.len(), 1, "only the active tab is visible");
    assert_eq!(l.frames[0].window, WindowId(3));
    assert_eq!(l.frames[0].rect, Rect::new(0, 20, 1920, 1060));
    assert_eq!(l.title_bars.len(), 3);
    assert_eq!(l.title_bars[0].rect, Rect::new(0, 0, 640, 20));
    assert_eq!(l.title_bars[0].title, "a title");
    assert_eq!(l.title_bars[2].state, TitleState::Focused);
    assert_eq!(l.title_bars[0].state, TitleState::Inactive);
}

#[test]
fn stacked_layout_stacks_title_bars() {
    let mut t = tree();
    open(&mut t, 2);
    t.set_layout(Layout::Stacked);
    let l = t.layout(t.focused_output());
    assert_eq!(l.title_bars[1].rect, Rect::new(0, 20, 1920, 20));
    assert_eq!(l.frames[0].rect, Rect::new(0, 40, 1920, 1040));
}

#[test]
fn container_titles_summarize_their_windows() {
    let mut t = tree();
    open(&mut t, 2);
    t.split(Layout::SplitV).unwrap();
    t.add_window(WindowId(3), info("c"));
    t.focus_window(WindowId(1)).unwrap();
    t.set_layout(Layout::Tabbed);
    let l = t.layout(t.focused_output());
    assert_eq!(l.title_bars[1].title, "V[b c]");
    assert_eq!(l.title_bars[0].state, TitleState::Focused);
    assert_eq!(l.title_bars[1].state, TitleState::Inactive);
    t.focus_direction(Right);
    let l = t.layout(t.focused_output());
    assert_eq!(l.title_bars[0].state, TitleState::Inactive);
    assert_eq!(l.title_bars[1].state, TitleState::Focused);
}

#[test]
fn toggle_split_flips_the_parent() {
    let mut t = tree();
    open(&mut t, 2);
    t.toggle_split();
    assert_eq!(ws_shape(&t), "V[1 2]");
    t.toggle_split();
    assert_eq!(ws_shape(&t), "H[1 2]");
}

// ---- focus ---------------------------------------------------------------

#[test]
fn focus_by_direction_follows_the_screen() {
    let mut t = tree();
    open(&mut t, 2);
    t.split(Layout::SplitV).unwrap();
    t.add_window(WindowId(3), info("c"));
    // 1 | 2
    //   | 3
    t.focus_direction(Left);
    assert_eq!(focused_window(&t), Some(1));
    t.focus_direction(Right);
    assert_eq!(
        focused_window(&t),
        Some(3),
        "2 and 3 are equally near: the most recent wins"
    );
    t.focus_direction(Up);
    assert_eq!(focused_window(&t), Some(2));
}

#[test]
fn focus_wraps_unless_turned_off() {
    let mut t = tree();
    open(&mut t, 3);
    t.focus_direction(Right);
    assert_eq!(focused_window(&t), Some(1), "wraps to the far side");
    t.options.focus_wrap = false;
    t.focus_direction(Left);
    assert_eq!(focused_window(&t), Some(1), "stays at the edge");
}

#[test]
fn focus_crosses_to_the_next_output() {
    let mut t = tree();
    let o2 = t.add_output("HDMI-A-1", Rect::new(1920, 0, 1920, 1080));
    open(&mut t, 1);
    t.focus_direction(Right);
    check(&t);
    assert_eq!(
        t.focused_output(),
        o2,
        "empty workspace on the right output"
    );
    t.add_window(WindowId(2), info("b"));
    t.focus_direction(Left);
    assert_eq!(focused_window(&t), Some(1));
}

#[test]
fn focus_moves_between_tabs() {
    let mut t = tree();
    open(&mut t, 3);
    t.set_layout(Layout::Tabbed);
    t.focus_direction(Left);
    assert_eq!(focused_window(&t), Some(2));
    t.focus_direction(Left);
    assert_eq!(focused_window(&t), Some(1));
    let l = t.layout(t.focused_output());
    assert_eq!(l.frames[0].window, WindowId(1), "the focused tab is shown");
}

#[test]
fn focus_parent_and_child() {
    let mut t = tree();
    open(&mut t, 2);
    t.split(Layout::SplitV).unwrap();
    t.add_window(WindowId(3), info("c"));
    t.focus_parent();
    let split = t.focused();
    assert_eq!(shape(&t, split), "V[2 3]");
    let l = t.layout(t.focused_output());
    let focused: Vec<u64> = l
        .frames
        .iter()
        .filter(|f| f.focused)
        .map(|f| f.window.0)
        .collect();
    assert_eq!(focused, [2, 3], "both windows in the split look focused");
    assert_eq!(
        focused_window(&t),
        Some(3),
        "keyboard goes to the last window"
    );
    t.focus_child();
    assert_eq!(t.focused(), win(&t, 3));
}

// ---- moving --------------------------------------------------------------

#[test]
fn move_swaps_with_the_neighbour() {
    let mut t = tree();
    open(&mut t, 3);
    t.move_direction(Left).unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "H[1 3 2]");
    assert_eq!(
        focused_window(&t),
        Some(3),
        "focus stays on the moved window"
    );
}

#[test]
fn move_out_of_a_split_into_the_parent() {
    let mut t = tree();
    open(&mut t, 2);
    t.split(Layout::SplitV).unwrap();
    t.add_window(WindowId(3), info("c"));
    t.focus_window(WindowId(2)).unwrap();
    // H[1 V[2 3]]: 2 moves left out of the vertical split.
    t.move_direction(Left).unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "H[1 2 3]", "the leftover split is flattened");
}

#[test]
fn move_across_the_workspace_orientation_wraps_its_contents() {
    let mut t = tree();
    open(&mut t, 3);
    t.move_direction(Up).unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "V[3 H[1 2]]");
    assert_eq!(rect_of(&t, 3), Rect::new(0, 0, 1920, 540));
}

#[test]
fn move_at_the_edge_goes_to_the_next_output() {
    let mut t = tree();
    t.add_output("HDMI-A-1", Rect::new(1920, 0, 1920, 1080));
    open(&mut t, 2);
    t.move_direction(Right).unwrap();
    check(&t);
    assert_eq!(t.output_name(t.output_of(win(&t, 2))), "HDMI-A-1");
    assert_eq!(focused_window(&t), Some(2));
}

#[test]
fn move_a_floating_window_by_a_step() {
    let mut t = tree();
    open(&mut t, 1);
    t.set_floating(Some(true)).unwrap();
    let before = rect_of(&t, 1);
    t.move_direction(Down).unwrap();
    assert_eq!(rect_of(&t, 1), before.translate(0, 20));
}

#[test]
fn move_container_to_workspace_keeps_focus_here() {
    let mut t = tree();
    open(&mut t, 2);
    t.move_to_workspace(WorkspaceTarget::Number(5), false)
        .unwrap();
    check(&t);
    assert_eq!(ws_num(&t), 1);
    assert_eq!(focused_window(&t), Some(1));
    assert_eq!(t.workspace_num(t.workspace_of(win(&t, 2))), 5);
    t.switch_workspace(WorkspaceTarget::Number(5));
    assert_eq!(focused_window(&t), Some(2));
}

#[test]
fn move_container_to_workspace_follow() {
    let mut t = tree();
    open(&mut t, 2);
    t.move_to_workspace(WorkspaceTarget::Number(5), true)
        .unwrap();
    check(&t);
    assert_eq!(ws_num(&t), 5);
    assert_eq!(focused_window(&t), Some(2));
    t.switch_workspace(WorkspaceTarget::BackAndForth);
    assert_eq!(ws_num(&t), 1);
}

#[test]
fn moving_the_last_window_away_keeps_the_visible_workspace() {
    let mut t = tree();
    open(&mut t, 1);
    t.move_to_workspace(WorkspaceTarget::Number(2), false)
        .unwrap();
    check(&t);
    assert_eq!(ws_num(&t), 1);
    assert_eq!(t.keyboard_focus(), None);
}

#[test]
fn move_a_whole_split_after_focus_parent() {
    let mut t = tree();
    open(&mut t, 2);
    t.split(Layout::SplitV).unwrap();
    t.add_window(WindowId(3), info("c"));
    t.focus_parent();
    t.move_to_workspace(WorkspaceTarget::Number(2), true)
        .unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "H[V[2 3]]");
}

#[test]
fn move_workspace_to_output() {
    let mut t = tree();
    let o2 = t.add_output("HDMI-A-1", Rect::new(1920, 0, 1920, 1080));
    open(&mut t, 1);
    t.move_workspace_to_output(Right);
    check(&t);
    assert_eq!(t.output_of(win(&t, 1)), o2);
    assert_eq!(focused_window(&t), Some(1));
    let o1 = t.output_by_name("DP-1").unwrap();
    assert!(
        t.visible_workspace(o1).is_some(),
        "the left output got a new workspace"
    );
}

// ---- floating and fullscreen ---------------------------------------------

#[test]
fn floating_toggle_round_trip() {
    let mut t = tree();
    open(&mut t, 2);
    t.set_floating(None).unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "H[1]");
    let r = rect_of(&t, 2);
    assert_eq!(r.center(), HD.center(), "floats centered on the output");
    t.focus_mode_toggle();
    assert_eq!(focused_window(&t), Some(1));
    t.focus_mode_toggle();
    assert_eq!(focused_window(&t), Some(2));
    t.set_floating(None).unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "H[1 2]");
}

#[test]
fn fullscreen_covers_the_output_and_ends_on_new_window() {
    let mut t = tree();
    open(&mut t, 2);
    t.fullscreen_toggle().unwrap();
    let l = t.layout(t.focused_output());
    assert_eq!(l.frames.len(), 1);
    assert_eq!(l.frames[0].content, HD);
    t.focus_direction(Left);
    assert_eq!(focused_window(&t), Some(2), "focus stays while fullscreen");
    t.add_window(WindowId(3), info("c"));
    assert_eq!(t.layout(t.focused_output()).frames.len(), 3);
}

#[test]
fn window_asks_for_fullscreen_and_leaves_it() {
    let mut t = tree();
    open(&mut t, 3);
    t.focus_direction(Left);
    assert_eq!(t.set_window_fullscreen(WindowId(3), true), Ok(true));
    assert_eq!(focused_window(&t), Some(2), "the focus stays");
    assert!(t.is_window_fullscreen(WindowId(3)));
    assert_eq!(rect_of(&t, 3), HD);
    assert_eq!(
        t.set_window_fullscreen(WindowId(3), true),
        Ok(false),
        "the state it has already changes nothing"
    );
    // Another window's request replaces it.
    assert_eq!(t.set_window_fullscreen(WindowId(1), true), Ok(true));
    assert!(!t.is_window_fullscreen(WindowId(3)));
    assert_eq!(
        t.set_window_fullscreen(WindowId(3), false),
        Ok(false),
        "leaving what it does not have changes nothing"
    );
    assert_eq!(t.set_window_fullscreen(WindowId(1), false), Ok(true));
    assert_eq!(t.layout(t.focused_output()).frames.len(), 3);
    assert_eq!(
        t.set_window_fullscreen(WindowId(9), true),
        Err(TreeError::UnknownWindow(WindowId(9)))
    );
    check(&t);
}

#[test]
fn window_on_a_hidden_workspace_goes_fullscreen_there() {
    let mut t = tree();
    open(&mut t, 1);
    t.switch_workspace(WorkspaceTarget::Number(2));
    t.add_window(WindowId(2), info("b"));
    t.switch_workspace(WorkspaceTarget::Number(1));
    assert_eq!(t.set_window_fullscreen(WindowId(2), true), Ok(true));
    assert_eq!(ws_num(&t), 1, "no workspace switch");
    assert_eq!(focused_window(&t), Some(1));
    t.switch_workspace(WorkspaceTarget::Number(2));
    assert_eq!(rect_of(&t, 2), HD);
    check(&t);
}

#[test]
fn errors_say_what_is_wrong() {
    let mut t = tree();
    assert_eq!(
        t.move_direction(Direction::Left),
        Err(TreeError::NothingFocused)
    );
    assert_eq!(t.fullscreen_toggle(), Err(TreeError::NotAWindow));
    assert_eq!(
        t.remove_window(WindowId(9)).unwrap_err().to_string(),
        "no window with id 9"
    );
}

#[test]
fn panels_shrink_tiling_but_not_fullscreen() {
    let mut t = tree();
    open(&mut t, 2);
    let out = t.focused_output();
    t.set_output_usable(out, Some(Rect::new(0, 30, 1920, 1050)));
    assert_eq!(rect_of(&t, 1), Rect::new(0, 30, 960, 1050));
    t.fullscreen_toggle().unwrap();
    assert_eq!(rect_of(&t, 2), HD);
    // Outside the output it is cut; all of it, or nothing left, is `None`.
    t.set_output_usable(out, Some(Rect::new(-10, 0, 1000, 5000)));
    assert_eq!(t.output_usable(out), Rect::new(0, 0, 990, 1080));
    t.set_output_usable(out, Some(Rect::new(5000, 0, 10, 10)));
    assert_eq!(t.output_usable(out), HD);
    // A new output size starts without panels, until they are arranged.
    t.set_output_usable(out, Some(Rect::new(0, 30, 1920, 1050)));
    t.set_output_rect(out, Rect::new(0, 0, 1280, 720));
    assert_eq!(t.output_usable(out), Rect::new(0, 0, 1280, 720));
    check(&t);
}

#[test]
fn window_opens_on_another_workspace_without_taking_focus() {
    let mut t = tree();
    open(&mut t, 1);
    t.add_window_on(WindowId(2), info("b"), 3).unwrap();
    assert_eq!((ws_num(&t), focused_window(&t)), (1, Some(1)));
    t.add_window_on(WindowId(3), info("c"), 3).unwrap();
    t.switch_workspace(WorkspaceTarget::Number(3));
    assert_eq!(ws_shape(&t), "H[2 3]");
    assert_eq!(focused_window(&t), Some(3), "the newest is focused there");
    // On the focused workspace it is a normal new window.
    t.add_window_on(WindowId(4), info("d"), 3).unwrap();
    assert_eq!(focused_window(&t), Some(4));
    assert!(t.add_window_on(WindowId(5), info("e"), 11).is_err());
    check(&t);
}

#[test]
fn tied_workspaces_open_on_their_output() {
    let mut t = Tree::new(TreeOptions {
        workspaces: [(2, "HDMI-A-1"), (3, "Dell U2720Q 42")]
            .into_iter()
            .map(|(n, o)| {
                let w = WorkspaceSettings {
                    outputs: vec![o.to_owned()],
                    ..WorkspaceSettings::default()
                };
                (n, w)
            })
            .collect(),
        ..TreeOptions::default()
    });
    let dp = t.add_output("DP-1", HD);
    // Not connected yet: workspace 2 opens on the focused output.
    t.switch_workspace(WorkspaceTarget::Number(2));
    assert_eq!(t.output_of(t.focused_workspace()), dp);
    t.switch_workspace(WorkspaceTarget::Number(1));

    // A new output shows the first workspace tied to it.
    t.set_output_match("DP-2", "Dell U2720Q 42");
    let dell = t.add_output("DP-2", Rect::new(1920, 0, 1920, 1080));
    assert_eq!(t.workspace_num(t.visible_workspace(dell).unwrap()), 3);

    let hdmi = t.add_output("HDMI-A-1", Rect::new(3840, 0, 1920, 1080));
    // Workspace 2 does not exist (it was empty and left), so it is free
    // and tied here.
    assert_eq!(t.workspace_num(t.visible_workspace(hdmi).unwrap()), 2);

    // Workspace 3 is tied to DP-2 by its match string; a new one opens there.
    t.switch_workspace(WorkspaceTarget::Number(1));
    open(&mut t, 1);
    t.move_to_workspace(WorkspaceTarget::Number(3), false)
        .unwrap();
    let three = t.find_workspace(3).unwrap();
    assert_eq!(t.output_of(three), dell);
    check(&t);
}

// ---- borders and placement -------------------------------------------------

#[test]
fn border_styles_set_content_and_title_bars() {
    let mut t = Tree::new(TreeOptions {
        border: BorderStyle::Normal,
        ..TreeOptions::default()
    });
    t.add_output("DP-1", HD);
    open(&mut t, 1);
    let f = t.layout(t.focused_output()).frames[0].clone();
    assert_eq!(f.content, Rect::new(2, 20, 1916, 1058));
    let title = f.title.expect("normal has a title bar");
    assert_eq!(title.rect, Rect::new(0, 0, 1920, 20));
    assert_eq!(title.title, "a title");
    assert_eq!(title.state, TitleState::Focused);

    t.set_border(BorderCommand::Set(BorderStyle::None)).unwrap();
    let f = t.layout(t.focused_output()).frames[0].clone();
    assert_eq!((f.content, f.title), (HD, None));
    t.set_border(BorderCommand::Pixel(5)).unwrap();
    let f = t.layout(t.focused_output()).frames[0].clone();
    assert_eq!(f.content, HD.shrink(5));
    t.set_border(BorderCommand::Toggle).unwrap();
    assert_eq!(t.border_of(win(&t, 1), false), (BorderStyle::None, 5));
    t.set_border(BorderCommand::Toggle).unwrap();
    assert_eq!(t.border_of(win(&t, 1), false).0, BorderStyle::Normal);

    t.switch_workspace(WorkspaceTarget::Number(2));
    assert_eq!(
        t.set_border(BorderCommand::Toggle),
        Err(TreeError::NotAWindow),
        "a workspace has no border"
    );
}

#[test]
fn tabs_keep_their_title_bars_whatever_the_style() {
    let mut t = Tree::new(TreeOptions {
        border: BorderStyle::Normal,
        ..TreeOptions::default()
    });
    t.add_output("DP-1", HD);
    open(&mut t, 2);
    t.set_layout(Layout::Tabbed);
    let l = t.layout(t.focused_output());
    assert_eq!(l.title_bars.len(), 2);
    assert_eq!(l.frames[0].title, None, "the tab is its title");
    assert_eq!(l.frames[0].content, l.frames[0].rect.shrink(2));
}

#[test]
fn hide_edge_borders_smart_and_both() {
    let mut t = Tree::new(TreeOptions {
        hide_edge_borders: HideEdgeBorders::Smart,
        ..TreeOptions::default()
    });
    t.add_output("DP-1", HD);
    open(&mut t, 1);
    assert_eq!(t.layout(t.focused_output()).frames[0].content, HD);
    open_more(&mut t, 2);
    let l = t.layout(t.focused_output());
    assert_eq!(
        l.frames[0].content,
        l.frames[0].rect.shrink(2),
        "two: borders"
    );

    t.options.hide_edge_borders = HideEdgeBorders::Both;
    let l = t.layout(t.focused_output());
    // Left window: no border on the left, top and bottom; one on the right.
    assert_eq!(l.frames[0].content, Rect::new(0, 0, 958, 1080));
    assert_eq!(l.frames[1].content, Rect::new(962, 0, 958, 1080));
}

/// Opens window `id` named by its number.
fn open_more(t: &mut Tree, id: u64) {
    t.add_window(WindowId(id), info(&id.to_string()));
    check(t);
}

#[test]
fn placed_windows_float_sized_and_on_their_workspace() {
    let mut t = tree();
    open(&mut t, 1);
    let p = Placement {
        floating: true,
        size: Some([Length::Px(400), Length::Px(300)]),
        position: Position::At([Length::Percent(100), Length::Percent(100)]),
        ..Placement::default()
    };
    t.add_window_placed(WindowId(2), info("b"), &p);
    check(&t);
    assert!(t.is_floating(win(&t, 2)));
    assert_eq!(focused_window(&t), Some(2));
    // 400 × 300 inside a `normal` border, in the bottom right corner.
    assert_eq!(rect_of(&t, 2), Rect::new(1516, 758, 404, 322));

    // Elsewhere: opens there without taking the focus …
    let away = Placement {
        workspace: Some(5),
        ..Placement::default()
    };
    t.add_window_placed(WindowId(3), info("c"), &away);
    check(&t);
    assert_eq!((ws_num(&t), focused_window(&t)), (1, Some(2)));
    // … unless it has `focus`.
    let prompt = Placement {
        workspace: Some(6),
        focus: true,
        floating: true,
        ..Placement::default()
    };
    t.add_window_placed(WindowId(4), info("d"), &prompt);
    check(&t);
    assert_eq!((ws_num(&t), focused_window(&t)), (6, Some(4)));
    // Closed, the focus goes back to where it was on that workspace.
    t.remove_window(WindowId(4)).unwrap();
    check(&t);
}

#[test]
fn a_window_that_turns_out_to_be_a_dialog_floats_on_its_parent() {
    let mut t = tree();
    open(&mut t, 2);
    assert_eq!(ws_shape(&t), "H[1 2]");
    let dialog = Placement {
        floating: true,
        border: Some(BorderStyle::None),
        parent: Some(WindowId(1)),
        preferred: Some((400, 300)),
        ..Placement::default()
    };
    t.float_placed(WindowId(2), &dialog).unwrap();
    check(&t);
    assert!(t.is_floating(win(&t, 2)));
    assert_eq!(ws_shape(&t), "H[1]", "window 1 takes the space back");
    assert_eq!(focused_window(&t), Some(2), "it keeps the focus");
    assert_eq!(t.border_of(win(&t, 2), true).0, BorderStyle::None);
    // Centred on its parent, which now fills the output.
    assert_eq!(rect_of(&t, 2), Rect::new(760, 390, 400, 300));
    // Again, or a placement that tiles: nothing changes.
    t.float_placed(WindowId(2), &dialog).unwrap();
    t.float_placed(WindowId(1), &Placement::default()).unwrap();
    check(&t);
    assert_eq!(ws_shape(&t), "H[1]");
    assert!(t.float_placed(WindowId(9), &dialog).is_err());
}

#[test]
fn a_floating_window_takes_the_fixed_size_it_names_late() {
    let mut t = tree();
    let opened = Placement {
        floating: true,
        ..Placement::default()
    };
    t.add_window_placed(WindowId(1), info("gcr-prompter"), &opened);
    let mut fixed = Placement {
        border: Some(BorderStyle::None),
        preferred: Some((450, 220)),
        ..opened
    };
    t.refit_floating(WindowId(1), &fixed, true).unwrap();
    check(&t);
    assert_eq!(rect_of(&t, 1), Rect::new(735, 430, 450, 220));
    assert_eq!(t.border_of(win(&t, 1), true).0, BorderStyle::None);

    // Another size later keeps its centre and its own border.
    t.move_direction(Left).unwrap();
    t.set_border(BorderCommand::Set(BorderStyle::Pixel))
        .unwrap();
    let center = rect_of(&t, 1).center();
    fixed.preferred = Some((450, 260));
    t.refit_floating(WindowId(1), &fixed, false).unwrap();
    check(&t);
    let r = rect_of(&t, 1);
    assert_eq!((r.width, r.height), (454, 264));
    assert_eq!(r.center(), center);
    assert_eq!(t.border_of(win(&t, 1), true).0, BorderStyle::Pixel);

    // A tiled window stays as it is.
    t.add_window(WindowId(2), info("b"));
    let before = rect_of(&t, 2);
    t.refit_floating(WindowId(2), &fixed, true).unwrap();
    assert_eq!(rect_of(&t, 2), before);
    assert!(t.refit_floating(WindowId(9), &fixed, true).is_err());
}

#[test]
fn a_dialog_is_centred_on_its_parent_and_clamped() {
    let mut t = Tree::new(TreeOptions {
        floating_border: BorderStyle::None,
        ..TreeOptions::default()
    });
    t.add_output("DP-1", HD);
    open(&mut t, 2);
    let p = Placement {
        floating: true,
        parent: Some(WindowId(1)),
        preferred: Some((300, 5000)),
        ..Placement::default()
    };
    t.add_window_placed(WindowId(3), info("c"), &p);
    let r = rect_of(&t, 3);
    assert_eq!((r.width, r.height), (300, 1080), "clamped to max-size");
    assert_eq!(r.center().0, rect_of(&t, 1).center().0);
    // The window's own minimum wins over `[floating]`.
    let p = Placement {
        floating: true,
        min_size: Some((50, 2000)),
        size: Some([Length::Px(10), Length::Px(10)]),
        ..Placement::default()
    };
    t.add_window_placed(WindowId(4), info("d"), &p);
    let r = rect_of(&t, 4);
    assert_eq!((r.width, r.height), (100, 2000));
}

#[test]
fn workspace_settings_give_layout_and_output_fallbacks() {
    let mut t = Tree::new(TreeOptions {
        workspaces: [
            (
                2,
                WorkspaceSettings {
                    layout: Some(Layout::Tabbed),
                    ..WorkspaceSettings::default()
                },
            ),
            (
                9,
                WorkspaceSettings {
                    outputs: vec!["HDMI-A-1".into(), "eDP-1".into()],
                    ..WorkspaceSettings::default()
                },
            ),
        ]
        .into_iter()
        .collect(),
        ..TreeOptions::default()
    });
    let dp = t.add_output("DP-1", HD);
    t.switch_workspace(WorkspaceTarget::Number(2));
    open(&mut t, 1);
    open(&mut t, 2);
    assert_eq!(ws_shape(&t), "T[1 2]");
    // Neither output of workspace 9 is connected: the focused one.
    t.switch_workspace(WorkspaceTarget::Number(9));
    assert_eq!(t.output_of(t.focused_workspace()), dp);
    t.switch_workspace(WorkspaceTarget::Number(2));
    // The second is connected: it falls back to that one.
    let edp = t.add_output("eDP-1", Rect::new(1920, 0, 1920, 1080));
    t.switch_workspace(WorkspaceTarget::Number(2));
    assert_eq!(t.tied_output(9), Some(edp));
    // The first wins once it is there.
    let hdmi = t.add_output("HDMI-A-1", Rect::new(3840, 0, 1920, 1080));
    assert_eq!(t.tied_output(9), Some(hdmi));
    check(&t);
}
