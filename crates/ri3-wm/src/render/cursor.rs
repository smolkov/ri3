//! The pointer cursor. From a TTY nothing else draws it; a nested ri3
//! uses the cursor of the session it runs in.

use std::time::Duration;

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::memory::{
    MemoryRenderBuffer, MemoryRenderBufferRenderElement,
};
use smithay::backend::renderer::element::surface::render_elements_from_surface_tree;
use smithay::backend::renderer::{ImportAll, ImportMem, Renderer};
use smithay::desktop::utils::send_frames_surface_tree;
use smithay::input::pointer::{CursorImageStatus, CursorImageSurfaceData};
use smithay::output::Output;
use smithay::utils::{Logical, Physical, Point, Transform};
use smithay::wayland::compositor::with_states;
use tracing::warn;

use super::OutputElement;

/// The built-in arrow: `X` outline, `.` fill, space transparent. The
/// hotspot is the top-left pixel.
const ARROW: [&str; 19] = [
    "X",
    "XX",
    "X.X",
    "X..X",
    "X...X",
    "X....X",
    "X.....X",
    "X......X",
    "X.......X",
    "X........X",
    "X.........X",
    "X......XXXXX",
    "X...X..X",
    "X..XX..X",
    "X.X  X..X",
    "XX   X..X",
    "X     X..X",
    "      X..X",
    "       XX",
];

/// What the cursor looks like now, and the arrow drawn when a client
/// does not set its own.
pub struct Cursor {
    pub status: CursorImageStatus,
    arrow: MemoryRenderBuffer,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            status: CursorImageStatus::default_named(),
            arrow: arrow_buffer(),
        }
    }
}

/// The arrow as ARGB8888 pixels (B, G, R, A in memory).
fn arrow_pixels() -> (Vec<u8>, i32, i32) {
    let width = ARROW.iter().map(|r| r.len()).max().unwrap_or(0);
    let height = ARROW.len();
    let mut pixels = vec![0u8; width * height * 4];
    for (y, row) in ARROW.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            let v = match c {
                b'X' => 0,
                b'.' => 255,
                _ => continue,
            };
            let i = (y * width + x) * 4;
            pixels[i..i + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    let w = i32::try_from(width).unwrap_or(0);
    let h = i32::try_from(height).unwrap_or(0);
    (pixels, w, h)
}

fn arrow_buffer() -> MemoryRenderBuffer {
    let (pixels, w, h) = arrow_pixels();
    MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    )
}

impl Cursor {
    /// Elements for the cursor at `pos`, relative to the output it is on,
    /// at the output's `scale`.
    pub fn elements<R>(
        &self,
        renderer: &mut R,
        pos: Point<f64, Logical>,
        scale: f64,
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let pos = pos.to_i32_round::<i32>();
        match &self.status {
            CursorImageStatus::Hidden => Vec::new(),
            CursorImageStatus::Surface(surface) => {
                let hotspot = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .and_then(|d| d.lock().ok().map(|a| a.hotspot))
                        .unwrap_or_default()
                });
                render_elements_from_surface_tree(
                    renderer,
                    surface,
                    (pos - hotspot).to_physical_precise_round(scale),
                    scale,
                    1.0,
                    Kind::Cursor,
                )
            }
            CursorImageStatus::Named(_) => {
                let at: Point<f64, Physical> = pos.to_f64().to_physical(scale);
                match MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    at,
                    &self.arrow,
                    None,
                    None,
                    None,
                    Kind::Cursor,
                ) {
                    Ok(e) => vec![OutputElement::Memory(e)],
                    Err(e) => {
                        warn!("cursor: {e:?}");
                        Vec::new()
                    }
                }
            }
        }
    }

    /// Frame callbacks for a client's cursor surface.
    pub fn send_frame(&self, output: &Output, time: Duration) {
        if let CursorImageStatus::Surface(surface) = &self.status {
            send_frames_surface_tree(surface, output, time, Some(Duration::ZERO), |_, _| {
                Some(output.clone())
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_has_an_outline_a_fill_and_a_transparent_corner() {
        let (pixels, w, h) = arrow_pixels();
        assert_eq!((w, h), (12, 19));
        let at = |x: i32, y: i32| {
            let i = usize::try_from((y * w + x) * 4).unwrap();
            pixels[i..i + 4].to_vec()
        };
        assert_eq!(at(0, 0), [0, 0, 0, 255]);
        assert_eq!(at(1, 2), [255, 255, 255, 255]);
        assert_eq!(at(11, 0), [0, 0, 0, 0]);
    }
}
