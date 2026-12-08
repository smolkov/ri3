//! Talking to `ri3`: requests on one connection, events on another.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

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

    /// The input devices, for the Input page.
    pub fn inputs(&mut self) -> Result<Vec<ri3_core::ipc::InputInfo>, String> {
        let reply = self.request(&Request::GetInputs)?;
        serde_json::from_value(reply).map_err(|e| format!("bad input devices from ri3: {e}"))
    }

    /// Every theme, for the Appearance page.
    pub fn themes(&mut self) -> Result<Vec<ri3_core::theme::Entry>, String> {
        let reply = self.request(&Request::GetThemes)?;
        serde_json::from_value(reply).map_err(|e| format!("bad themes from ri3: {e}"))
    }

    /// The displays, for the Display page.
    pub fn outputs(&mut self) -> Result<Vec<crate::pages::display::Output>, String> {
        let reply = self.request(&Request::GetOutputs)?;
        serde_json::from_value(reply).map_err(|e| format!("bad displays from ri3: {e}"))
    }

    /// Starts or stops recording a key combination.
    pub fn record_keys(&mut self, on: bool) -> Result<(), String> {
        let reply = self.request(&Request::RecordKeys { on })?;
        if reply["ok"] == true {
            Ok(())
        } else {
            Err(reply["error"]
                .as_str()
                .unwrap_or("cannot record keys")
                .to_owned())
        }
    }

    /// The config file `ri3` reads.
    pub fn config_path(&mut self) -> Result<PathBuf, String> {
        let reply = self.request(&Request::GetConfig)?;
        reply["path"]
            .as_str()
            .map(PathBuf::from)
            .ok_or_else(|| "ri3 has no config file path".to_owned())
    }

    /// This machine's host file, which may not exist yet; `None` when
    /// the host name is unknown.
    pub fn host_path(&mut self) -> Result<Option<PathBuf>, String> {
        let reply = self.request(&Request::GetConfig)?;
        Ok(reply["host"].as_str().map(PathBuf::from))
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

const EVENTS: [EventKind; 5] = [
    EventKind::Settings,
    EventKind::Reload,
    EventKind::Output,
    EventKind::Input,
    EventKind::Keys,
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
