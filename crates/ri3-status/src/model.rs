//! What the bars show, made from IPC replies. No I/O, so it is tested
//! with plain JSON.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub num: u8,
    pub output: String,
    pub focused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// All workspaces, in number order.
    pub workspaces: Vec<Workspace>,
    /// The binding mode.
    pub mode: String,
    /// The focused window's title; empty when no window has focus.
    pub title: String,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            workspaces: Vec::new(),
            mode: "default".into(),
            title: String::new(),
        }
    }
}

/// What to ask ri3 again after an event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refresh {
    pub workspaces: bool,
    pub title: bool,
}

impl Model {
    /// Reads a `get_workspaces` reply.
    pub fn set_workspaces(&mut self, reply: &Value) {
        let mut list: Vec<Workspace> = reply
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| {
                Some(Workspace {
                    num: u8::try_from(w["num"].as_u64()?).ok()?,
                    output: w["output"].as_str()?.to_owned(),
                    focused: w["focused"] == true,
                })
            })
            .collect();
        list.sort_by_key(|w| w.num);
        self.workspaces = list;
    }

    /// Reads the focused window's title from a `get_tree` reply.
    pub fn set_title_from_tree(&mut self, tree: &Value) {
        self.title = focused_title(tree).unwrap_or_default();
    }

    /// Applies what an event says directly, and returns what to read
    /// again.
    pub fn on_event(&mut self, event: &Value) -> Refresh {
        match event["event"].as_str() {
            Some("mode") => {
                self.mode = event["name"].as_str().unwrap_or("default").to_owned();
                Refresh::default()
            }
            Some("workspace") => Refresh {
                workspaces: true,
                title: event["change"] == "focus",
            },
            Some("window") => Refresh {
                workspaces: matches!(event["change"].as_str(), Some("new" | "close")),
                title: true,
            },
            Some("output") => Refresh {
                workspaces: true,
                title: false,
            },
            _ => Refresh::default(),
        }
    }

    /// The workspaces to show on the bar of `output`.
    pub fn workspaces_on<'a>(&'a self, output: &'a str) -> impl Iterator<Item = &'a Workspace> {
        self.workspaces.iter().filter(move |w| w.output == output)
    }

    /// The mode to show, if any: nothing in the default mode.
    pub fn shown_mode(&self) -> Option<&str> {
        (self.mode != "default").then_some(self.mode.as_str())
    }
}

/// The title of the focused node, if it is a window.
fn focused_title(node: &Value) -> Option<String> {
    if node["focused"] == true {
        return (node["type"] == "window").then(|| node["title"].as_str().unwrap_or("").to_owned());
    }
    ["nodes", "floating_nodes"]
        .iter()
        .flat_map(|k| node[*k].as_array().into_iter().flatten())
        .find_map(focused_title)
}

/// The command for a click on workspace `num`.
pub fn click_command(num: u8) -> String {
    format!("workspace {num}")
}

/// The command for scrolling over the workspaces: up is the previous
/// workspace, down the next. `y` is positive when scrolling up.
pub fn scroll_command(y: f32) -> Option<&'static str> {
    if y > 0.0 {
        Some("workspace prev")
    } else if y < 0.0 {
        Some("workspace next")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn workspaces_per_output_in_number_order() {
        let mut m = Model::default();
        m.set_workspaces(&json!([
            {"num": 3, "output": "DP-1", "focused": false},
            {"num": 1, "output": "eDP-1", "focused": false},
            {"num": 2, "output": "DP-1", "focused": true},
        ]));
        let on_dp: Vec<u8> = m.workspaces_on("DP-1").map(|w| w.num).collect();
        assert_eq!(on_dp, [2, 3]);
        assert!(m.workspaces_on("DP-1").next().unwrap().focused);
        assert_eq!(m.workspaces_on("eDP-1").count(), 1);
        assert_eq!(m.workspaces_on("HDMI-A-1").count(), 0);
    }

    #[test]
    fn title_is_the_focused_window_or_nothing() {
        let tree = |focused_window: bool| {
            json!({"type": "root", "focused": false, "nodes": [
                {"type": "output", "focused": false, "nodes": [
                    {"type": "workspace", "focused": !focused_window, "nodes": [
                        {"type": "window", "focused": false, "title": "other", "nodes": [], "floating_nodes": []}
                    ], "floating_nodes": [
                        {"type": "window", "focused": focused_window, "title": "foot — ~", "nodes": [], "floating_nodes": []}
                    ]}
                ], "floating_nodes": []}
            ], "floating_nodes": []})
        };
        let mut m = Model::default();
        m.set_title_from_tree(&tree(true));
        assert_eq!(m.title, "foot — ~");
        m.set_title_from_tree(&tree(false));
        assert_eq!(m.title, "");
    }

    #[test]
    fn events_update_or_ask_again() {
        let mut m = Model::default();
        assert_eq!(m.shown_mode(), None);
        assert_eq!(
            m.on_event(&json!({"event": "mode", "name": "resize"})),
            Refresh::default()
        );
        assert_eq!(m.shown_mode(), Some("resize"));
        m.on_event(&json!({"event": "mode", "name": "default"}));
        assert_eq!(m.shown_mode(), None);

        let r = m.on_event(&json!({"event": "workspace", "change": "focus", "num": 2}));
        assert_eq!(
            r,
            Refresh {
                workspaces: true,
                title: true
            }
        );
        let r = m.on_event(&json!({"event": "workspace", "change": "init", "num": 4}));
        assert_eq!(
            r,
            Refresh {
                workspaces: true,
                title: false
            }
        );
        let r = m.on_event(&json!({"event": "window", "change": "title"}));
        assert_eq!(
            r,
            Refresh {
                workspaces: false,
                title: true
            }
        );
        let r = m.on_event(&json!({"event": "window", "change": "close"}));
        assert_eq!(
            r,
            Refresh {
                workspaces: true,
                title: true
            }
        );
        assert_eq!(m.on_event(&json!({"event": "bar"})), Refresh::default());
    }

    #[test]
    fn clicks_and_scrolls_are_commands() {
        assert_eq!(click_command(10), "workspace 10");
        assert_eq!(scroll_command(1.0), Some("workspace prev"));
        assert_eq!(scroll_command(-0.5), Some("workspace next"));
        assert_eq!(scroll_command(0.0), None);
    }
}
