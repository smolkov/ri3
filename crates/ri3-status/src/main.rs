//! `ri3-status`: the ri3 status bar (RFC 0002) and its quick panels
//! (RFC 0003). One layer-shell bar per output, fed by ri3's IPC, and the
//! Wi-Fi and sound panels with their backends; the notices and the
//! session dialog (RFC 0013). See `spec/status-bar.md`.

mod app;
mod blocks;
mod dialog;
mod ipc;
mod model;
mod notices;
mod panels;

use std::process::ExitCode;

fn main() -> ExitCode {
    // The bar draws in software (`spec/status-bar.md`): it is small,
    // always shown and redrawn rarely, and starts without a GPU device.
    ri3_ui::renderer::choose(ri3_ui::renderer::Renderer::Software);
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("RI3_LOG")
                .unwrap_or_else(|_| "info,iced=warn,wgpu=warn,layershellev=warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "--version" | "-v" => {
                println!("ri3-status {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            _ => {
                println!(
                    "usage: ri3-status\n\nThe ri3 status bar and quick panels; ri3 starts it. Its settings are `[bar]` and `[sound]` in the ri3 config."
                );
                return ExitCode::SUCCESS;
            }
        }
    }
    match app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}
