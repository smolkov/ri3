//! `ri3-run`: the ri3 application runner (RFC 0004). A list of the
//! installed applications from their `.desktop` files, filtered as you
//! type, recently started ones first. See `spec/panels.md`.

mod app;
mod apps;
mod ipc;
mod start;

use std::process::ExitCode;

const USAGE: &str = "usage: ri3-run [--launch ID | --list]

  The ri3 application runner; the `runner` command starts it.

  --launch ID  start the application with desktop id ID, without the window
  --list       print the applications the runner lists: id and name";

fn main() -> ExitCode {
    ri3_ui::renderer::choose(ri3_ui::renderer::Renderer::Gpu);
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("RI3_LOG")
                .unwrap_or_else(|_| "info,iced=warn,wgpu=warn,layershellev=warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => ri3_ui::renderer::run(app::run),
        ["--launch", id] => launch(id),
        ["--list"] => {
            list();
            Ok(())
        }
        ["--version" | "-v"] => {
            println!("ri3-run {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ri3-run: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `--launch ID`: starts one application, like `gtk-launch`, and counts
/// it as a start for the recent list.
fn launch(id: &str) -> Result<(), String> {
    let id = id.strip_suffix(".desktop").unwrap_or(id);
    let apps = apps::load(&apps::dirs(), &apps::Env::current());
    let app = apps
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| format!("no application with desktop id `{id}`"))?;
    let mut client = ipc::Client::connect()?;
    let config = client.runner_config()?;
    start::app(&mut client, app, &apps, &config.terminal)
}

/// `--list`: what the runner sees, by id.
fn list() {
    let mut apps = apps::load(&apps::dirs(), &apps::Env::current());
    apps.sort_by(|a, b| a.id.cmp(&b.id));
    for a in apps {
        println!("{}\t{}", a.id, a.name);
    }
}
