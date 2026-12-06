//! The `ri3` compositor.

mod backend;
mod handlers;
mod headless;
mod input;
mod ipc;
mod layers;
mod render;
mod startup;
mod state;
mod winit;

use std::path::PathBuf;
use std::process::ExitCode;

use ri3_core::config::Config;
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::{EventLoop, Interest, Mode, PostAction};
use smithay::reexports::wayland_server::Display;
use smithay::wayland::socket::ListeningSocketSource;
use tracing::{error, info, warn};

use crate::state::{Ri3, check_key_names, client_data};

struct Args {
    nested: bool,
    headless: bool,
    config: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        nested: false,
        headless: false,
        config: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--nested" => args.nested = true,
            "--headless" => args.headless = true,
            "--config" | "-c" => {
                args.config = Some(it.next().ok_or("--config needs a path")?.into());
            }
            "--version" | "-v" => {
                println!("ri3 {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!(
                    "usage: ri3 [--nested] [--config PATH]\n\n  \
                     --nested       run in a window of the current session\n  \
                     --headless     run without a screen (for tests)\n  \
                     --config PATH  config file (default $XDG_CONFIG_HOME/ri3/config)"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument `{other}`; see --help")),
        }
    }
    Ok(args)
}

/// Loads the config. At startup there is no old config to keep, so an
/// invalid file falls back to the defaults, with the error in the log.
fn load_config(path: Option<&PathBuf>) -> Config {
    let result = match path {
        Some(p) => Config::load(p),
        None => Ok(Config::default()),
    }
    .and_then(|c| check_key_names(&c).map(|()| c));
    match result {
        Ok(c) => {
            for w in &c.warnings {
                warn!("config: {w}");
            }
            c
        }
        Err(e) => {
            error!("config: {e}; using the defaults");
            Config::default()
        }
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    if args.nested && args.headless {
        return Err("--nested and --headless exclude each other".into());
    }
    if !args.nested && !args.headless {
        return Err(
            "running from a TTY is not built yet (RFC 0001 step 9); use `ri3 --nested`".into(),
        );
    }
    let config_path = args.config.or_else(Config::default_path);
    let config = load_config(config_path.as_ref());

    let mut event_loop: EventLoop<'static, Ri3> =
        EventLoop::try_new().map_err(|e| format!("event loop: {e}"))?;
    let mut display: Display<Ri3> = Display::new().map_err(|e| format!("display: {e}"))?;
    let handle = event_loop.handle();

    let socket = ListeningSocketSource::new_auto().map_err(|e| format!("socket: {e}"))?;
    let socket_name = socket.socket_name().to_os_string();
    handle
        .insert_source(socket, |stream, (), state| {
            if let Err(e) = state.display_handle.insert_client(stream, client_data()) {
                warn!("new client: {e}");
            }
        })
        .map_err(|e| format!("socket source: {e}"))?;
    let poll_fd = display
        .backend()
        .poll_fd()
        .try_clone_to_owned()
        .map_err(|e| format!("display fd: {e}"))?;
    handle
        .insert_source(
            Generic::new(poll_fd, Interest::READ, Mode::Level),
            |_, _, _| Ok(PostAction::Continue),
        )
        .map_err(|e| format!("display source: {e}"))?;

    let mut state = Ri3::new(
        display.handle(),
        event_loop.get_signal(),
        socket_name.clone(),
        config,
        config_path,
    )?;
    ipc::init(&mut state, &handle)?;
    if args.headless {
        headless::init(&mut state, &handle)?;
    } else {
        winit::init(&mut state, &handle)?;
    }
    info!(
        "listening on WAYLAND_DISPLAY={}",
        socket_name.to_string_lossy()
    );
    state.run_startup();

    event_loop
        .run(None, &mut state, |state| {
            if let Err(e) = display.dispatch_clients(state) {
                warn!("dispatch clients: {e}");
            }
            if let Err(e) = display.flush_clients() {
                warn!("flush clients: {e}");
            }
        })
        .map_err(|e| format!("event loop: {e}"))
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("RI3_LOG")
                .unwrap_or_else(|_| "info,smithay=warn,winit=warn".into()),
        )
        .init();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            eprintln!("ri3: {e}");
            ExitCode::FAILURE
        }
    }
}
