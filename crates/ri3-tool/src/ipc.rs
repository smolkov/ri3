//! The few IPC requests `ri3-tool` sends: `reload`, and whether `ri3`
//! answers at all.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use ri3_core::ipc::Request;
use serde_json::Value;

use crate::error::{Result, ToolError};

const TIMEOUT: Duration = Duration::from_secs(3);

/// Sends `request` and reads the reply.
pub fn request(sock: &Path, request: &Request) -> Result<Value> {
    let fail = |e: std::io::Error| ToolError::new(format!("ri3 IPC at {}: {e}", sock.display()));
    let mut stream = UnixStream::connect(sock).map_err(fail)?;
    stream.set_read_timeout(Some(TIMEOUT)).map_err(fail)?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(fail)?;
    let mut line =
        serde_json::to_string(request).map_err(|e| ToolError::new(format!("IPC request: {e}")))?;
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(fail)?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).map_err(fail)?;
    serde_json::from_str(&reply).map_err(|e| ToolError::new(format!("ri3 IPC: bad reply: {e}")))
}

/// Runs a command, such as `reload`.
pub fn command(sock: &Path, command: &str) -> Result<()> {
    let reply = request(
        sock,
        &Request::Command {
            command: command.to_owned(),
        },
    )?;
    if reply["ok"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err(ToolError::new(
            reply["error"].as_str().unwrap_or("ri3 refused").to_owned(),
        ))
    }
}

/// Whether something answers on `sock`.
pub fn answers(sock: &Path) -> bool {
    request(sock, &Request::GetConfig).is_ok()
}
