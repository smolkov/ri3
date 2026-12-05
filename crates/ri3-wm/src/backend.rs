//! Where frames go and input comes from.

use crate::winit::WinitData;

#[derive(Default)]
pub enum Backend {
    /// Before the backend starts.
    #[default]
    None,
    /// A window in another Wayland or X11 session (`--nested`).
    Winit(Box<WinitData>),
}

impl Backend {
    pub fn request_redraw(&self) {
        match self {
            Self::None => {}
            Self::Winit(w) => w.backend.window().request_redraw(),
        }
    }
}
