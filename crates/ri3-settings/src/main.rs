//! `ri3-settings`: the ri3 settings window (RFC 0008). See
//! `spec/settings.md`.

mod app;
mod config_file;
mod ipc;
mod pages;
mod preview;

use std::process::ExitCode;

use ri3_core::command::SettingsPage;

const USAGE: &str = "usage: ri3-settings [--page PAGE]

  The ri3 settings window; the `settings` command starts it.

  --page PAGE  open on PAGE: display, keys, input, keyboard, mouse,
               touchpad or power";

fn main() -> ExitCode {
    ri3_ui::renderer::choose(ri3_ui::renderer::Renderer::Gpu);
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("RI3_LOG")
                .unwrap_or_else(|_| "info,iced=warn,iced_winit=warn,wgpu=warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => ri3_ui::renderer::run(|| app::run(None)),
        ["--page", name] => match SettingsPage::from_name(name) {
            Some(page) => ri3_ui::renderer::run(|| app::run(Some(page))),
            None => Err(format!("unknown page `{name}`\n\n{USAGE}")),
        },
        ["--version" | "-v"] => {
            println!("ri3-settings {}", env!("CARGO_PKG_VERSION"));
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
            eprintln!("ri3-settings: {e}");
            ExitCode::FAILURE
        }
    }
}
