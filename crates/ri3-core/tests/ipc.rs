//! IPC over a real Unix socket, with a small server over a `ri3-core`
//! tree and no compositor: requests, replies, and events reaching a
//! subscriber when another client changes the tree.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ri3_core::command;
use ri3_core::geometry::Rect;
use ri3_core::ipc::{Connection, Handler, Snapshot};
use ri3_core::tree::{Tree, TreeOptions, WindowId, WindowInfo};
use serde_json::{Value, json};

struct State {
    tree: Tree,
    last: Snapshot,
    /// Write handles and connections of all clients.
    clients: Vec<(UnixStream, Arc<Mutex<Connection>>)>,
}

impl Handler for State {
    fn command(&mut self, text: &str) -> Result<(), String> {
        command::run(&mut self.tree, text)
            .map(drop)
            .map_err(|e| e.to_string())
    }
    fn tree(&self) -> &Tree {
        &self.tree
    }
}

impl State {
    fn broadcast(&mut self) {
        let now = Snapshot::take(&self.tree);
        let events = self.last.events(&now);
        self.last = now;
        for (stream, conn) in &mut self.clients {
            for e in &events {
                if let Some(line) = conn.lock().unwrap().event_line(e) {
                    stream.write_all(line.as_bytes()).unwrap();
                }
            }
        }
    }
}

/// Starts a server thread; returns the socket path.
fn server(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("ri3-ipc-{name}-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).unwrap();
    let mut tree = Tree::new(TreeOptions::default());
    tree.add_output("DP-1", Rect::new(0, 0, 800, 600));
    tree.add_window(
        WindowId(1),
        WindowInfo {
            app_id: "foot".into(),
            title: "shell".into(),
        },
    );
    let last = Snapshot::take(&tree);
    let state = Arc::new(Mutex::new(State {
        tree,
        last,
        clients: Vec::new(),
    }));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let conn = Arc::new(Mutex::new(Connection::default()));
            state
                .lock()
                .unwrap()
                .clients
                .push((stream.try_clone().unwrap(), conn.clone()));
            let state = state.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 1024];
                loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    let mut s = state.lock().unwrap();
                    let lines = conn.lock().unwrap().receive(&buf[..n], &mut *s).unwrap();
                    for l in lines {
                        stream.write_all(l.as_bytes()).unwrap();
                    }
                    s.broadcast();
                }
            });
        }
    });
    path
}

struct Client(BufReader<UnixStream>);

impl Client {
    fn connect(path: &PathBuf) -> Self {
        let s = UnixStream::connect(path).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        Self(BufReader::new(s))
    }
    fn send(&mut self, request: Value) -> Value {
        let mut line = request.to_string();
        line.push('\n');
        self.0.get_mut().write_all(line.as_bytes()).unwrap();
        self.read()
    }
    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.0.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

#[test]
fn requests_and_replies() {
    let path = server("requests");
    let mut c = Client::connect(&path);
    assert_eq!(
        c.send(json!({"type": "command", "command": "split v; workspace 2"})),
        json!({"ok": true})
    );
    let ws = c.send(json!({"type": "get_workspaces"}));
    assert_eq!(ws.as_array().unwrap().len(), 2);
    assert_eq!(ws[1]["focused"], true);
    let bad = c.send(json!({"type": "command", "command": "focus nowhere"}));
    assert_eq!(bad["ok"], false);
    let tree = c.send(json!({"type": "get_tree"}));
    assert_eq!(tree["type"], "root");
    let outputs = c.send(json!({"type": "get_outputs"}));
    assert_eq!(outputs[0]["name"], "DP-1");
}

#[test]
fn subscribers_get_events_from_other_clients() {
    let path = server("events");
    let mut watcher = Client::connect(&path);
    assert_eq!(
        watcher.send(json!({"type": "subscribe", "events": ["workspace"]})),
        json!({"ok": true})
    );
    let mut actor = Client::connect(&path);
    // Window focus does not change: no window event, and the watcher did
    // not ask for those anyway.
    assert_eq!(
        actor.send(json!({"type": "command", "command": "workspace 5"})),
        json!({"ok": true})
    );
    assert_eq!(
        watcher.read(),
        json!({"event": "workspace", "change": "init", "num": 5})
    );
    assert_eq!(
        watcher.read(),
        json!({"event": "workspace", "change": "focus", "num": 5, "old": 1})
    );
    assert_eq!(
        actor.send(json!({"type": "command", "command": "workspace back-and-forth"})),
        json!({"ok": true})
    );
    assert_eq!(watcher.read()["num"], 1);
    // The empty workspace 5 is gone once focus leaves it.
    assert_eq!(
        watcher.read(),
        json!({"event": "workspace", "change": "empty", "num": 5})
    );
}
