//! Smoke test: starts `ri3 --headless`, drives it with `ri3msg` and
//! checks the state through IPC, with a test client's window and panel.

mod client;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

struct Ri3 {
    child: Child,
    runtime: PathBuf,
    socket: PathBuf,
}

impl Ri3 {
    fn start() -> Self {
        let runtime = std::env::temp_dir().join(format!("ri3-smoke-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runtime);
        std::fs::create_dir_all(&runtime).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_ri3"))
            .args(["--headless", "--config"])
            .arg(runtime.join("no-config"))
            .env("XDG_RUNTIME_DIR", &runtime)
            .env_remove("RI3_SOCK")
            .env_remove("WAYLAND_DISPLAY")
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

#[test]
fn headless_session() {
    let mut ri3 = Ri3::start();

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
