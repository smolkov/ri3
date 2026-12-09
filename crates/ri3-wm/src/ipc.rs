//! The IPC socket: accepting clients, answering requests, sending events.
//! The protocol itself is in `ri3_core::ipc`.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ri3_core::command;
use ri3_core::ipc::{self, Connection, Event, EventKind, Handler, Snapshot};
use ri3_core::tree::Tree;
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction};
use tracing::{debug, info, warn};

use crate::state::Ri3;

/// A client that does not read its replies for this long is dropped.
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct IpcServer {
    pub path: Option<PathBuf>,
    clients: HashMap<u64, Client>,
    next: u64,
    /// The state events were last computed from.
    last: Snapshot,
    /// While a client's request runs, its events wait here, so that
    /// client gets them too, after its reply.
    handling: bool,
    held: Vec<Event>,
}

struct Client {
    /// A second handle to the socket, for writing; the event source owns
    /// the first.
    writer: UnixStream,
    conn: Connection,
}

impl Client {
    /// Writes `lines`; on failure the socket is shut down, so its event
    /// source sees the end and removes the client.
    fn send(&mut self, lines: &[String]) -> bool {
        for line in lines {
            if let Err(e) = self.writer.write_all(line.as_bytes()) {
                debug!("ipc client: {e}");
                let _ = self.writer.shutdown(std::net::Shutdown::Both);
                return false;
            }
        }
        true
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        if let Some(p) = &self.path {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Picks the socket path: the default one, unless another ri3 answers
/// there (a nested ri3 inside ri3); then one with our process id.
fn choose_path() -> Result<PathBuf, String> {
    let default = ipc::default_socket_path().ok_or("XDG_RUNTIME_DIR is not set")?;
    let dir = default.parent().unwrap_or(Path::new("/"));
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    if UnixStream::connect(&default).is_err() {
        // Nobody listens: a socket left by a crashed ri3, or nothing.
        let _ = std::fs::remove_file(&default);
        return Ok(default);
    }
    let own = dir.join(format!("ipc-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&own);
    Ok(own)
}

pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let path = choose_path()?;
    let listener =
        UnixListener::bind(&path).map_err(|e| format!("ipc socket {}: {e}", path.display()))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("ipc socket: {e}"))?;
    info!("ipc socket {}", path.display());
    state.ipc.path = Some(path);
    state.ipc.last = Snapshot::take(&state.tree);

    let clients = handle.clone();
    handle
        .insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            move |_, listener, state| {
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => add_client(state, &clients, stream),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => {
                            warn!("ipc accept: {e}");
                            break;
                        }
                    }
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| format!("ipc source: {e}"))?;
    Ok(())
}

fn add_client(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>, stream: UnixStream) {
    let setup = stream
        .set_nonblocking(false)
        .and_then(|()| stream.set_write_timeout(Some(WRITE_TIMEOUT)))
        .and_then(|()| stream.try_clone());
    let writer = match setup {
        Ok(w) => w,
        Err(e) => {
            warn!("ipc client: {e}");
            return;
        }
    };
    let id = state.ipc.next;
    state.ipc.next += 1;
    let source = Generic::new(stream, Interest::READ, Mode::Level);
    let inserted = handle.insert_source(source, move |_, stream, state| {
        // The socket is readable, so one read does not block.
        let mut buf = [0u8; 4096];
        let keep = match (&**stream).read(&mut buf) {
            Ok(0) => false,
            Ok(n) => state.ipc_receive(id, &buf[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => true,
            Err(e) => {
                debug!("ipc client {id}: {e}");
                false
            }
        };
        if keep {
            Ok(PostAction::Continue)
        } else {
            state.ipc.clients.remove(&id);
            Ok(PostAction::Remove)
        }
    });
    match inserted {
        Ok(_) => {
            state.ipc.clients.insert(
                id,
                Client {
                    writer,
                    conn: Connection::default(),
                },
            );
        }
        Err(e) => warn!("ipc client source: {e}"),
    }
}

impl Handler for Ri3 {
    fn command(&mut self, text: &str) -> Result<(), String> {
        let commands = command::parse(text).map_err(|e| e.to_string())?;
        self.run_commands(&commands)
    }

    fn tree(&self) -> &Tree {
        &self.tree
    }

    fn bar(&self) -> ri3_core::config::Bar {
        self.config.bar.clone()
    }

    fn sound(&self) -> ri3_core::config::Sound {
        self.config.sound
    }

    fn runner(&self) -> ri3_core::config::Runner {
        self.config.runner.clone()
    }

    fn bindings(&self) -> ipc::Bindings {
        ipc::Bindings::new(&self.config, &self.mode)
    }

    fn layer_focus(&self) -> Option<String> {
        self.keyboard_layer_namespace()
    }

    fn locked(&self) -> bool {
        self.lock.is_locked()
    }

    fn output_info(&self) -> Vec<ri3_core::outputs::OutputInfo> {
        Ri3::output_info(self)
    }

    fn inputs(&self) -> Vec<ri3_core::ipc::InputInfo> {
        self.input_info()
    }

    fn config_path(&self) -> Option<std::path::PathBuf> {
        self.config_path.clone()
    }

    fn theme(&self) -> ri3_core::theme::Resolved {
        self.theme.clone()
    }

    fn themes(&self) -> Vec<ri3_core::theme::Entry> {
        self.theme_list()
    }

    fn take_output(&mut self) -> Option<String> {
        self.command_output.take()
    }

    fn record_keys(&mut self, on: bool) -> Result<(), String> {
        if on && self.lock.is_locked() {
            return Err("the session is locked".into());
        }
        self.recording_keys = on;
        Ok(())
    }
}

impl IpcServer {
    /// Whether a client's request is running.
    pub fn is_handling(&self) -> bool {
        self.handling
    }

    /// Whether some client listens to events of `kind`.
    pub fn has_subscriber(&self, kind: EventKind) -> bool {
        self.clients.values().any(|c| c.conn.is_subscribed(kind))
    }
}

impl Ri3 {
    /// Handles bytes from client `id`; false drops the client.
    fn ipc_receive(&mut self, id: u64, bytes: &[u8]) -> bool {
        let Some(mut client) = self.ipc.clients.remove(&id) else {
            return false;
        };
        self.ipc.handling = true;
        let result = client.conn.receive(bytes, self);
        self.ipc.handling = false;
        let keep = match result {
            Ok(lines) => client.send(&lines),
            Err(e) => {
                warn!("ipc client {id}: {e}");
                false
            }
        };
        if keep {
            self.ipc.clients.insert(id, client);
        }
        let held = std::mem::take(&mut self.ipc.held);
        self.emit(&held);
        // A client that just subscribed to notices gets those held.
        self.flush_notices();
        keep
    }

    /// Sends `events` to the clients that subscribed to them.
    pub fn emit(&mut self, events: &[Event]) {
        if events.is_empty() {
            return;
        }
        if self.ipc.handling {
            self.ipc.held.extend_from_slice(events);
            return;
        }
        for e in events {
            debug!("event {e:?}");
        }
        self.ipc.clients.retain(|_, c| {
            let lines: Vec<String> = events.iter().filter_map(|e| c.conn.event_line(e)).collect();
            c.send(&lines)
        });
    }

    /// Sends the events for what changed in the tree since the last call.
    pub fn emit_tree_events(&mut self) {
        let now = Snapshot::take(&self.tree);
        let events = self.ipc.last.events(&now);
        self.ipc.last = now;
        self.emit(&events);
    }
}
