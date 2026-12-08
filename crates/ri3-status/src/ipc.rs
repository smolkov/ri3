//! Talking to `ri3`: requests on one connection, events on another.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

use iced::futures::{SinkExt, Stream, StreamExt};
use ri3_core::ipc::{EventKind, Request, socket_path};
use serde_json::Value;

/// A connection for requests and their replies.
pub struct Client {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Client {
    pub fn connect() -> Result<Self, String> {
        let path = socket_path().ok_or("no IPC socket: RI3_SOCK and XDG_RUNTIME_DIR are unset")?;
        let writer = UnixStream::connect(&path)
            .map_err(|e| format!("cannot connect to {}: {e}", path.display()))?;
        let reader = BufReader::new(writer.try_clone().map_err(|e| e.to_string())?);
        Ok(Self { writer, reader })
    }

    pub fn request(&mut self, request: &Request) -> Result<Value, String> {
        let mut line = serde_json::to_string(request).map_err(|e| e.to_string())?;
        line.push('\n');
        self.writer
            .write_all(line.as_bytes())
            .map_err(|e| format!("IPC: {e}"))?;
        read_value(&mut self.reader)
    }

    /// Runs a command; the error is ri3's message.
    pub fn command(&mut self, command: &str) -> Result<(), String> {
        let reply = self.request(&Request::Command {
            command: command.to_owned(),
        })?;
        if reply["ok"] == true {
            Ok(())
        } else {
            Err(reply["error"]
                .as_str()
                .unwrap_or("command failed")
                .to_owned())
        }
    }
}

fn read_value(reader: &mut impl BufRead) -> Result<Value, String> {
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) => Err("IPC: ri3 closed the connection".into()),
        Ok(_) => serde_json::from_str(&line).map_err(|e| format!("IPC: bad reply: {e}")),
        Err(e) => Err(format!("IPC: {e}")),
    }
}

/// What the event connection delivers.
#[derive(Clone, Debug)]
pub enum Incoming {
    Event(Value),
    /// The connection is gone: ri3 exited or restarted.
    Lost(String),
}

/// The events the bar follows. `ui` carries the quick panel, sound and
/// session dialog commands; `reload` may change `[sound]`; `notice` is a
/// notice to show; `lock` closes the session dialog.
const EVENTS: [EventKind; 9] = [
    EventKind::Window,
    EventKind::Workspace,
    EventKind::Mode,
    EventKind::Output,
    EventKind::Bar,
    EventKind::Ui,
    EventKind::Reload,
    EventKind::Notice,
    EventKind::Lock,
];

/// A stream of events from a second connection. A thread does the
/// blocking reads and hands each line over.
pub fn events() -> impl Stream<Item = Incoming> {
    iced::stream::channel(64, async |mut out| {
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            let lost = match read_events(&tx) {
                Ok(()) => "ri3 closed the connection".to_owned(),
                Err(e) => e,
            };
            let _ = tx.unbounded_send(Incoming::Lost(lost));
        });
        while let Some(incoming) = rx.next().await {
            if out.send(incoming).await.is_err() {
                break;
            }
        }
    })
}

fn read_events(tx: &iced::futures::channel::mpsc::UnboundedSender<Incoming>) -> Result<(), String> {
    let mut client = Client::connect()?;
    let reply = client.request(&Request::Subscribe {
        events: EVENTS.to_vec(),
    })?;
    if reply["ok"] != true {
        return Err(format!("subscribe failed: {reply}"));
    }
    loop {
        let value = read_value(&mut client.reader)?;
        if tx.unbounded_send(Incoming::Event(value)).is_err() {
            return Ok(());
        }
    }
}
