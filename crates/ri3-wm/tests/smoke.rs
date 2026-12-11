//! Smoke test: starts `ri3 --headless`, drives it with `ri3msg` and
//! checks the state through IPC, with a test client's window and panel.

mod client;
#[path = "client/clipboard.rs"]
mod clipboard;
#[path = "client/locker.rs"]
mod locker;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

struct Ri3 {
    child: Child,
    runtime: PathBuf,
    socket: PathBuf,
}

impl Ri3 {
    /// Starts ri3 with `config` in a runtime directory of its own.
    fn start(name: &str, config: &str) -> Self {
        Self::start_with(name, config, &[])
    }

    /// Starts ri3 with extra environment variables.
    fn start_with(name: &str, config: &str, env: &[(&str, &str)]) -> Self {
        Self::start_opt(name, Some(config), env)
    }

    /// Starts ri3; `None` leaves no file at the config path.
    fn start_opt(name: &str, config: Option<&str>, env: &[(&str, &str)]) -> Self {
        let runtime = std::env::temp_dir().join(format!("ri3-smoke-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runtime);
        std::fs::create_dir_all(&runtime).unwrap();
        if let Some(config) = config {
            // Xwayland only where it is tested: a killed ri3 leaves its
            // display's lock behind, and those that start at the same
            // time would take it from each other.
            let keep = ["xwayland", "screenshot-clipboard", "first-start-again"];
            let x11 = keep.contains(&name);
            let off = if x11 || config.contains("[xwayland]") {
                ""
            } else {
                "\n[xwayland]\nenabled = false\n"
            };
            std::fs::write(runtime.join("config"), format!("{config}{off}")).unwrap();
        }
        let child = Command::new(env!("CARGO_BIN_EXE_ri3"))
            .args(["--headless", "--config"])
            .arg(runtime.join("config"))
            .env("XDG_RUNTIME_DIR", &runtime)
            .env_remove("RI3_SOCK")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("RI3_HEADLESS_OUTPUTS")
            .envs(env.iter().copied())
            .spawn()
            .unwrap();
        let socket = runtime.join("ri3/ipc.sock");
        let ri3 = Self {
            child,
            runtime,
            socket,
        };
        ri3.wait_for(|| UnixStream::connect(&ri3.socket).is_ok());
        ri3
    }

    #[track_caller]
    fn wait_for(&self, mut ok: impl FnMut() -> bool) {
        let start = Instant::now();
        while !ok() {
            assert!(start.elapsed() < Duration::from_secs(10), "timed out");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn msg(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ri3msg"))
            .arg("-s")
            .arg(&self.socket)
            .args(args)
            .output()
            .unwrap()
    }

    fn config(&self, config: &str) {
        std::fs::write(self.runtime.join("config"), config).unwrap();
        assert_eq!(self.json(&["reload"]), json!({"ok": true}));
    }

    /// The usable area of the first output.
    fn usable(&self) -> Value {
        self.json(&["-t", "get_outputs"])[0]["usable"].clone()
    }

    fn json(&self, args: &[&str]) -> Value {
        let out = self.msg(args);
        assert!(out.status.success(), "{args:?}: {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

impl Drop for Ri3 {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.runtime);
    }
}

/// The tiled window named `app_id` in the tree, if there is one.
fn window(tree: &Value, app_id: &str) -> Option<Value> {
    if tree["type"] == "window" && tree["app_id"] == app_id {
        return Some(tree.clone());
    }
    tree["nodes"]
        .as_array()?
        .iter()
        .find_map(|n| window(n, app_id))
}

/// The window named `app_id`, tiled or floating.
fn any_window(tree: &Value, app_id: &str) -> Option<Value> {
    if tree["type"] == "window" && tree["app_id"] == app_id {
        return Some(tree.clone());
    }
    ["nodes", "floating_nodes"]
        .iter()
        .filter_map(|k| tree[k].as_array())
        .flatten()
        .find_map(|n| any_window(n, app_id))
}

#[test]
fn rules_float_the_settings_window_and_set_borders() {
    let config = "[bar]\nenabled = false\n\n\
        [windows]\nborder = \"normal\"\n\n\
        [[window]]\napp-id = \"^small$\"\nfloating = true\nsize = [400, 300]\n\
        position = [\"0%\", \"100%\"]\nborder = \"none\"\n";
    let ri3 = Ri3::start("rules", config);
    let wayland = ri3.runtime.join("wayland-1");

    // The built-in rule: floating, 900 × 640 inside a `normal` border of
    // 2 pixels and a 20 pixel title bar, centred.
    client::spawn(&wayland, client::Kind::Window("ri3-settings"));
    ri3.wait_for(|| any_window(&ri3.json(&["-t", "get_tree"]), "ri3-settings").is_some());
    let w = any_window(&ri3.json(&["-t", "get_tree"]), "ri3-settings").unwrap();
    assert_eq!(w["floating"], true);
    assert_eq!(w["border"], "normal");
    assert_eq!(
        w["rect"],
        json!({"x": 508, "y": 209, "width": 904, "height": 662})
    );

    // A user rule: no border, at the bottom left.
    client::spawn(&wayland, client::Kind::Window("small"));
    ri3.wait_for(|| any_window(&ri3.json(&["-t", "get_tree"]), "small").is_some());
    let w = any_window(&ri3.json(&["-t", "get_tree"]), "small").unwrap();
    assert_eq!(w["floating"], true);
    assert_eq!(w["border"], "none");
    assert_eq!(
        w["rect"],
        json!({"x": 0, "y": 780, "width": 400, "height": 300})
    );

    // Others tile, with `[windows] border`; `border` changes one window.
    client::spawn(&wayland, client::Kind::Window("tiled"));
    ri3.wait_for(|| window(&ri3.json(&["-t", "get_tree"]), "tiled").is_some());
    let w = window(&ri3.json(&["-t", "get_tree"]), "tiled").unwrap();
    assert_eq!(w["floating"], false);
    assert_eq!(w["border"], "normal");
    assert_eq!(ri3.json(&["border", "toggle"]), json!({"ok": true}));
    let w = window(&ri3.json(&["-t", "get_tree"]), "tiled").unwrap();
    assert_eq!(w["border"], "pixel");
}

/// A window that says it is a dialog only after ri3 placed it (its parent
/// through `xdg_foreign`, modal, or a fixed size) floats then, without a border.
#[test]
fn a_window_that_turns_out_to_be_a_dialog_floats() {
    use client::Late;
    let ri3 = Ri3::start("late-dialog", "");
    let wayland = ri3.runtime.join("wayland-1");
    for (parent, dialog, how) in [
        ("code", "code-dialog", Late::ForeignParent),
        ("gtk4", "gtk4-dialog", Late::Modal),
        ("gtk3", "gtk3-dialog", Late::FixedSize),
    ] {
        client::spawn(
            &wayland,
            client::Kind::LateDialog {
                parent,
                dialog,
                how,
            },
        );
        ri3.wait_for(|| {
            any_window(&ri3.json(&["-t", "get_tree"]), dialog)
                .is_some_and(|w| w["floating"] == true && w["border"] == "none")
        });
        assert!(
            window(&ri3.json(&["-t", "get_tree"]), parent).is_some(),
            "the parent stays tiled"
        );
    }
}

/// The keyring's password prompt floats by a built-in rule and names its
/// fixed size late: it gets that size, centred, and no border.
#[test]
fn a_password_prompt_gets_its_own_size() {
    let ri3 = Ri3::start("prompt", "[bar]\nenabled = false\n");
    client::spawn(
        &ri3.runtime.join("wayland-1"),
        client::Kind::LateDialog {
            parent: "app",
            dialog: "gcr-prompter",
            how: client::Late::FixedSize,
        },
    );
    let want = json!({"x": 735, "y": 430, "width": 450, "height": 220});
    ri3.wait_for(|| {
        any_window(&ri3.json(&["-t", "get_tree"]), "gcr-prompter")
            .is_some_and(|w| w["rect"] == want && w["border"] == "none")
    });
}

/// GTK apps that remember being maximized (Nautilus) ask for it before
/// their first commit; the window must still be placed in the tree.
#[test]
fn a_window_that_asks_to_be_maximized_first_is_placed() {
    let ri3 = Ri3::start("maximized", "");
    let wayland = ri3.runtime.join("wayland-1");
    client::spawn(&wayland, client::Kind::Maximized("maximized"));
    // Tiled across the output; the bar may take the top edge.
    ri3.wait_for(|| {
        window(&ri3.json(&["-t", "get_tree"]), "maximized")
            .is_some_and(|w| w["rect"]["x"] == 0 && w["rect"]["width"] == 1920)
    });
    // It asked to be fullscreen too, so it opens fullscreen.
    let tree = ri3.json(&["-t", "get_tree"]);
    let id = window(&tree, "maximized").unwrap()["id"].clone();
    assert_eq!(fullscreen_ids(&tree), vec![id]);
}

/// A window's own fullscreen request is followed (RFC 0018): VirtualBox's
/// fullscreen mode opens a window that asks for it after it is placed.
#[test]
fn a_window_that_asks_for_fullscreen_gets_it() {
    let ri3 = Ri3::start("fullscreen-request", "[bar]\nenabled = false\n");
    let wayland = ri3.runtime.join("wayland-1");
    client::spawn(&wayland, client::Kind::Window("first"));
    ri3.wait_for(|| window(&ri3.json(&["-t", "get_tree"]), "first").is_some());
    client::spawn(&wayland, client::Kind::FullscreenLater("video"));
    ri3.wait_for(|| {
        let tree = ri3.json(&["-t", "get_tree"]);
        window(&tree, "video").is_some_and(|w| fullscreen_ids(&tree) == vec![w["id"].clone()])
    });
    // `Mod+f` (`fullscreen toggle`) ends it, as for any fullscreen window.
    assert_eq!(ri3.json(&["fullscreen", "toggle"]), json!({"ok": true}));
    assert!(fullscreen_ids(&ri3.json(&["-t", "get_tree"])).is_empty());
}

/// The node ids of fullscreen windows, of every workspace.
fn fullscreen_ids(tree: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    if tree["type"] == "workspace" && !tree["fullscreen"].is_null() {
        out.push(tree["fullscreen"].clone());
    }
    for n in tree["nodes"].as_array().into_iter().flatten() {
        out.extend(fullscreen_ids(n));
    }
    out
}

#[test]
fn first_start_writes_the_default_config() {
    let ri3 = Ri3::start_opt("first-start", None, &[]);
    let path = ri3.runtime.join("config");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# ri3 config."), "{text}");
    // Written to the end; the backup settings are not in it.
    assert!(
        text.contains("# [theme.lock] change single colours"),
        "{text}"
    );
    assert!(!text.contains("[backup"), "{text}");
    drop(ri3);

    // A second start leaves the user's file alone.
    let ri3 = Ri3::start_opt("first-start-again", Some("[bar]\nenabled = false\n"), &[]);
    let text = std::fs::read_to_string(ri3.runtime.join("config")).unwrap();
    assert_eq!(text, "[bar]\nenabled = false\n");
}

#[test]
fn headless_session() {
    let mut ri3 = Ri3::start("session", "[bar]\nenabled = false\n");

    let outputs = ri3.json(&["-t", "get_outputs"]);
    assert_eq!(outputs[0]["name"], "headless");
    assert_eq!(outputs[0]["rect"]["width"], 1920);

    assert_eq!(ri3.json(&["workspace", "4"]), json!({"ok": true}));
    let ws = ri3.json(&["-t", "get_workspaces"]);
    assert_eq!(ws[0]["num"], 4);

    let failed = ri3.msg(&["focus", "sideways"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&failed.stderr).contains("focus"));

    let mut events = UnixStream::connect(&ri3.socket).unwrap();
    events
        .write_all(b"{\"type\":\"subscribe\",\"events\":[\"window\"]}\n")
        .unwrap();
    events
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut events = BufReader::new(events).lines();
    assert_eq!(events.next().unwrap().unwrap(), "{\"ok\":true}");

    // A window fills the output.
    let wayland = ri3.runtime.join("wayland-1");
    client::spawn(&wayland, client::Kind::Window("test-window"));
    let new: Value = serde_json::from_str(&events.next().unwrap().unwrap()).unwrap();
    assert_eq!(
        (new["event"].clone(), new["change"].clone()),
        (json!("window"), json!("new"))
    );
    ri3.wait_for(|| {
        window(&ri3.json(&["-t", "get_tree"]), "test-window")
            .is_some_and(|w| w["rect"] == json!({"x": 0, "y": 0, "width": 1920, "height": 1080}))
    });

    // A 30 pixel panel at the top takes its space from the window.
    client::spawn(&wayland, client::Kind::Panel(30));
    ri3.wait_for(|| {
        window(&ri3.json(&["-t", "get_tree"]), "test-window")
            .is_some_and(|w| w["rect"] == json!({"x": 0, "y": 30, "width": 1920, "height": 1050}))
    });
    let ws = ri3.json(&["-t", "get_workspaces"]);
    assert_eq!(ws[0]["rect"]["y"], 30);

    // Fullscreen still covers all of it.
    assert_eq!(ri3.json(&["fullscreen", "toggle"]), json!({"ok": true}));
    let w = window(&ri3.json(&["-t", "get_tree"]), "test-window").unwrap();
    assert_eq!(w["rect"]["height"], 1080);

    // kill closes the window; the client goes away.
    assert_eq!(ri3.json(&["kill"]), json!({"ok": true}));
    loop {
        let e: Value = serde_json::from_str(&events.next().unwrap().unwrap()).unwrap();
        if e["change"] == "close" {
            break;
        }
    }

    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
    let status = ri3.child.wait().unwrap();
    assert!(status.success());
}

fn area(y: i32, height: i32) -> Value {
    json!({"x": 0, "y": y, "width": 1920, "height": height})
}

#[test]
fn bar_starts_follows_reload_and_stops() {
    // `cargo test --workspace` builds ri3-status next to ri3.
    let bar = std::path::Path::new(env!("CARGO_BIN_EXE_ri3")).with_file_name("ri3-status");
    if !bar.is_file() {
        eprintln!("skipped: {} is not built", bar.display());
        return;
    }
    // The default `[bar]`: ri3 finds ri3-status beside itself.
    let ri3 = Ri3::start("bar", "");
    ri3.wait_for(|| ri3.usable() == area(26, 1054));
    let config = ri3.json(&["-t", "get_bar_config"]);
    assert_eq!(config["command"], "ri3-status");

    // The running bar applies a new position and height.
    ri3.config("[bar]\nposition = \"bottom\"\nheight = 40\n");
    ri3.wait_for(|| ri3.usable() == area(0, 1040));

    // Turned off, the bar stops and its space is free again.
    ri3.config("[bar]\nenabled = false\n");
    ri3.wait_for(|| ri3.usable() == area(0, 1080));
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

/// A display that comes back gets its own bar, not a second one on the
/// focused display: ri3-status hears of it over IPC before its Wayland
/// side knows the name.
#[test]
fn a_bar_comes_back_on_its_own_output() {
    let bar = std::path::Path::new(env!("CARGO_BIN_EXE_ri3")).with_file_name("ri3-status");
    if !bar.is_file() {
        eprintln!("skipped: {} is not built", bar.display());
        return;
    }
    let ri3 = Ri3::start_with(
        "bar-outputs",
        "",
        &[("RI3_HEADLESS_OUTPUTS", "A=1920x1080,B=1920x1080")],
    );
    let height = |name| output(&ri3, name)["usable"]["height"].clone();
    ri3.wait_for(|| height("A") == 1054 && height("B") == 1054);
    for _ in 0..5 {
        assert_eq!(ri3.json(&["output", "B", "disable"]), json!({"ok": true}));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(ri3.json(&["output", "B", "enable"]), json!({"ok": true}));
        ri3.wait_for(|| height("B") == 1054);
        assert_eq!(height("A"), 1054, "one bar on A");
    }
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

#[test]
fn a_bar_that_exits_is_started_again() {
    let runtime = std::env::temp_dir().join(format!("ri3-smoke-runs-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&runtime);
    let log = runtime.join("starts");
    let _ = std::fs::remove_file(&log);
    let config = format!(
        "[bar]\ncommand = \"echo started >> '{}'; exit 1\"\n",
        log.display()
    );
    let ri3 = Ri3::start("restart", &config);
    // Starts at once, then again after 1 s and 2 s.
    let starts = || std::fs::read_to_string(&log).map_or(0, |s| s.lines().count());
    ri3.wait_for(|| starts() >= 3);
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
    let _ = std::fs::remove_dir_all(&runtime);
}

/// The namespace of the layer surface with the keyboard.
fn layer_focus(ri3: &Ri3) -> Value {
    ri3.json(&["-t", "get_tree"])["layer_focus"].clone()
}

#[test]
fn panel_commands_open_a_panel_that_takes_the_keyboard() {
    let bar = std::path::Path::new(env!("CARGO_BIN_EXE_ri3")).with_file_name("ri3-status");
    if !bar.is_file() {
        eprintln!("skipped: {} is not built", bar.display());
        return;
    }
    // With the bar off, ri3-status still runs, for the panels.
    let ri3 = Ri3::start("panels", "[bar]\nenabled = false\n");
    assert_eq!(ri3.usable(), area(0, 1080));
    // It answers once it has subscribed to `ui`.
    ri3.wait_for(|| ri3.msg(&["sound-panel"]).status.success());
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-panel");
    // The panel covers no space of the windows'.
    assert_eq!(ri3.usable(), area(0, 1080));
    // The same command again closes it, and the keyboard goes back.
    assert_eq!(ri3.json(&["sound-panel"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == Value::Null);
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

#[test]
fn command_panel_opens_replaces_and_gives_way() {
    let bar = std::path::Path::new(env!("CARGO_BIN_EXE_ri3")).with_file_name("ri3-status");
    if !bar.is_file() || ri3_run().is_none() {
        eprintln!("skipped: ri3-status or ri3-run is not built");
        return;
    }
    let ri3 = Ri3::start("command-panel", "[bar]\nenabled = false\n");
    ri3.wait_for(|| ri3.msg(&["command-panel"]).status.success());
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-commands");
    assert_eq!(ri3.usable(), area(0, 1080));
    // Again closes it.
    assert_eq!(ri3.json(&["command-panel"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == Value::Null);
    // A quick panel takes its place, and it takes the quick panel's.
    assert_eq!(ri3.json(&["command-panel"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-commands");
    assert_eq!(ri3.json(&["sound-panel"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-panel");
    assert_eq!(ri3.json(&["command-panel"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-commands");
    // The runner takes the keyboard, and the command panel closes.
    assert_eq!(ri3.json(&["runner"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-runner");
    assert_eq!(ri3.json(&["runner"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == Value::Null);
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(layer_focus(&ri3), Value::Null);
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

#[test]
fn panel_commands_fail_without_ri3_status() {
    let ri3 = Ri3::start("no-panels", "[bar]\ncommand = \"sleep 600\"\n");
    for panel in ["wifi-panel", "command-panel"] {
        let out = ri3.msg(&[panel]);
        assert_eq!(out.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("no ri3-status is running"), "{stderr}");
    }
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

/// `ri3-run`, built beside `ri3` by `cargo test --workspace`.
fn ri3_run() -> Option<PathBuf> {
    let run = std::path::Path::new(env!("CARGO_BIN_EXE_ri3")).with_file_name("ri3-run");
    if run.is_file() {
        Some(run)
    } else {
        eprintln!("skipped: {} is not built", run.display());
        None
    }
}

#[test]
fn runner_opens_with_the_keyboard_and_closes() {
    if ri3_run().is_none() {
        return;
    }
    let ri3 = Ri3::start("runner", "[bar]\ncommand = \"sleep 600\"\n");
    assert_eq!(ri3.json(&["runner"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-runner");
    // It covers no space of the windows'.
    assert_eq!(ri3.usable(), area(0, 1080));
    // The same command again closes it, and the keyboard goes back.
    assert_eq!(ri3.json(&["runner"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == Value::Null);
    // And opens it again.
    assert_eq!(ri3.json(&["runner"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-runner");
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

#[test]
fn runner_launch_starts_an_entry_through_ri3() {
    let Some(run) = ri3_run() else {
        return;
    };
    let ri3 = Ri3::start("launch", "[bar]\ncommand = \"sleep 600\"\n");
    let data = ri3.runtime.join("data");
    let apps = data.join("applications/test");
    std::fs::create_dir_all(&apps).unwrap();
    let out = ri3.runtime.join("launched");
    std::fs::write(
        apps.join("hello.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=Hello\n\
             Exec=sh -c \"echo \\\\\"$0\\\\\" > '{}'\" %U %c\n",
            out.display()
        ),
    )
    .unwrap();
    let state = ri3.runtime.join("state");
    let ri3_run = |args: &[&str]| {
        Command::new(&run)
            .args(args)
            .env("RI3_SOCK", &ri3.socket)
            .env("XDG_DATA_HOME", &data)
            .env("XDG_DATA_DIRS", ri3.runtime.join("none"))
            .env("XDG_STATE_HOME", &state)
            .output()
            .unwrap()
    };
    let list = ri3_run(&["--list"]);
    assert_eq!(String::from_utf8_lossy(&list.stdout), "test-hello\tHello\n");
    let launched = ri3_run(&["--launch", "test-hello.desktop"]);
    assert!(launched.status.success(), "{launched:?}");
    // ri3 ran it: `$0` is the name, from `%c`.
    ri3.wait_for(|| std::fs::read_to_string(&out).is_ok_and(|s| s == "Hello\n"));
    let history = std::fs::read_to_string(state.join("ri3/runner-history")).unwrap();
    assert_eq!(history, "test-hello\n");
    let missing = ri3_run(&["--launch", "nothing"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("no application"));
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

fn locked(ri3: &Ri3) -> bool {
    ri3.json(&["-t", "get_tree"])["locked"] == true
}

#[test]
fn a_lock_hides_the_session_and_only_its_holder_unlocks() {
    let ri3 = Ri3::start("lock", "[bar]\nenabled = false\n");
    let wayland = ri3.runtime.join("wayland-1");
    client::spawn(&wayland, client::Kind::Window("before"));
    ri3.wait_for(|| window(&ri3.json(&["-t", "get_tree"]), "before").is_some());
    assert!(!locked(&ri3));

    let mut events = UnixStream::connect(&ri3.socket).unwrap();
    events
        .write_all(b"{\"type\":\"subscribe\",\"events\":[\"lock\"]}\n")
        .unwrap();
    events
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut events = BufReader::new(events).lines();
    assert_eq!(events.next().unwrap().unwrap(), "{\"ok\":true}");

    let holder = locker::spawn(&wayland);
    ri3.wait_for(|| holder.status().locked);
    assert!(locked(&ri3));
    assert_eq!(
        events.next().unwrap().unwrap(),
        "{\"event\":\"lock\",\"change\":\"locked\"}"
    );
    // Bindings do not run, but IPC commands still do.
    assert_eq!(ri3.json(&["workspace", "3"]), json!({"ok": true}));

    // A second lock is refused, and its unlock ends its connection.
    let other = locker::spawn(&wayland);
    ri3.wait_for(|| other.status().finished);
    other.unlock();
    ri3.wait_for(|| other.status().error);
    assert!(locked(&ri3));

    holder.unlock();
    ri3.wait_for(|| !locked(&ri3));
    assert_eq!(
        events.next().unwrap().unwrap(),
        "{\"event\":\"lock\",\"change\":\"unlocked\"}"
    );
    assert!(!holder.status().error);
}

#[test]
fn a_lock_screen_that_dies_leaves_the_session_locked() {
    let runtime = std::env::temp_dir().join(format!("ri3-smoke-relock-{}", std::process::id()));
    let log = runtime.with_extension("log");
    let _ = std::fs::remove_file(&log);
    let config = format!(
        "[bar]\nenabled = false\n[lock]\ncommand = \"echo started >> {}\"\n",
        log.display()
    );
    let ri3 = Ri3::start("relock", &config);
    let wayland = ri3.runtime.join("wayland-1");
    let starts = || std::fs::read_to_string(&log).map_or(0, |s| s.lines().count());

    let first = locker::spawn(&wayland);
    ri3.wait_for(|| first.status().locked);
    first.die();
    // Still locked; ri3 runs the lock command again.
    ri3.wait_for(|| starts() >= 1);
    assert!(locked(&ri3));

    // A new lock screen takes over, and it can unlock.
    let second = locker::spawn(&wayland);
    ri3.wait_for(|| second.status().locked);
    second.unlock();
    ri3.wait_for(|| !locked(&ri3));
    let _ = std::fs::remove_file(&log);
}

#[test]
fn lock_and_idle_run_the_lock_command() {
    let runtime = std::env::temp_dir().join(format!("ri3-smoke-idle-{}", std::process::id()));
    let log = runtime.with_extension("log");
    let _ = std::fs::remove_file(&log);
    let config = format!(
        "[bar]\nenabled = false\n[lock]\ncommand = \"echo started >> {}\"\n",
        log.display()
    );
    let ri3 = Ri3::start("idle", &config);
    let starts = || std::fs::read_to_string(&log).map_or(0, |s| s.lines().count());
    assert_eq!(ri3.json(&["lock"]), json!({"ok": true}));
    ri3.wait_for(|| starts() == 1);
    // A command that does not lock leaves the session open.
    assert!(!locked(&ri3));

    ri3.config(&format!("{config}[idle]\nlock = 1\n"));
    ri3.wait_for(|| starts() >= 2);
    let _ = std::fs::remove_file(&log);
}

#[test]
fn ri3_lock_locks_and_a_crash_keeps_it_locked() {
    let lock = std::path::Path::new(env!("CARGO_BIN_EXE_ri3")).with_file_name("ri3-lock");
    if !lock.is_file() {
        eprintln!("skipped: {} is not built", lock.display());
        return;
    }
    let ri3 = Ri3::start("ri3-lock", "[bar]\nenabled = false\n");
    assert_eq!(ri3.json(&["lock"]), json!({"ok": true}));
    ri3.wait_for(|| locked(&ri3));
    // `lock` again while ri3-lock holds the lock does nothing.
    assert_eq!(ri3.json(&["lock"]), json!({"ok": true}));
    let pids = || {
        Command::new("pgrep")
            .args(["-f", &lock.display().to_string()])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().count())
            .unwrap_or(0)
    };
    let before = pids();
    assert!(before >= 1);
    // Killed: the session stays locked, and ri3 starts it again.
    let _ = Command::new("pkill")
        .args(["-KILL", "-f", &lock.display().to_string()])
        .status();
    ri3.wait_for(|| pids() >= 1);
    assert!(locked(&ri3));
    let _ = Command::new("pkill")
        .args(["-KILL", "-f", &lock.display().to_string()])
        .status();
}

/// The output named `name` in `get_outputs`.
fn output(ri3: &Ri3, name: &str) -> Value {
    ri3.json(&["-t", "get_outputs"])
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no output {name}"))
}

#[test]
fn outputs_follow_the_config_and_the_output_command() {
    let config = r#"
[output."B"]
position = [0, 0]
scale = 2
primary = true

[output."A"]
position = [1280, 0]
transform = "90"

[workspace]
output = { 5 = "ri3 headless A" }
"#;
    let ri3 = Ri3::start_with(
        "outputs",
        config,
        &[("RI3_HEADLESS_OUTPUTS", "A=1920x1080,B=2560x1440")],
    );
    let b = output(&ri3, "B");
    assert_eq!(
        b["rect"],
        json!({"x": 0, "y": 0, "width": 1280, "height": 720})
    );
    assert_eq!(b["scale"], 2.0);
    assert_eq!(b["primary"], true);
    assert_eq!(b["focused"], true, "the primary output has the focus");
    assert_eq!(b["current_workspace"], 1, "and workspace 1");
    assert_eq!(
        b["current_mode"],
        json!({"width": 2560, "height": 1440, "refresh": 60000})
    );
    let a = output(&ri3, "A");
    assert_eq!(
        a["rect"],
        json!({"x": 1280, "y": 0, "width": 1080, "height": 1920})
    );
    assert_eq!(a["transform"], "90");
    assert_eq!(a["match"], "ri3 headless A");
    assert_eq!(a["current_workspace"], 5, "workspace 5 is tied to A");

    // Turned off, A leaves the tree but is still listed.
    assert_eq!(ri3.json(&["output", "A", "disable"]), json!({"ok": true}));
    let a = output(&ri3, "A");
    assert_eq!(a["enabled"], false);
    assert!(a.get("rect").is_none());
    assert_eq!(
        ri3.json(&["-t", "get_outputs"]).as_array().unwrap().len(),
        2
    );
    assert_eq!(ri3.json(&["output", "A", "toggle"]), json!({"ok": true}));
    assert_eq!(output(&ri3, "A")["enabled"], true);

    // Runtime changes are checked like the config.
    assert_eq!(
        ri3.json(&["output", "current", "scale", "2.5"]),
        json!({"ok": true})
    );
    assert_eq!(output(&ri3, "B")["rect"]["width"], 1024);
    // At 1.5, B would reach into A.
    let out = ri3.msg(&["output", "B", "scale", "1.5"]);
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("B overlaps A"),
        "{out:?}"
    );
    let out = ri3.msg(&["output", "A", "mode", "800x600"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("A has no mode 800x600"));
    let out = ri3.msg(&["output", "C", "enable"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("no display `C`"));

    // A config whose outputs overlap is refused; the old one stays.
    std::fs::write(
        ri3.runtime.join("config"),
        "[output.\"A\"]\nposition = [0, 0]\n[output.\"B\"]\nposition = [100, 0]\n",
    )
    .unwrap();
    let out = ri3.msg(&["reload"]);
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("overlaps"),
        "{out:?}"
    );
    // `reload` drops the runtime changes.
    ri3.config(config);
    assert_eq!(output(&ri3, "B")["rect"]["width"], 1280);

    // Input devices: none headless, but the request works.
    assert_eq!(ri3.json(&["-t", "get_inputs"]), json!([]));
}

#[test]
fn settings_requests_without_the_window() {
    let ri3 = Ri3::start("settings", "[keyboard]\nlayout = \"us,de\"\n");
    let path = ri3.json(&["-t", "get_config"]);
    assert_eq!(
        path["path"],
        ri3.runtime.join("config").to_string_lossy().as_ref()
    );
    // Recording keys is a request of its own; on and off answer ok.
    assert_eq!(ri3.json(&["-t", "record_keys", "on"]), json!({"ok": true}));
    assert_eq!(ri3.json(&["-t", "record_keys", "off"]), json!({"ok": true}));
    assert_eq!(ri3.json(&["keyboard-layout", "next"]), json!({"ok": true}));
    assert_eq!(ri3.json(&["keyboard-layout", "0"]), json!({"ok": true}));
    let out = ri3.msg(&["keyboard-layout", "5"]);
    assert!(!out.status.success(), "{out:?}");
    let out = ri3.msg(&["settings", "network"]);
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("not built yet"),
        "{out:?}"
    );
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

/// A connection subscribed to `events`, its reply read.
fn subscribe(ri3: &Ri3, events: &str) -> std::io::Lines<BufReader<UnixStream>> {
    let mut s = UnixStream::connect(&ri3.socket).unwrap();
    s.write_all(format!("{{\"type\":\"subscribe\",\"events\":[\"{events}\"]}}\n").as_bytes())
        .unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut lines = BufReader::new(s).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "{\"ok\":true}");
    lines
}

fn next_event(lines: &mut std::io::Lines<BufReader<UnixStream>>) -> Value {
    serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap()
}

/// A bar that is not `ri3-status`, so nobody else shows notices.
const NO_BAR: &str = "[bar]\ncommand = \"sleep 600\"\n";

#[test]
fn reload_and_startup_errors_send_notices() {
    let config =
        "[bar]\ncommand = \"sleep 600\"\n\n[[startup]]\ncommand = \"ri3-no-such-program\"\n";
    let ri3 = Ri3::start("notices", config);
    // Nobody shows notices: `notify` fails, power actions need logind.
    let out = ri3.msg(&["notify", "hello"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no ri3-status is running"));
    let out = ri3.msg(&["suspend"]);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("needs logind"),
        "{out:?}"
    );

    // The startup error was held until someone shows notices.
    let mut notices = subscribe(&ri3, "notice");
    let e = next_event(&mut notices);
    assert_eq!(e["level"], "error");
    assert!(
        e["text"]
            .as_str()
            .unwrap()
            .contains("`ri3-no-such-program` cannot start")
    );
    assert_eq!(e["output"], "headless");
    assert_eq!(e["timeout"], Value::Null);

    // A bad reload: the line and the reason, and the error reply.
    std::fs::write(ri3.runtime.join("config"), "[bar]\nheight = \n").unwrap();
    let out = ri3.msg(&["reload"]);
    assert_eq!(out.status.code(), Some(1));
    let e = next_event(&mut notices);
    assert_eq!(e["level"], "error");
    let text = e["text"].as_str().unwrap();
    assert!(text.starts_with("Config not reloaded\nline 2"), "{text}");

    // A good one, and one with warnings.
    std::fs::write(ri3.runtime.join("config"), NO_BAR).unwrap();
    assert_eq!(ri3.json(&["reload"]), json!({"ok": true}));
    let e = next_event(&mut notices);
    assert_eq!(
        (e["level"].clone(), e["timeout"].clone()),
        (json!("info"), json!(3))
    );
    std::fs::write(ri3.runtime.join("config"), format!("{NO_BAR}[agent]\n")).unwrap();
    assert_eq!(ri3.json(&["reload"]), json!({"ok": true}));
    let e = next_event(&mut notices);
    assert_eq!(
        (e["level"].clone(), e["timeout"].clone()),
        (json!("warning"), json!(6))
    );

    // `notify` now works; with notices off it only logs.
    assert_eq!(
        ri3.json(&["notify", "--error", "Backup failed"]),
        json!({"ok": true})
    );
    let e = next_event(&mut notices);
    assert_eq!(
        (e["level"].clone(), e["text"].clone()),
        (json!("error"), json!("Backup failed"))
    );
    std::fs::write(
        ri3.runtime.join("config"),
        format!("{NO_BAR}[notices]\nenabled = false\n"),
    )
    .unwrap();
    assert_eq!(ri3.json(&["reload"]), json!({"ok": true}));
    assert_eq!(ri3.json(&["notify", "quiet"]), json!({"ok": true}));
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

#[test]
fn the_session_dialog_goes_to_ri3_status() {
    let ri3 = Ri3::start("dialog", "[bar]\ncommand = \"sleep 600\"\n");
    let out = ri3.msg(&["session-dialog"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("no ri3-status is running"));
    // Headless has no logind: the dialog offers no power actions.
    let mut ui = subscribe(&ri3, "ui");
    assert_eq!(ri3.json(&["session-dialog"]), json!({"ok": true}));
    assert_eq!(
        next_event(&mut ui),
        json!({"event": "ui", "action": "session-dialog", "output": "headless", "actions": []})
    );
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

#[test]
fn ri3_status_shows_notices_and_the_session_dialog() {
    let bar = std::path::Path::new(env!("CARGO_BIN_EXE_ri3")).with_file_name("ri3-status");
    if !bar.is_file() {
        eprintln!("skipped: {} is not built", bar.display());
        return;
    }
    let ri3 = Ri3::start("status-dialog", "[bar]\nenabled = false\n");
    // `notify` works once ri3-status follows notices.
    ri3.wait_for(|| ri3.msg(&["notify", "hello"]).status.success());
    // The dialog takes the keyboard; again closes it, and it goes back.
    assert_eq!(ri3.json(&["session-dialog"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-dialog");
    assert_eq!(ri3.json(&["session-dialog"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == Value::Null);
    // A panel gives way to the dialog.
    assert_eq!(ri3.json(&["sound-panel"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-panel");
    assert_eq!(ri3.json(&["session-dialog"]), json!({"ok": true}));
    ri3.wait_for(|| layer_focus(&ri3) == "ri3-dialog");
    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
}

#[test]
fn workspace_tables() {
    let ri3 = Ri3::start(
        "workspace-tables",
        "[bar]\nenabled = false\n\
         [workspace.2]\nname = \"web\"\nicon = \"W\"\nlayout = \"tabbed\"\npersistent = true\n\
         [bar.workspaces]\nlabel = \"{num} {icon} {name}\"\n",
    );
    assert_eq!(ri3.json(&["workspace", "2"]), json!({"ok": true}));
    let ws = ri3.json(&["-t", "get_workspaces"]);
    assert_eq!(
        (ws[0]["num"].clone(), ws[0]["name"].clone()),
        (json!(2), json!("web"))
    );
    assert_eq!(ws[0]["icon"], "W");
    let tree = ri3.json(&["-t", "get_tree"]);
    let layout = tree["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|o| o["nodes"].as_array().into_iter().flatten())
        .find(|w| w["num"] == 2)
        .map(|w| w["layout"].clone());
    assert_eq!(layout, Some(json!("tabbed")));
    let bar = ri3.json(&["-t", "get_bar_config"]);
    assert_eq!(bar["workspaces"]["label"], "{num} {icon} {name}");
    assert_eq!(bar["workspaces"]["each"]["2"]["persistent"], true);
}

// ---- Xwayland (RFC 0018) ---------------------------------------------------

mod x11 {
    //! A small X11 client: a window, and reading and owning selections.

    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{
        Atom, AtomEnum, ConnectionExt, CreateWindowAux, EventMask, PropMode, SelectionNotifyEvent,
        Window, WindowClass,
    };
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    pub struct X11 {
        pub conn: RustConnection,
        pub window: Window,
    }

    impl X11 {
        /// Connects to `display` and makes a window, not mapped yet, of
        /// class `class`.
        pub fn connect(display: &str, class: &str) -> Self {
            let (conn, screen) = x11rb::connect(Some(display)).expect("X11 connection");
            let root = conn.setup().roots[screen].root;
            let window = conn.generate_id().unwrap();
            conn.create_window(
                0,
                window,
                root,
                0,
                0,
                200,
                100,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .unwrap();
            let wm_class = format!("{}\0{class}\0", class.to_lowercase());
            conn.change_property8(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                wm_class.as_bytes(),
            )
            .unwrap();
            conn.flush().unwrap();
            Self { conn, window }
        }

        pub fn atom(&self, name: &str) -> Atom {
            self.conn
                .intern_atom(false, name.as_bytes())
                .unwrap()
                .reply()
                .unwrap()
                .atom
        }

        pub fn map(&self) {
            self.conn.map_window(self.window).unwrap();
            self.conn.flush().unwrap();
        }

        pub fn destroy(&self) {
            self.conn.destroy_window(self.window).unwrap();
            self.conn.flush().unwrap();
        }

        /// The text in `selection` (`CLIPBOARD`, `PRIMARY`), if an owner
        /// answers within a second.
        pub fn read(&self, selection: &str) -> Option<String> {
            String::from_utf8(self.read_target(selection, "UTF8_STRING")?).ok()
        }

        /// `selection` as `target`, such as `image/png`.
        pub fn read_target(&self, selection: &str, target: &str) -> Option<Vec<u8>> {
            let (selection, utf8, prop) = (
                self.atom(selection),
                self.atom(target),
                self.atom("RI3_TEST"),
            );
            self.conn
                .convert_selection(self.window, selection, utf8, prop, x11rb::CURRENT_TIME)
                .unwrap();
            self.conn.flush().unwrap();
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(1) {
                match self.conn.poll_for_event().unwrap() {
                    Some(Event::SelectionNotify(SelectionNotifyEvent { property, .. })) => {
                        if property == x11rb::NONE {
                            return None;
                        }
                        let reply = self
                            .conn
                            .get_property(true, self.window, prop, AtomEnum::ANY, 0, 1 << 16)
                            .unwrap()
                            .reply()
                            .unwrap();
                        return Some(reply.value);
                    }
                    Some(_) => {}
                    None => std::thread::sleep(Duration::from_millis(10)),
                }
            }
            None
        }

        /// Owns `CLIPBOARD` with `text` and answers requests for it until
        /// the test ends.
        pub fn own_clipboard(self, text: &'static str) {
            let (clipboard, utf8, targets) = (
                self.atom("CLIPBOARD"),
                self.atom("UTF8_STRING"),
                self.atom("TARGETS"),
            );
            self.conn
                .set_selection_owner(self.window, clipboard, x11rb::CURRENT_TIME)
                .unwrap();
            self.conn.flush().unwrap();
            std::thread::spawn(move || {
                while let Ok(event) = self.conn.wait_for_event() {
                    let Event::SelectionRequest(req) = event else {
                        continue;
                    };
                    let property = if req.target == targets {
                        self.conn
                            .change_property32(
                                PropMode::REPLACE,
                                req.requestor,
                                req.property,
                                AtomEnum::ATOM,
                                &[targets, utf8],
                            )
                            .unwrap();
                        req.property
                    } else if req.target == utf8 {
                        self.conn
                            .change_property8(
                                PropMode::REPLACE,
                                req.requestor,
                                req.property,
                                utf8,
                                text.as_bytes(),
                            )
                            .unwrap();
                        req.property
                    } else {
                        x11rb::NONE
                    };
                    let notify = SelectionNotifyEvent {
                        response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: req.time,
                        requestor: req.requestor,
                        selection: req.selection,
                        target: req.target,
                        property,
                    };
                    self.conn
                        .send_event(false, req.requestor, EventMask::NO_EVENT, notify)
                        .unwrap();
                    self.conn.flush().unwrap();
                }
            });
        }
    }
}

/// Whether `Xwayland` is installed; the Xwayland test is skipped without.
fn have_xwayland() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("Xwayland").is_file()))
}

/// X11 programs get `DISPLAY`, their windows go into the tree by class,
/// and the clipboard and primary selection cross between X11 and Wayland
/// both ways (RFC 0018).
#[test]
fn x11_windows_and_the_shared_clipboard() {
    if !have_xwayland() {
        eprintln!("skipped: no Xwayland");
        return;
    }
    let ri3 = Ri3::start(
        "xwayland",
        "[bar]\nenabled = false\n\n[[window]]\nclass = \"^Ri3Test$\"\nborder = \"none\"\n",
    );
    // A started program gets DISPLAY once Xwayland is ready.
    let file = ri3.runtime.join("display");
    let display = || {
        std::fs::read_to_string(&file)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    ri3.wait_for(|| {
        let cmd = format!("exec echo $DISPLAY > {}", file.display());
        ri3.json(&[cmd.as_str()]);
        std::thread::sleep(Duration::from_millis(100));
        !display().is_empty()
    });
    let display = display();
    assert!(display.starts_with(':'), "DISPLAY={display}");

    // An X11 window tiles, with its class as app_id; a class rule matches.
    let win = x11::X11::connect(&display, "Ri3Test");
    win.map();
    ri3.wait_for(|| window(&ri3.json(&["-t", "get_tree"]), "Ri3Test").is_some());
    let w = window(&ri3.json(&["-t", "get_tree"]), "Ri3Test").unwrap();
    assert_eq!(w["border"], "none", "{w}");
    win.destroy();
    ri3.wait_for(|| window(&ri3.json(&["-t", "get_tree"]), "Ri3Test").is_none());

    // Wayland to X11: the focused Wayland window offers both selections.
    let wayland = ri3.runtime.join("wayland-1");
    let pasted = clipboard::spawn(&wayland, "clip", "from wayland", "primary from wayland");
    ri3.wait_for(|| window(&ri3.json(&["-t", "get_tree"]), "clip").is_some());
    let reader = x11::X11::connect(&display, "Reader");
    ri3.wait_for(|| reader.read("CLIPBOARD").as_deref() == Some("from wayland"));
    ri3.wait_for(|| reader.read("PRIMARY").as_deref() == Some("primary from wayland"));
    // Again from the same X11 window, as VirtualBox reads it.
    for n in 0..5 {
        assert_eq!(
            reader.read("CLIPBOARD").as_deref(),
            Some("from wayland"),
            "read {n}"
        );
    }

    // X11 to Wayland: an X11 program copies, the Wayland window is offered
    // it without the X11 program having the focus.
    x11::X11::connect(&display, "Owner").own_clipboard("from x11");
    ri3.wait_for(|| pasted.lock().unwrap().iter().any(|t| t == "from x11"));
}

/// The screenshots saved in `dir`, sorted.
fn pngs(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// Width and height from a PNG's header.
fn png_size(path: &Path) -> Option<(u32, u32)> {
    let data = std::fs::read(path).ok()?;
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") || !data.ends_with(b"IEND\xaeB`\x82") {
        return None;
    }
    let number = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
    Some((number(16)?, number(20)?))
}

/// Screenshots to files: the output, a window, names, errors, and a
/// selection that other things end. Headless draws an empty desktop.
#[test]
fn screenshots_go_to_files() {
    let shots = std::env::temp_dir().join(format!("ri3-smoke-shots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&shots);
    let ri3 = Ri3::start(
        "screenshots",
        &format!(
            "[bar]\nenabled = false\n[lock]\ncommand = \"true\"\n\
             [screenshot]\ndirectory = \"{}\"\nname = \"shot\"\n\
             [[window]]\napp-id = \"^small$\"\nfloating = true\nsize = [400, 300]\n",
            shots.display()
        ),
    );
    let ok = json!({"ok": true});
    let fails = |args: &[&str], why: &str| {
        let out = ri3.msg(args);
        let text = String::from_utf8_lossy(&out.stderr).into_owned()
            + &String::from_utf8_lossy(&out.stdout);
        assert!(!out.status.success() && text.contains(why), "{text}");
    };
    let mut notices = subscribe(&ri3, "notice");
    fails(&["screenshot", "window"], "no window is focused");
    assert_eq!(ri3.json(&["screenshot", "output", "--file"]), ok);
    let n = next_event(&mut notices);
    assert_eq!(n["level"], "info");
    assert!(
        n["text"]
            .as_str()
            .unwrap()
            .starts_with("Screenshot saved\n"),
        "{n}"
    );
    assert_eq!(png_size(&shots.join("shot.png")), Some((1920, 1080)));

    client::spawn(
        &ri3.runtime.join("wayland-1"),
        client::Kind::Window("small"),
    );
    ri3.wait_for(|| any_window(&ri3.json(&["-t", "get_tree"]), "small").is_some());
    assert_eq!(ri3.json(&["screenshot", "window", "--both"]), ok);
    let n = next_event(&mut notices);
    assert!(n["text"].as_str().unwrap().contains("copied and saved"));
    assert_eq!(pngs(&shots), ["shot-2.png", "shot.png"]);
    assert_eq!(png_size(&shots.join("shot-2.png")), Some((400, 300)));

    // One selection at a time; a changed output ends it.
    assert_eq!(ri3.json(&["screenshot", "--file"]), ok);
    fails(&["screenshot", "output"], "already being selected");
    assert_eq!(ri3.json(&["output", "headless", "scale", "2"]), ok);
    assert_eq!(ri3.json(&["screenshot", "output", "--file"]), ok);
    next_event(&mut notices);
    // Physical pixels, whatever the scale.
    assert_eq!(png_size(&shots.join("shot-3.png")), Some((1920, 1080)));

    // So does a lock, and no picture is taken while locked.
    assert_eq!(ri3.json(&["screenshot"]), ok);
    let holder = locker::spawn(&ri3.runtime.join("wayland-1"));
    ri3.wait_for(|| holder.status().locked);
    fails(&["screenshot", "output"], "session is locked");
    holder.unlock();
    ri3.wait_for(|| !locked(&ri3));
    assert_eq!(ri3.json(&["screenshot", "output"]), ok);
    let _ = std::fs::remove_dir_all(&shots);
}

/// A directory that cannot be made: an error notice, and no file.
#[test]
fn a_screenshot_that_cannot_be_saved_says_so() {
    let ri3 = Ri3::start(
        "screenshot-error",
        "[bar]\nenabled = false\n[screenshot]\ndirectory = \"/proc/ri3\"\n",
    );
    let mut notices = subscribe(&ri3, "notice");
    ri3.json(&["screenshot", "output", "--file"]);
    let n = next_event(&mut notices);
    assert_eq!(n["level"], "error");
    assert!(n["text"].as_str().unwrap().contains("/proc/ri3"), "{n}");
}

/// A screenshot in the clipboard: Wayland and X11 programs read it, and
/// a later copy replaces it.
#[test]
fn screenshots_go_to_the_clipboard() {
    if !have_wl_clipboard() || !have_xwayland() {
        eprintln!("skipped: no wl-copy, wl-paste or Xwayland");
        return;
    }
    let ri3 = Ri3::start("screenshot-clipboard", "[bar]\nenabled = false\n");
    let file = ri3.runtime.join("display");
    let display = || std::fs::read_to_string(&file).unwrap_or_default();
    ri3.wait_for(|| {
        let cmd = format!("exec echo $DISPLAY > {}", file.display());
        ri3.json(&[cmd.as_str()]);
        std::thread::sleep(Duration::from_millis(100));
        !display().trim().is_empty()
    });
    let display = display().trim().to_owned();
    let wayland = ri3.runtime.join("wayland-1");
    let paste = || {
        Command::new("wl-paste")
            .args(["--type", "image/png"])
            .env("WAYLAND_DISPLAY", &wayland)
            .output()
            .unwrap()
            .stdout
    };
    ri3.json(&["screenshot", "output"]);
    ri3.wait_for(|| paste().starts_with(b"\x89PNG"));
    let png = paste();
    assert!(png.ends_with(b"IEND\xaeB`\x82"), "{} bytes", png.len());

    // X11: without any Wayland window that could answer. Larger pictures
    // come in pieces (INCR), which the test client does not read; that
    // an answer comes shows ri3 gave it.
    let reader = x11::X11::connect(&display, "Reader");
    let mut got = Vec::new();
    ri3.wait_for(|| {
        got = reader
            .read_target("CLIPBOARD", "image/png")
            .unwrap_or_default();
        !got.is_empty()
    });
    assert!(
        got == png || got.len() == 4,
        "{} of {} bytes",
        got.len(),
        png.len()
    );
    // The X11 program that asked never owned it: it is still there.
    assert_eq!(paste(), png);

    x11::X11::connect(&display, "Owner").own_clipboard("from x11");
    ri3.wait_for(|| reader.read("CLIPBOARD").as_deref() == Some("from x11"));
    ri3.wait_for(|| !paste().starts_with(b"\x89PNG"));
}

/// Whether `wl-copy` and `wl-paste` are installed; the test that uses
/// them is skipped without.
fn have_wl_clipboard() -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path)
            .any(|dir| dir.join("wl-copy").is_file() && dir.join("wl-paste").is_file())
    })
}

/// Clipboard tools set and read both selections through data-control,
/// without a window of their own that would be tiled and resize the
/// others.
#[test]
fn clipboard_tools_work_without_a_window() {
    if !have_wl_clipboard() {
        eprintln!("skipped: no wl-copy or wl-paste");
        return;
    }
    let ri3 = Ri3::start(
        "data-control",
        "[bar]\nenabled = false\n\n[xwayland]\nenabled = false\n",
    );
    let mut events = subscribe(&ri3, "window");
    let wayland = ri3.runtime.join("wayland-1");
    let paste = |primary: bool| {
        let mut cmd = Command::new("wl-paste");
        cmd.arg("--no-newline").env("WAYLAND_DISPLAY", &wayland);
        if primary {
            cmd.arg("--primary");
        }
        let out = cmd.output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    for (primary, text) in [(false, "copied"), (true, "selected")] {
        let mut cmd = Command::new("wl-copy");
        cmd.args(["--foreground", text])
            .env("WAYLAND_DISPLAY", &wayland);
        if primary {
            cmd.arg("--primary");
        }
        let mut copy = cmd.spawn().unwrap();
        ri3.wait_for(|| paste(primary) == text);
        let _ = copy.kill();
        let _ = copy.wait();
    }
    // The first window event is of a window opened afterwards: the tools
    // opened none.
    client::spawn(&wayland, client::Kind::Window("after"));
    let new = next_event(&mut events);
    assert_eq!(
        (new["change"].as_str(), new["app_id"].as_str()),
        (Some("new"), Some("after")),
        "{new}"
    );
}
