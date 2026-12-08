//! `linux-dmabuf`: clients that draw on the GPU (wgpu, Vulkan, EGL, such
//! as iced with `wgpu`, Firefox, mpv) hand their buffers to `ri3` as
//! DMA-BUFs instead of copying every frame through shared memory.
//!
//! The global exists while a renderer can import buffers: from the TTY
//! once the primary GPU is open, nested once the window is up. Each
//! buffer a client creates is imported into the renderer at once, so a
//! buffer it cannot use is refused there and the client falls back.

use smithay::backend::allocator::Format;
use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::delegate_dmabuf;
use smithay::wayland::dmabuf::{
    DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier,
};
use tracing::{info, warn};

use crate::state::Ri3;

#[derive(Debug)]
pub struct Dmabufs {
    state: DmabufState,
    global: Option<DmabufGlobal>,
}

impl Dmabufs {
    pub fn new() -> Self {
        Self {
            state: DmabufState::new(),
            global: None,
        }
    }
}

impl Ri3 {
    /// Offers `linux-dmabuf` with the formats the renderer imports.
    /// `device` is the GPU's render node, for clients to pick the same
    /// GPU; without it the global is the older version without feedback.
    pub fn offer_dmabuf(
        &mut self,
        device: Option<smithay::reexports::rustix::fs::Dev>,
        formats: Vec<Format>,
    ) {
        self.withdraw_dmabuf();
        if formats.is_empty() {
            warn!("dmabuf: the renderer imports no formats; GPU clients use shared memory");
            return;
        }
        let count = formats.len();
        let dh = self.display_handle.clone();
        let global = match device.map(|d| DmabufFeedbackBuilder::new(d, formats.clone()).build()) {
            Some(Ok(feedback)) => self
                .dmabufs
                .state
                .create_global_with_default_feedback::<Self>(&dh, &feedback),
            Some(Err(e)) => {
                warn!("dmabuf feedback: {e}; offering it without");
                self.dmabufs.state.create_global::<Self>(&dh, formats)
            }
            None => self.dmabufs.state.create_global::<Self>(&dh, formats),
        };
        self.dmabufs.global = Some(global);
        match device.and_then(|d| smithay::backend::drm::DrmNode::from_dev_id(d).ok()) {
            Some(node) => info!("dmabuf: {count} formats, main device {node}"),
            None => info!("dmabuf: {count} formats, no main device"),
        }
    }

    /// Takes `linux-dmabuf` away, when the GPU is gone.
    pub fn withdraw_dmabuf(&mut self) {
        if let Some(global) = self.dmabufs.global.take() {
            let dh = self.display_handle.clone();
            self.dmabufs.state.destroy_global::<Self>(&dh, global);
        }
    }
}

impl DmabufHandler for Ri3 {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabufs.state
    }

    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: Dmabuf,
        notifier: ImportNotifier,
    ) {
        if self.backend.import_dmabuf(&dmabuf) {
            // Fails only when the client is already gone.
            let _ = notifier.successful::<Self>();
        } else {
            notifier.failed();
        }
    }
}

delegate_dmabuf!(Ri3);
