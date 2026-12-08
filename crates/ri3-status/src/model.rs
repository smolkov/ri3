//! What the bars show, made from IPC replies. No I/O, so it is tested
//! with plain JSON.

use std::collections::BTreeMap;

use ri3_core::config::BarWorkspaces;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub num: u8,
    pub output: String,
    pub focused: bool,
}

/// A workspace's button on one bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub num: u8,
    pub label: String,
    pub focused: bool,
    /// `false` for a persistent workspace that does not exist.
    pub exists: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// All workspaces, in number order.
    pub workspaces: Vec<Workspace>,
    /// The binding mode.
    pub mode: String,
    /// The focused window's title; empty when no window has focus.
    pub title: String,
    /// Output names and their match strings, `"<make> <model> <serial>"`.
    pub output_matches: BTreeMap<String, String>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            workspaces: Vec::new(),
            mode: "default".into(),
            title: String::new(),
            output_matches: BTreeMap::new(),
        }
    }
}

/// What to ask ri3 again after an event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refresh {
    pub workspaces: bool,
    pub title: bool,
    pub outputs: bool,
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

    /// Reads the outputs' match strings from a `get_outputs` reply.
    pub fn set_outputs(&mut self, reply: &Value) {
        self.output_matches = reply
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| {
                let name = o["name"].as_str()?.to_owned();
                let matches = o["match"].as_str().unwrap_or_default().to_owned();
                Some((name, matches))
            })
            .collect();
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
                outputs: false,
            },
            Some("window") => Refresh {
                workspaces: matches!(event["change"].as_str(), Some("new" | "close")),
                title: true,
                outputs: false,
            },
            Some("output") => Refresh {
                workspaces: true,
                title: false,
                outputs: true,
            },
            _ => Refresh::default(),
        }
    }

    /// The workspaces on `output`.
    pub fn workspaces_on<'a>(&'a self, output: &'a str) -> impl Iterator<Item = &'a Workspace> {
        self.workspaces.iter().filter(move |w| w.output == output)
    }

    /// The buttons of the bar on `output`, in number order: its
    /// workspaces, and the persistent ones that do not exist and belong
    /// there, by their `output` or else on the focused output.
    pub fn shown_on(&self, output: &str, config: &BarWorkspaces) -> Vec<Shown> {
        let focused_output = self
            .workspaces
            .iter()
            .find(|w| w.focused)
            .map(|w| w.output.as_str());
        let mut list: Vec<Shown> = self
            .workspaces_on(output)
            .map(|w| Shown {
                num: w.num,
                label: config.label_of(w.num),
                focused: w.focused,
                exists: true,
            })
            .collect();
        for (&num, ws) in &config.each {
            if !ws.persistent || self.workspaces.iter().any(|w| w.num == num) {
                continue;
            }
            let home = ws
                .output
                .iter()
                .find_map(|want| {
                    self.output_matches
                        .iter()
                        .find(|(name, matches)| *name == want || *matches == want)
                        .map(|(name, _)| name.as_str())
                })
                .or(focused_output);
            if home == Some(output) {
                list.push(Shown {
                    num,
                    label: config.label_of(num),
                    focused: false,
                    exists: false,
                });
            }
        }
        list.sort_by_key(|s| s.num);
        list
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
        let refresh = |workspaces, title, outputs| Refresh {
            workspaces,
            title,
            outputs,
        };
        assert_eq!(r, refresh(true, true, false));
        let r = m.on_event(&json!({"event": "workspace", "change": "init", "num": 4}));
        assert_eq!(r, refresh(true, false, false));
        let r = m.on_event(&json!({"event": "window", "change": "title"}));
        assert_eq!(r, refresh(false, true, false));
        let r = m.on_event(&json!({"event": "window", "change": "close"}));
        assert_eq!(r, refresh(true, true, false));
        let r = m.on_event(&json!({"event": "output", "change": "added"}));
        assert_eq!(r, refresh(true, false, true));
        assert_eq!(m.on_event(&json!({"event": "bar"})), Refresh::default());
    }

    #[test]
    fn labels_and_persistent_workspaces() {
        use ri3_core::config::WorkspaceLabel;
        let one = |name: &str, persistent, output: &[&str]| WorkspaceLabel {
            name: name.into(),
            persistent,
            output: output.iter().map(|&o| o.to_owned()).collect(),
            ..WorkspaceLabel::default()
        };
        let config = BarWorkspaces {
            each: [
                (1, one("term", true, &[])),
                (3, one("mail", false, &[])),
                (5, one("web", true, &[])),
                (9, one("chat", true, &["Dell U2720Q 42", "eDP-1"])),
            ]
            .into_iter()
            .collect(),
            ..BarWorkspaces::default()
        };
        let mut m = Model::default();
        m.set_workspaces(&json!([
            {"num": 1, "output": "DP-1", "focused": false},
            {"num": 4, "output": "DP-1", "focused": true},
            {"num": 2, "output": "eDP-1", "focused": false},
        ]));
        m.set_outputs(&json!([
            {"name": "DP-1", "match": "Acme X 1"},
            {"name": "eDP-1", "match": "BOE 0x1 "},
        ]));
        let on = |m: &Model, o| -> Vec<(u8, String, bool)> {
            m.shown_on(o, &config)
                .into_iter()
                .map(|s| (s.num, s.label, s.exists))
                .collect()
        };
        // 5 goes to the focused output, 9 to its fallback eDP-1; 3 is not
        // persistent.
        assert_eq!(
            on(&m, "DP-1"),
            [
                (1, "1: term".into(), true),
                (4, "4".into(), true),
                (5, "5: web".into(), false)
            ]
        );
        assert_eq!(
            on(&m, "eDP-1"),
            [(2, "2".into(), true), (9, "9: chat".into(), false)]
        );
        // Its first output by match string wins once connected.
        m.set_outputs(&json!([
            {"name": "DP-1", "match": "Acme X 1"},
            {"name": "eDP-1", "match": "BOE 0x1 "},
            {"name": "DP-2", "match": "Dell U2720Q 42"},
        ]));
        assert_eq!(on(&m, "DP-2"), [(9, "9: chat".into(), false)]);
    }

    #[test]
    fn clicks_and_scrolls_are_commands() {
        assert_eq!(click_command(10), "workspace 10");
        assert_eq!(scroll_command(1.0), Some("workspace prev"));
        assert_eq!(scroll_command(-0.5), Some("workspace next"));
        assert_eq!(scroll_command(0.0), None);
    }
}
