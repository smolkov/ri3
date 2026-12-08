//! `ri3-lock`: the ri3 lock screen (RFC 0006). It locks the session with
//! `ext-session-lock`, shows the time and a password field on every
//! output, and unlocks when PAM accepts the password. See
//! `spec/lock-screen.md`.

mod app;
mod auth;
mod field;

use std::process::ExitCode;

const USAGE: &str = "usage: ri3-lock

  The ri3 lock screen; the `lock` command starts it. It locks the
  session until the user's password is typed. Exits with 1 when the
  compositor refuses the lock.";

fn main() -> ExitCode {
    ri3_ui::renderer::choose(ri3_ui::renderer::Renderer::Gpu);
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("RI3_LOG").unwrap_or_else(|_| {
                "info,iced=warn,wgpu=warn,sessionlockev=warn,iced_sessionlock=warn".into()
            }),
        )
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {}
        ["--version" | "-v"] => {
            println!("ri3-lock {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        ["--help" | "-h"] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    }
    match ri3_ui::renderer::run(app::run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ri3-lock: {e}");
            ExitCode::FAILURE
        }
    }
}
