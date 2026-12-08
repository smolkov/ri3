//! Which iced renderer a UI draws with (`spec/architecture.md`, UI
//! toolkit): `wgpu` on the GPU, or `tiny-skia` in software.
//!
//! iced picks its renderer from `ICED_BACKEND` alone, and setting an
//! environment variable in a running program is not safe. So a UI that
//! should draw in software starts itself again with
//! `ICED_BACKEND=tiny-skia`, before anything else runs. A value the user
//! set wins.
//!
//! wgpu panics, instead of failing, when the compositor cannot take GPU
//! buffers (no `zwp_linux_dmabuf_v1`, as in a headless `ri3`), or when
//! the GPU it picked cannot show on the compositor's (a laptop with two
//! GPUs). So a UI uses the GPU only when the compositor offers it,
//! prefers the integrated GPU, which usually drives the screens, and
//! starts again in software when the renderer panics ([`run`]).

use std::os::unix::process::CommandExt;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, QueueHandle};

/// The environment variable iced picks its renderer by.
pub const BACKEND: &str = "ICED_BACKEND";
const SOFTWARE: &str = "tiny-skia";
/// wgpu first; iced falls back to tiny-skia when wgpu fails cleanly.
const GPU: &str = "wgpu,tiny-skia";
/// wgpu's GPU choice; `low` is the integrated GPU.
const POWER: &str = "WGPU_POWER_PREF";
const DMABUF: &str = "zwp_linux_dmabuf_v1";

/// What a UI draws with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    /// The GPU when the compositor takes GPU buffers, else software.
    Gpu,
    /// Always software: small surfaces redrawn rarely, such as the bar.
    Software,
}

/// Makes sure the UI draws with `want`; may start the program again, so
/// call it first in `main`. Returns only when the program goes on.
pub fn choose(want: Renderer) {
    if std::env::var_os(BACKEND).is_some() {
        return;
    }
    let gpu = want == Renderer::Gpu && offers_dmabuf();
    let e = restart(if gpu { GPU } else { SOFTWARE });
    // Only reached when the exec failed: iced picks on its own.
    eprintln!("cannot start again with {BACKEND}: {e}");
}

/// Runs the UI; when it panics on the GPU, it starts again in software.
/// A panic in software, or a failed restart, is an error.
pub fn run(ui: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(ui)) {
        Ok(result) => result,
        Err(_) if !in_software() => {
            eprintln!("the GPU renderer failed; starting again with {BACKEND}={SOFTWARE}");
            Err(format!("cannot start again: {}", restart(SOFTWARE)))
        }
        Err(_) => Err("the UI panicked".into()),
    }
}

fn in_software() -> bool {
    std::env::var(BACKEND).is_ok_and(|b| b == SOFTWARE)
}

/// Replaces the program by itself with `ICED_BACKEND=backend`; returns
/// only when that fails.
fn restart(backend: &str) -> std::io::Error {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return e,
    };
    let mut command = std::process::Command::new(exe);
    command
        .args(std::env::args_os().skip(1))
        .env(BACKEND, backend);
    if backend == GPU && std::env::var_os(POWER).is_none() {
        command.env(POWER, "low");
    }
    command.exec()
}

struct Registry;

impl Dispatch<WlRegistry, GlobalListContents> for Registry {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Whether the compositor takes GPU buffers. False when it cannot be
/// asked: the UI then draws in software, which always works.
fn offers_dmabuf() -> bool {
    let Ok(conn) = Connection::connect_to_env() else {
        return false;
    };
    let Ok((globals, _queue)) = registry_queue_init::<Registry>(&conn) else {
        return false;
    };
    globals
        .contents()
        .with_list(|list| list.iter().any(|g| g.interface == DMABUF))
}
