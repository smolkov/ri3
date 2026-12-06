//! Talking to `ri3`: one connection for requests and replies.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;

use ri3_core::ipc::{Request, RunnerConfig, socket_path};
use serde_json::Value;

pub struct Client {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

fn connect() -> Result<UnixStream, String> {
    let path = socket_path().ok_or("no IPC socket: RI3_SOCK and XDG_RUNTIME_DIR are unset")?;
    UnixStream::connect(&path).map_err(|e| format!("cannot connect to {}: {e}", path.display()))
}

impl Client {
    pub fn connect() -> Result<Self, String> {
        let writer = connect()?;
        let reader = BufReader::new(writer.try_clone().map_err(|e| e.to_string())?);
        Ok(Self { writer, reader })
    }

    pub fn request(&mut self, request: &Request) -> Result<Value, String> {
        let mut line = serde_json::to_string(request).map_err(|e| e.to_string())?;
        line.push('\n');
        self.writer
            .write_all(line.as_bytes())
            .map_err(|e| format!("IPC: {e}"))?;
        let mut reply = String::new();
        match self.reader.read_line(&mut reply) {
            Ok(0) => Err("IPC: ri3 closed the connection".into()),
            Ok(_) => serde_json::from_str(&reply).map_err(|e| format!("IPC: bad reply: {e}")),
            Err(e) => Err(format!("IPC: {e}")),
        }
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

    pub fn runner_config(&mut self) -> Result<RunnerConfig, String> {
        let value = self.request(&Request::GetRunnerConfig)?;
        serde_json::from_value(value).map_err(|e| format!("bad runner config from ri3: {e}"))
    }
}

/// Calls `f` when ri3 closes the connection: a thread waits on a second
/// connection that asks for nothing.
pub fn on_close(f: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let mut stream = connect()?;
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        while matches!(stream.read(&mut buf), Ok(n) if n > 0) {}
        f();
    });
    Ok(())
}
