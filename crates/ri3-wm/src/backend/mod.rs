//! Where frames go and input comes from.

pub mod tty;

use tracing::warn;

use crate::winit::WinitData;

#[derive(Default)]
pub enum Backend {
    /// Before the backend starts, and while a backend function has taken
    /// its data out of the state.
    #[default]
    None,
    /// A window in another Wayland or X11 session (`--nested`).
    Winit(Box<WinitData>),
    /// No screen (`--headless`), for tests.
    Headless,
    /// The screens and input devices of this computer, from a TTY.
    Tty(Box<tty::TtyData>),
}

impl Backend {
    pub fn request_redraw(&self) {
        match self {
            Self::None | Self::Headless => {}
            Self::Winit(w) => w.backend.window().request_redraw(),
            Self::Tty(t) => t.schedule_render(),
        }
    }

    /// Why the backend stopped ri3, if it gave up.
    pub fn failure(&self) -> Option<String> {
        match self {
            Self::Tty(t) => t.failure().map(str::to_owned),
            _ => None,
        }
    }

    /// Turns the screens off (DPMS) or on again; only from a TTY.
    pub fn set_screens(&mut self, on: bool) {
        if let Self::Tty(t) = self {
            t.set_screens(on);
        }
    }

    /// Switches to virtual terminal `vt`; only from a TTY.
    pub fn change_vt(&mut self, vt: i32) {
        if let Self::Tty(t) = self
            && let Err(e) = t.change_vt(vt)
        {
            warn!("switch to VT {vt}: {e}");
        }
    }
}
