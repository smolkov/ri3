//! Smoke test: starts `ri3 --headless`, drives it with `ri3msg` and
//! checks the state through IPC. Opens a `foot` window when `foot` is
//! installed.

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

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| Path::new(&d).join(program).is_file()))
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

    if on_path("foot") {
        let mut events = UnixStream::connect(&ri3.socket).unwrap();
        events
            .write_all(b"{\"type\":\"subscribe\",\"events\":[\"window\"]}\n")
            .unwrap();
        events
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut events = BufReader::new(events).lines();
        assert_eq!(events.next().unwrap().unwrap(), "{\"ok\":true}");

        assert_eq!(ri3.json(&["exec", "foot"]), json!({"ok": true}));
        let new: Value = serde_json::from_str(&events.next().unwrap().unwrap()).unwrap();
        assert_eq!(
            (new["event"].clone(), new["change"].clone()),
            (json!("window"), json!("new"))
        );

        let tree = ri3.json(&["-t", "get_tree"]);
        let ws = &tree["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["name"] == "headless")
            .unwrap()["nodes"][0];
        assert_eq!(ws["num"], 4);
        let window = &ws["nodes"][0];
        assert_eq!(window["type"], "window");
        assert_eq!(window["rect"]["width"], 1920);

        assert_eq!(ri3.json(&["kill"]), json!({"ok": true}));
        loop {
            let e: Value = serde_json::from_str(&events.next().unwrap().unwrap()).unwrap();
            if e["change"] == "close" {
                break;
            }
        }
    } else {
        eprintln!("foot is not installed: no window opened");
    }

    assert_eq!(ri3.json(&["exit"]), json!({"ok": true}));
    let status = ri3.child.wait().unwrap();
    assert!(status.success());
}
