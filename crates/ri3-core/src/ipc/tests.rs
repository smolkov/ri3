use super::*;
use crate::command;
use crate::geometry::Rect;
use crate::tree::{TreeOptions, WindowInfo};

struct State(Tree);

impl Handler for State {
    fn command(&mut self, text: &str) -> Result<(), String> {
        command::run(&mut self.0, text)
            .map(drop)
            .map_err(|e| e.to_string())
    }
    fn tree(&self) -> &Tree {
        &self.0
    }
}

fn state() -> State {
    let mut tree = Tree::new(TreeOptions::default());
    tree.add_output("DP-1", Rect::new(0, 0, 1000, 500));
    for (i, app) in [(1, "foot"), (2, "firefox")] {
        tree.add_window(
            WindowId(i),
            WindowInfo {
                app_id: app.into(),
                title: format!("{app} title"),
            },
        );
    }
    State(tree)
}

fn ask(conn: &mut Connection, s: &mut State, line: &str) -> Value {
    let out = conn.receive(format!("{line}\n").as_bytes(), s).unwrap();
    assert_eq!(out.len(), 1, "{out:?}");
    serde_json::from_str(&out[0]).unwrap()
}

#[test]
fn command_replies_ok_or_error() {
    let (mut c, mut s) = (Connection::default(), state());
    assert_eq!(
        ask(
            &mut c,
            &mut s,
            r#"{"type":"command","command":"workspace 3"}"#
        ),
        json!({"ok": true})
    );
    assert_eq!(s.0.workspace_num(s.0.focused_workspace()), 3);
    assert_eq!(
        ask(&mut c, &mut s, r#"{"type":"command","command":"jump"}"#),
        json!({"ok": false, "error": "`jump`: unknown command `jump`"})
    );
    let bad = ask(&mut c, &mut s, r#"{"type":"fly"}"#);
    assert_eq!(bad["ok"], false);
    assert!(bad["error"].as_str().unwrap().starts_with("bad request"));
}

#[test]
fn lines_may_arrive_in_pieces_and_together() {
    let (mut c, mut s) = (Connection::default(), state());
    assert!(
        c.receive(br#"{"type":"get_out"#, &mut s)
            .unwrap()
            .is_empty()
    );
    let out = c
        .receive(b"puts\"}\n\n{\"type\":\"get_workspaces\"}\n", &mut s)
        .unwrap();
    assert_eq!(out.len(), 2);
    assert!(out.iter().all(|l| l.ends_with('\n')));
    assert!(c.receive(&vec![b'x'; MAX_LINE + 1], &mut s).is_err());
}

#[test]
fn tree_shows_windows_with_rects() {
    let (mut c, mut s) = (Connection::default(), state());
    let tree = ask(&mut c, &mut s, r#"{"type":"get_tree"}"#);
    assert_eq!(tree["type"], "root");
    let outputs = tree["nodes"].as_array().unwrap();
    let hidden = outputs
        .iter()
        .find(|o| o["name"] == "__ri3_none__")
        .unwrap();
    assert_eq!(hidden["active"], false);
    let output = outputs.iter().find(|o| o["name"] == "DP-1").unwrap();
    assert_eq!(output["active"], true);
    let ws = &output["nodes"][0];
    assert_eq!(
        (ws["type"].clone(), ws["num"].clone()),
        (json!("workspace"), json!(1))
    );
    assert_eq!(ws["layout"], "splith");
    let windows = ws["nodes"].as_array().unwrap();
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[1]["app_id"], "firefox");
    assert_eq!(windows[1]["focused"], true);
    assert_eq!(windows[0]["rect"]["width"], 500);
}

#[test]
fn workspaces_and_outputs() {
    let (mut c, mut s) = (Connection::default(), state());
    s.0.options.workspaces.insert(
        2,
        crate::tree::WorkspaceSettings {
            name: "web".into(),
            icon: "W".into(),
            ..Default::default()
        },
    );
    s.0.switch_workspace(crate::tree::WorkspaceTarget::Number(2));
    let ws = ask(&mut c, &mut s, r#"{"type":"get_workspaces"}"#);
    assert_eq!(
        (ws[1]["name"].clone(), ws[1]["icon"].clone()),
        (json!("web"), json!("W"))
    );
    assert_eq!(ws[0]["name"], "");
    let nums: Vec<_> = ws
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["num"].clone())
        .collect();
    assert_eq!(nums, [json!(1), json!(2)]);
    assert_eq!(ws[1]["focused"], true);
    assert_eq!(ws[0]["visible"], false);
    let out = ask(&mut c, &mut s, r#"{"type":"get_outputs"}"#);
    assert_eq!(out[0]["current_workspace"], 2);
}

#[test]
fn only_subscribed_events_are_sent() {
    let (mut c, mut s) = (Connection::default(), state());
    let ev = Event::Mode {
        name: "resize".into(),
    };
    assert_eq!(c.event_line(&ev), None);
    assert_eq!(
        ask(&mut c, &mut s, r#"{"type":"subscribe","events":["mode"]}"#),
        json!({"ok": true})
    );
    assert_eq!(
        c.event_line(&ev).as_deref(),
        Some("{\"event\":\"mode\",\"name\":\"resize\"}\n")
    );
    assert_eq!(c.event_line(&Event::Reload), None);
}

#[test]
fn snapshots_give_events() {
    let mut s = state();
    let before = Snapshot::take(&s.0);
    s.0.remove_window(WindowId(1)).unwrap();
    s.0.add_window(WindowId(3), WindowInfo::default());
    s.0.set_window_info(
        WindowId(2),
        WindowInfo {
            app_id: "firefox".into(),
            title: "new".into(),
        },
    )
    .unwrap();
    s.0.switch_workspace(crate::tree::WorkspaceTarget::Number(4));
    let events = before.events(&Snapshot::take(&s.0));
    let summary: Vec<String> = events
        .iter()
        .map(|e| match e {
            Event::Window { change, id, .. } => format!("window {change} {id}"),
            Event::Workspace { change, num, old } => format!("workspace {change} {num} {old:?}"),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        summary,
        [
            "window close 1",
            "window title 2",
            "window new 3",
            "workspace init 4 None",
            "workspace focus 4 Some(1)"
        ]
    );
    let after = Snapshot::take(&s.0);
    assert!(after.events(&after).is_empty());
}

#[test]
fn workspace_and_output_events() {
    let mut s = state();
    let before = Snapshot::take(&s.0);
    s.0.add_output("HDMI-A-1", crate::geometry::Rect::new(1920, 0, 1280, 1024));
    let added = before.events(&Snapshot::take(&s.0));
    assert!(matches!(
        added.as_slice(),
        [Event::Output { change: "added", name, .. }, ..] if name == "HDMI-A-1"
    ));
    // The new output shows a new workspace.
    assert!(
        added
            .iter()
            .any(|e| matches!(e, Event::Workspace { change: "init", .. }))
    );

    let before = Snapshot::take(&s.0);
    s.0.remove_output("HDMI-A-1").unwrap();
    let removed = before.events(&Snapshot::take(&s.0));
    let last = removed.last().unwrap();
    assert!(matches!(last, Event::Output { change: "removed", name, .. } if name == "HDMI-A-1"));
    let line = event_line(last);
    assert!(line.starts_with(r#"{"event":"output","change":"removed","name":"HDMI-A-1","rect":{"#));

    // A workspace left empty when focus moves away is gone.
    let before = Snapshot::take(&s.0);
    s.0.switch_workspace(crate::tree::WorkspaceTarget::Number(5));
    let mid = Snapshot::take(&s.0);
    s.0.switch_workspace(crate::tree::WorkspaceTarget::Number(1));
    let events = mid.events(&Snapshot::take(&s.0));
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Workspace {
            change: "empty",
            num: 5,
            ..
        }
    )));
    assert!(before.events(&mid).iter().any(|e| matches!(
        e,
        Event::Workspace {
            change: "init",
            num: 5,
            ..
        }
    )));
}

#[test]
fn bar_config_and_bar_event() {
    let (mut c, mut s) = (Connection::default(), state());
    let bar = ask(&mut c, &mut s, r#"{"type":"get_bar_config"}"#);
    assert_eq!(bar["enabled"], true);
    assert_eq!(bar["height"], 26);
    assert_eq!(bar["blocks"][0]["type"], "network");
    assert_eq!(bar["blocks"][3]["type"], "clock");
    ask(
        &mut c,
        &mut s,
        r#"{"type":"subscribe","events":["bar","output"]}"#,
    );
    assert_eq!(
        c.event_line(&Event::Bar).as_deref(),
        Some("{\"event\":\"bar\"}\n")
    );
}

#[test]
fn sound_config_ui_event_and_layer_focus() {
    let (mut c, mut s) = (Connection::default(), state());
    assert_eq!(
        ask(&mut c, &mut s, r#"{"type":"get_sound_config"}"#),
        json!({"step": 5})
    );
    let tree = ask(&mut c, &mut s, r#"{"type":"get_tree"}"#);
    assert_eq!(tree["layer_focus"], Value::Null);
    let event = Event::ui(crate::command::UiAction::VolumeMuteToggle, "DP-1");
    assert!(!c.is_subscribed(EventKind::Ui));
    assert_eq!(c.event_line(&event), None);
    ask(&mut c, &mut s, r#"{"type":"subscribe","events":["ui"]}"#);
    assert!(c.is_subscribed(EventKind::Ui));
    assert_eq!(
        c.event_line(&event).as_deref(),
        Some("{\"event\":\"ui\",\"action\":\"volume mute toggle\",\"output\":\"DP-1\"}\n")
    );
}

#[test]
fn bindings_of_the_current_mode_with_mod_replaced() {
    let (mut c, mut s) = (Connection::default(), state());
    let reply = ask(&mut c, &mut s, r#"{"type":"get_bindings"}"#);
    assert_eq!(reply["mode"], "default");
    assert_eq!(reply["modes"][0], "default");
    let bindings = reply["bindings"].as_array().unwrap();
    assert!(bindings.contains(&json!({"keys": "Super+Shift+p", "command": "command-panel"})));
    let config = Config::parse("[keys.modes.resize]\n\"Escape\" = \"mode default\"\n").unwrap();
    let b = Bindings::new(&config, "resize");
    assert_eq!(b.modes, ["default", "resize"]);
    assert_eq!(
        b.bindings,
        [BindingInfo {
            keys: "escape".into(),
            command: "mode default".into()
        }]
    );
}

#[test]
fn runner_config_has_the_terminal_and_the_bar_font() {
    let (mut c, mut s) = (Connection::default(), state());
    let reply = ask(&mut c, &mut s, r#"{"type":"get_runner_config"}"#);
    assert_eq!(
        reply,
        json!({"terminal": "foot", "font": {"family": "sans", "size": 10.0}})
    );
    let back: RunnerConfig = serde_json::from_value(reply).unwrap();
    assert_eq!(back, RunnerConfig::default());
}

#[test]
fn locked_in_the_tree_and_the_lock_event() {
    let (mut c, mut s) = (Connection::default(), state());
    let tree = ask(&mut c, &mut s, r#"{"type":"get_tree"}"#);
    assert_eq!(tree["locked"], json!(false));
    ask(&mut c, &mut s, r#"{"type":"subscribe","events":["lock"]}"#);
    assert_eq!(
        c.event_line(&Event::lock(true)).as_deref(),
        Some("{\"event\":\"lock\",\"change\":\"locked\"}\n")
    );
    assert_eq!(
        c.event_line(&Event::lock(false)).as_deref(),
        Some("{\"event\":\"lock\",\"change\":\"unlocked\"}\n")
    );
}

#[test]
fn config_path_and_the_settings_event() {
    let (mut c, mut s) = (Connection::default(), state());
    let reply = ask(&mut c, &mut s, r#"{"type":"get_config"}"#);
    assert_eq!(reply, json!({"path": null, "host": null}));
    ask(
        &mut c,
        &mut s,
        r#"{"type":"subscribe","events":["settings"]}"#,
    );
    assert_eq!(
        c.event_line(&Event::Settings {
            page: Some("input")
        })
        .as_deref(),
        Some("{\"event\":\"settings\",\"page\":\"input\"}\n")
    );
}

#[test]
fn the_notice_event() {
    use crate::notice::{Level, Notice};
    let base = std::time::Duration::from_secs(3);
    let mut s = state();
    let mut c = Connection::default();
    ask(
        &mut c,
        &mut s,
        r#"{"type":"subscribe","events":["notice"]}"#,
    );
    let error = Event::notice(&Notice::reload_failed("line 12: x"), "DP-1", base);
    assert_eq!(
        c.event_line(&error).as_deref(),
        Some(
            "{\"event\":\"notice\",\"level\":\"error\",\"text\":\"Config not reloaded\\nline 12: x; the old config stays\",\"output\":\"DP-1\",\"timeout\":null}\n"
        )
    );
    let info = Event::notice(&Notice::new(Level::Info, "hi"), "DP-1", base);
    assert!(c.event_line(&info).unwrap().contains("\"timeout\":3"));
    let warning = Event::notice(&Notice::new(Level::Warning, "hm"), "DP-1", base);
    assert!(c.event_line(&warning).unwrap().contains("\"timeout\":6"));
    assert_eq!(c.event_line(&Event::Reload), None);
}

#[test]
fn the_session_dialog_event_lists_the_power_actions() {
    use crate::command::PowerAction;
    let e = Event::session_dialog("DP-1", &[PowerAction::Suspend, PowerAction::PowerOff]);
    assert_eq!(
        event_line(&e),
        "{\"event\":\"ui\",\"action\":\"session-dialog\",\"output\":\"DP-1\",\"actions\":[\"suspend\",\"poweroff\"]}\n"
    );
    let none = Event::session_dialog("DP-1", &[]);
    assert!(event_line(&none).contains("\"actions\":[]"));
}
