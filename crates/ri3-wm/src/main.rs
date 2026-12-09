//! The `ri3` compositor.

mod backend;
mod bar;
mod devices;
mod displays;
mod dmabuf;
mod focus;
mod handlers;
mod headless;
mod idle;
mod input;
mod ipc;
mod layers;
mod lock;
mod logind;
mod notices;
mod render;
mod runner;
mod screenshot;
mod settings;
mod startup;
mod state;
mod theme;
mod winit;
mod xwayland;

use std::path::PathBuf;
use std::process::ExitCode;

use ri3_core::config::{Config, write_default_config};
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
                    "usage: ri3 [--nested | --headless] [--config PATH]\n\n  \
                     Without --nested or --headless, ri3 runs from a TTY.\n\n  \
                     --nested       run in a window of the current session\n  \
                     --headless     run without a screen (for tests)\n  \
                     --config PATH  config file (default $XDG_CONFIG_HOME/ri3/config.toml)"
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
    if let Err(e) = ri3_core::config::host::read_host_name() {
        warn!("config: {e}");
    }
    if let Some(p) = path {
        match ri3_core::config::rename_old(p) {
            Ok(Some(old)) => info!("config: renamed {} to {}", old.display(), p.display()),
            Ok(None) => {}
            Err(e) => warn!("config: {e}"),
        }
        // First start: give the user a file that shows every option.
        match write_default_config(p) {
            Ok(true) => info!("config: wrote the default config to {}", p.display()),
            Ok(false) => {}
            Err(e) => warn!("config: {e}; running with the defaults"),
        }
    }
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

fn run(args: Args) -> Result<(), String> {
    if args.nested && args.headless {
        return Err("--nested and --headless exclude each other".into());
    }
    if !args.nested && !args.headless {
        let inside = ["WAYLAND_DISPLAY", "DISPLAY"]
            .into_iter()
            .find(|v| std::env::var_os(v).is_some_and(|x| !x.is_empty()));
        if let Some(var) = inside {
            return Err(format!(
                "${var} is set, so this is inside a graphical session, which owns the screen. \
                 Log in on a text console (Ctrl+Alt+F3) and start ri3 there, \
                 or run `ri3 --nested` here"
            ));
        }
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
    bar::init(&mut state, &handle)?;
    runner::init(&mut state, &handle)?;
    settings::init(&mut state, &handle)?;
    idle::init(&handle)?;
    startup::init(&mut state, &handle)?;
    screenshot::init(&mut state, &handle)?;
    if args.headless {
        headless::init(&mut state, &handle)?;
    } else if args.nested {
        // The input goes to the session around ri3, so it never looks idle.
        state.idle.enabled = false;
        winit::init(&mut state, &handle)?;
    } else {
        backend::tty::init(&mut state, &handle)?;
        logind::init(&mut state, &handle)?;
        // Only the session that owns the screen: a nested or headless ri3
        // must not take the environment of the session around it.
        state.exports_env = true;
        state.export_session_env();
    }
    info!(
        "listening on WAYLAND_DISPLAY={}",
        socket_name.to_string_lossy()
    );
    xwayland::init(&mut state, &handle)?;
    state.start_bar();
    state.start_session_programs();

    event_loop
        .run(None, &mut state, |state| {
            if let Err(e) = display.dispatch_clients(state) {
                warn!("dispatch clients: {e}");
            }
            if let Err(e) = display.flush_clients() {
                warn!("flush clients: {e}");
            }
        })
        .map_err(|e| format!("event loop: {e}"))?;
    state.backend.failure().map_or(Ok(()), Err)
}

/// The log file used from a TTY, where stderr is not seen:
/// `$XDG_STATE_HOME/ri3/ri3.log`. The previous one is kept as `ri3.log.old`.
fn open_log_file() -> Option<std::fs::File> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    let dir = state.join("ri3");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("ri3.log");
    let _ = std::fs::rename(&path, dir.join("ri3.log.old"));
    std::fs::File::create(path).ok()
}

fn init_logging(to_file: bool) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let filter = tracing_subscriber::EnvFilter::try_from_env("RI3_LOG")
        .unwrap_or_else(|_| "info,smithay=warn,winit=warn".into());
    let file = to_file.then(open_log_file).flatten().map(|f| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(std::sync::Arc::new(f))
    });
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(file)
        .init();
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("ri3: {e}");
            return ExitCode::FAILURE;
        }
    };
    init_logging(!args.nested && !args.headless);
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            eprintln!("ri3: {e}");
            eprintln!("ri3: `ri3-tool doctor` checks the setup and names a fix");
            ExitCode::FAILURE
        }
    }
}
