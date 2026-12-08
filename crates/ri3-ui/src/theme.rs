//! The theme from `ri3` (RFC 0010): read once with `get_theme`, then
//! followed through `theme` events, so a UI changes its colours without
//! restarting. Without `ri3` a UI keeps `ri3-dark`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use iced::futures::{SinkExt, Stream, StreamExt};
use ri3_core::ipc::{EventKind, Request, socket_path};
use ri3_core::theme::Resolved;
use serde_json::Value;

/// How long a UI waits for `ri3` to answer at start.
const TIMEOUT: Duration = Duration::from_secs(2);

fn connect() -> Result<(UnixStream, BufReader<UnixStream>), String> {
    let path = socket_path().ok_or("no IPC socket")?;
    let writer = UnixStream::connect(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let reader = BufReader::new(writer.try_clone().map_err(|e| e.to_string())?);
    Ok((writer, reader))
}

fn request(
    writer: &mut UnixStream,
    reader: &mut BufReader<UnixStream>,
    request: &Request,
) -> Result<Value, String> {
    let mut line = serde_json::to_string(request).map_err(|e| e.to_string())?;
    line.push('\n');
    writer
        .write_all(line.as_bytes())
        .map_err(|e| e.to_string())?;
    read(reader)
}

fn read(reader: &mut BufReader<UnixStream>) -> Result<Value, String> {
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) => Err("ri3 closed the connection".into()),
        Ok(_) => serde_json::from_str(&line).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// The theme in use; `ri3-dark` when `ri3` cannot be asked.
pub fn current() -> Resolved {
    let ask = || -> Result<Resolved, String> {
        let (mut writer, mut reader) = connect()?;
        writer
            .set_read_timeout(Some(TIMEOUT))
            .map_err(|e| e.to_string())?;
        let v = request(&mut writer, &mut reader, &Request::GetTheme)?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    };
    ask().unwrap_or_else(|e| {
        tracing::debug!("theme: {e}; using ri3-dark");
        Resolved::default()
    })
}

/// The theme of a `theme` event.
pub fn from_event(event: &Value) -> Option<Resolved> {
    (event["event"] == "theme")
        .then(|| serde_json::from_value(event["theme"].clone()).ok())
        .flatten()
}

/// Every theme `ri3` applies from now on. Ends quietly when `ri3` goes.
pub fn stream() -> impl Stream<Item = Resolved> {
    iced::stream::channel(8, async |mut out| {
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            let follow = || -> Result<(), String> {
                let (mut writer, mut reader) = connect()?;
                let reply = request(
                    &mut writer,
                    &mut reader,
                    &Request::Subscribe {
                        events: vec![EventKind::Theme],
                    },
                )?;
                if reply["ok"] != true {
                    return Err(format!("subscribe failed: {reply}"));
                }
                loop {
                    let event = read(&mut reader)?;
                    if let Some(t) = from_event(&event)
                        && tx.unbounded_send(t).is_err()
                    {
                        return Ok(());
                    }
                }
            };
            if let Err(e) = follow() {
                tracing::debug!("theme events: {e}");
            }
        });
        while let Some(t) = rx.next().await {
            if out.send(t).await.is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ri3_core::ipc::Event;

    #[test]
    fn a_theme_event_reads_back() {
        let r = Resolved {
            name: "nord".into(),
            ..Resolved::default()
        };
        let event = Event::Theme {
            theme: Box::new(r.clone()),
        };
        let v: Value = serde_json::to_value(&event).unwrap();
        assert_eq!(from_event(&v), Some(r));
        assert_eq!(from_event(&serde_json::json!({"event": "reload"})), None);
    }
}
