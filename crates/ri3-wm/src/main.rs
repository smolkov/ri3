//! The `ri3` compositor.

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("RI3_LOG")
                .unwrap_or_else(|_| "info".into()),
        )
        .init();
    tracing::info!("ri3 {}", env!("CARGO_PKG_VERSION"));
}
