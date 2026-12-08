//! `ri3msg`: sends one request to ri3 over IPC and prints the reply.
//!
//! ```text
//! ri3msg workspace 3             # runs a command, prints {"ok":true}
//! ri3msg -t get_tree             # prints the tree
//! ri3msg -t subscribe -m window  # prints window events until ri3 exits
//! ```
//!
//! Exits with 1 when ri3 cannot be reached or a command fails.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::ExitCode;

use ri3_core::ipc::{self, EventKind, Request};
use serde_json::Value;

const USAGE: &str = "\
usage: ri3msg [-s SOCKET] [-t TYPE] [-m] [-p] [MESSAGE...]

  -s, --socket PATH  the IPC socket (default $RI3_SOCK, else
                     $XDG_RUNTIME_DIR/ri3/ipc.sock)
  -t, --type TYPE    command (default), get_tree, get_workspaces,
                     get_outputs, get_inputs, get_bar_config,
                     get_sound_config, get_config, get_theme,
                     get_themes, record_keys or subscribe
  -m, --monitor      with subscribe: print events until ri3 exits,
                     instead of only the first one
  -p, --pretty       print JSON indented
  -q, --quiet        print nothing; only the exit status tells

MESSAGE is the command for `command`, `on` or `off` for `record_keys`,
and event names (window, workspace, mode, reload, output, bar, ui, lock,
settings, input, keys, theme, notice; default all) for `subscribe`.
A command that prints text, such as `theme list`, prints only that text.";

struct Args {
    socket: Option<PathBuf>,
    kind: String,
    monitor: bool,
    pretty: bool,
    quiet: bool,
    message: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        socket: None,
        kind: "command".into(),
        monitor: false,
        pretty: false,
        quiet: false,
        message: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "-s" | "--socket" => args.socket = Some(it.next().ok_or("-s needs a path")?.into()),
            "-t" | "--type" => args.kind = it.next().ok_or("-t needs a type")?,
            "-m" | "--monitor" => args.monitor = true,
            "-p" | "--pretty" => args.pretty = true,
            "-q" | "--quiet" => args.quiet = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "-v" | "--version" => {
                println!("ri3msg {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--" => args.message.extend(it.by_ref()),
            s if s.starts_with('-') && args.message.is_empty() => {
                return Err(format!("unknown option `{s}`\n\n{USAGE}"));
            }
            _ => args.message.push(a),
        }
    }
    Ok(args)
}

fn request(args: &Args) -> Result<Request, String> {
    let text = args.message.join(" ");
    let no_message = |r: Request| {
        if text.is_empty() {
            Ok(r)
        } else {
            Err(format!("`{}` takes no message", args.kind))
        }
    };
    match args.kind.as_str() {
        "command" if text.trim().is_empty() => Err(format!("no command given\n\n{USAGE}")),
        "command" => Ok(Request::Command { command: text }),
        "get_tree" => no_message(Request::GetTree),
        "get_workspaces" => no_message(Request::GetWorkspaces),
        "get_outputs" => no_message(Request::GetOutputs),
        "get_inputs" => no_message(Request::GetInputs),
        "get_bar_config" => no_message(Request::GetBarConfig),
        "get_sound_config" => no_message(Request::GetSoundConfig),
        "get_config" => no_message(Request::GetConfig),
        "get_theme" => no_message(Request::GetTheme),
        "get_themes" => no_message(Request::GetThemes),
        "record_keys" => match text.trim() {
            "on" => Ok(Request::RecordKeys { on: true }),
            "off" => Ok(Request::RecordKeys { on: false }),
            _ => Err("`record_keys` takes `on` or `off`".into()),
        },
        "subscribe" => {
            let events = if args.message.is_empty() {
                EventKind::ALL.to_vec()
            } else {
                args.message
                    .iter()
                    .flat_map(|m| m.split([',', ' ']))
                    .filter(|m| !m.is_empty())
                    .map(|m| {
                        serde_json::from_value(Value::String(m.into()))
                            .map_err(|_| format!("unknown event `{m}`"))
                    })
                    .collect::<Result<_, _>>()?
            };
            Ok(Request::Subscribe { events })
        }
        other => Err(format!("unknown type `{other}`\n\n{USAGE}")),
    }
}

fn print(args: &Args, line: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| format!("bad reply: {e}"))?;
    if !args.quiet {
        if let Some(text) = value.get("output").and_then(Value::as_str) {
            print!("{text}");
            if !text.ends_with('\n') {
                println!();
            }
        } else if args.pretty {
            println!(
                "{}",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            );
        } else {
            println!("{}", line.trim_end());
        }
    }
    Ok(value)
}

fn run(args: &Args) -> Result<bool, String> {
    let req = request(args)?;
    let path = args
        .socket
        .clone()
        .or_else(ipc::socket_path)
        .ok_or("no socket: set RI3_SOCK or XDG_RUNTIME_DIR, or use -s")?;
    let mut stream = UnixStream::connect(&path)
        .map_err(|e| format!("{}: {e}; is ri3 running?", path.display()))?;
    let mut line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .map_err(|e| e.to_string())?;

    let mut lines = BufReader::new(stream).lines();
    let mut next = || -> Result<String, String> {
        lines
            .next()
            .ok_or("ri3 closed the connection")?
            .map_err(|e| e.to_string())
    };
    let reply = next()?;
    let subscribe = matches!(req, Request::Subscribe { .. });
    let value = if subscribe {
        serde_json::from_str::<Value>(&reply).map_err(|e| format!("bad reply: {e}"))?
    } else {
        print(args, &reply)?
    };
    if value.get("ok") == Some(&Value::Bool(false)) {
        if subscribe {
            print(args, &reply)?;
        }
        if let Some(e) = value.get("error").and_then(Value::as_str) {
            eprintln!("ri3msg: {e}");
        }
        return Ok(false);
    }
    if subscribe {
        loop {
            match next() {
                Ok(event) => {
                    print(args, &event)?;
                    if !args.monitor {
                        break;
                    }
                }
                // ri3 exiting ends a monitor normally.
                Err(_) if args.monitor => break,
                Err(e) => return Err(e),
            }
        }
    }
    Ok(true)
}

fn main() -> ExitCode {
    let result = parse_args().and_then(|a| run(&a));
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("ri3msg: {e}");
            ExitCode::FAILURE
        }
    }
}
