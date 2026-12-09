//! Turning one output's layout into render elements.

use std::collections::HashMap;

use ri3_core::geometry::Rect;
use ri3_core::theme::Rgba;
use ri3_core::tree::{NodeId, OutputLayout, TitleBar, TitleState};
use smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement;
use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::element::{AsRenderElements, Kind};
use smithay::backend::renderer::{Color32F, ImportAll, ImportMem, Renderer};
use std::time::Duration;

use smithay::desktop::{Window, layer_map_for_output};
use smithay::output::Output;
use smithay::render_elements;
use smithay::utils::{Physical, Point, Scale};
use smithay::wayland::shell::wlr_layer::Layer;
use tracing::warn;

pub mod cursor;
pub mod text;

use crate::layers::{ABOVE_WINDOWS, BELOW_WINDOWS};
use crate::state::Ri3;

render_elements! {
    pub OutputElement<R> where R: ImportAll + ImportMem;
    Surface = WaylandSurfaceRenderElement<R>,
    Solid = SolidColorRenderElement,
    Memory = MemoryRenderBufferRenderElement<R>,
}

pub fn color(c: Rgba) -> Color32F {
    let [r, g, b, a] = c.to_f32();
    Color32F::new(r, g, b, a)
}

/// Solid-colour buffers for borders and title bars, kept between frames so
/// their ids stay the same and only real changes cause damage.
#[derive(Default)]
pub struct Decorations {
    buffers: HashMap<(NodeId, u8), SolidColorBuffer>,
    used: Vec<(NodeId, u8)>,
}

/// `rect` in an output's physical pixels at `scale`; edges are rounded,
/// so neighbouring rects meet without a gap.
pub fn physical(rect: Rect, scale: f64) -> Rect {
    let p = |v: i32| (f64::from(v) * scale).round() as i32;
    let (x, y) = (p(rect.x), p(rect.y));
    Rect::new(x, y, p(rect.right()) - x, p(rect.bottom()) - y)
}

impl Decorations {
    /// A solid rect; `rect` is in physical pixels.
    fn element(
        &mut self,
        key: (NodeId, u8),
        rect: Rect,
        c: Rgba,
    ) -> Option<SolidColorRenderElement> {
        if rect.width <= 0 || rect.height <= 0 {
            return None;
        }
        let buffer = self
            .buffers
            .entry(key)
            .or_insert_with(|| SolidColorBuffer::new((rect.width, rect.height), color(c)));
        buffer.update((rect.width, rect.height), color(c));
        self.used.push(key);
        Some(SolidColorRenderElement::from_buffer(
            buffer,
            (rect.x, rect.y),
            Scale::from(1.0),
            1.0,
            Kind::Unspecified,
        ))
    }

    /// Forgets buffers not used since the last call.
    fn prune(&mut self) {
        let used: std::collections::HashSet<_> = self.used.drain(..).collect();
        self.buffers.retain(|k, _| used.contains(k));
    }
}

/// The four border strips around `content` inside `rect`.
pub fn border_strips(rect: Rect, content: Rect) -> [Rect; 4] {
    [
        Rect::new(rect.x, rect.y, rect.width, content.y - rect.y),
        Rect::new(
            rect.x,
            content.bottom(),
            rect.width,
            rect.bottom() - content.bottom(),
        ),
        Rect::new(rect.x, content.y, content.x - rect.x, content.height),
        Rect::new(
            content.right(),
            content.y,
            rect.right() - content.right(),
            content.height,
        ),
    ]
}

impl Ri3 {
    /// Elements for one output, topmost first: overlay and top layers,
    /// windows with their borders, title bars, bottom and background
    /// layers. A fullscreen window hides the top layer.
    pub fn output_elements<R>(
        &mut self,
        renderer: &mut R,
        output: &Output,
        layout: &OutputLayout,
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        if self.lock.is_locked() {
            return self.lock_elements(renderer, output);
        }
        if let Some(elements) = self.selection_elements(renderer, output) {
            return elements;
        }
        let scale = output.current_scale().fractional_scale();
        let windows = self.theme.windows;
        let mut elements = Vec::new();
        let origin = self
            .space
            .output_geometry(output)
            .map(|g| g.loc)
            .unwrap_or_default();
        let fullscreen = layout.frames.iter().any(|f| f.fullscreen);
        let above: &[Layer] = if fullscreen {
            &[Layer::Overlay]
        } else {
            &ABOVE_WINDOWS
        };
        // X11 menus and tooltips, above everything.
        let overrides: Vec<_> = self
            .override_windows()
            .map(|(o, loc)| (o.clone(), loc - origin))
            .collect();
        for (o, loc) in overrides {
            elements.extend(
                AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(
                    &o,
                    renderer,
                    loc.to_physical_precise_round(scale),
                    Scale::from(scale),
                    1.0,
                )
                .into_iter()
                .map(OutputElement::Surface),
            );
        }
        let hidden = self.screenshots.hidden_layer();
        elements.extend(layer_elements(renderer, output, above, scale, hidden));
        let local = |r: Rect| Rect::new(r.x - origin.x, r.y - origin.y, r.width, r.height);

        // Frames are tiled first, then floating from bottom to top; draw
        // from the top down, each window above its own border.
        for frame in layout.frames.iter().rev() {
            let Some(window) = self.windows.get(&frame.window) else {
                continue;
            };
            let c = local(frame.content);
            let loc = Point::from((c.x, c.y)) - window.geometry().loc;
            elements.extend(window_elements(window, renderer, loc, scale));
            let border = if frame.focused {
                windows.focused_border
            } else {
                windows.unfocused_border
            };
            // A `normal` window's border starts below its title bar.
            let mut bordered = frame.rect;
            if let Some(title) = &frame.title {
                bordered.y += title.rect.height;
                bordered.height -= title.rect.height;
            }
            let (outer, inner) = (physical(local(bordered), scale), physical(c, scale));
            for (i, strip) in border_strips(outer, inner).into_iter().enumerate() {
                let side = u8::try_from(i).unwrap_or(0);
                if let Some(e) = self.decorations.element((frame.node, side), strip, border) {
                    elements.push(OutputElement::Solid(e));
                }
            }
            if let Some(title) = &frame.title
                && let Some(e) = self.title_element(renderer, title, &local, scale)
            {
                elements.push(e);
            }
        }
        // Tabbed and stacked title bars.
        for bar in &layout.title_bars {
            if let Some(e) = self.title_element(renderer, bar, &local, scale) {
                elements.push(e);
            }
        }
        self.titles.prune();
        elements.extend(layer_elements(
            renderer,
            output,
            &BELOW_WINDOWS,
            scale,
            hidden,
        ));
        self.decorations.prune();
        elements
    }

    /// A title bar in the colours of the theme (`spec/theme.md`).
    fn title_element<R>(
        &mut self,
        renderer: &mut R,
        bar: &TitleBar,
        local: &impl Fn(Rect) -> Rect,
        scale: f64,
    ) -> Option<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let windows = self.theme.windows;
        let (fg, bg) = match bar.state {
            TitleState::Focused => (windows.focused_title_text, windows.focused_title),
            TitleState::Active | TitleState::Inactive => (windows.title_text, windows.title),
        };
        let px = physical(local(bar.rect), scale);
        if px.width <= 0 || px.height <= 0 {
            return None;
        }
        // Drawn at the physical size, shown at the logical one, so the
        // text is sharp at any scale.
        let buffer = self.titles.buffer(bar.node, &bar.title, px, scale, fg, bg);
        let logical = smithay::utils::Size::from((
            (f64::from(px.width) / scale).round() as i32,
            (f64::from(px.height) / scale).round() as i32,
        ));
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            Point::<f64, Physical>::from((f64::from(px.x), f64::from(px.y))),
            &buffer,
            None,
            None,
            Some(logical),
            Kind::Unspecified,
        ) {
            Ok(e) => Some(OutputElement::Memory(e)),
            Err(e) => {
                warn!("title bar: {e:?}");
                None
            }
        }
    }

    /// Tells the clients shown on `output` that a frame was drawn, so they
    /// draw their next one.
    pub fn send_frames(&self, output: &Output, layout: &OutputLayout) {
        if self.lock.is_locked() {
            self.send_lock_frames(output);
            return;
        }
        let time = self.start_time.elapsed();
        let throttle = Some(Duration::ZERO);
        for frame in &layout.frames {
            if let Some(window) = self.windows.get(&frame.window) {
                window.send_frame(output, time, throttle, |_, _| Some(output.clone()));
            }
        }
        let mut map = layer_map_for_output(output);
        for layer in map.layers() {
            layer.send_frame(output, time, throttle, |_, _| Some(output.clone()));
        }
        map.cleanup();
    }
}

/// Layer surfaces on `layers` (given top down), topmost first, without
/// those of the namespace `hidden`.
fn layer_elements<R>(
    renderer: &mut R,
    output: &Output,
    layers: &[Layer],
    scale: f64,
    hidden: Option<&str>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + 'static,
{
    let map = layer_map_for_output(output);
    let mut out = Vec::new();
    for &layer in layers {
        for surface in map.layers_on(layer).rev() {
            if hidden == Some(surface.namespace()) {
                continue;
            }
            let Some(geo) = map.layer_geometry(surface) else {
                continue;
            };
            out.extend(
                AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(
                    surface,
                    renderer,
                    geo.loc.to_physical_precise_round(scale),
                    Scale::from(scale),
                    1.0,
                )
                .into_iter()
                .map(OutputElement::Surface),
            );
        }
    }
    out
}

fn window_elements<R>(
    window: &Window,
    renderer: &mut R,
    loc: Point<i32, smithay::utils::Logical>,
    scale: f64,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + 'static,
{
    AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(
        window,
        renderer,
        loc.to_physical_precise_round(scale),
        Scale::from(scale),
        1.0,
    )
    .into_iter()
    .map(OutputElement::Surface)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_rects_meet_without_gaps() {
        let s = 1.25;
        let a = physical(Rect::new(0, 0, 101, 10), s);
        let b = physical(Rect::new(101, 0, 101, 10), s);
        assert_eq!(a.right(), b.x);
        assert_eq!(
            physical(Rect::new(10, 20, 30, 40), 2.0),
            Rect::new(20, 40, 60, 80)
        );
    }

    #[test]
    fn border_strips_surround_the_content() {
        let strips = border_strips(Rect::new(0, 0, 100, 50), Rect::new(2, 2, 96, 46));
        assert_eq!(strips[0], Rect::new(0, 0, 100, 2));
        assert_eq!(strips[1], Rect::new(0, 48, 100, 2));
        assert_eq!(strips[2], Rect::new(0, 2, 2, 46));
        assert_eq!(strips[3], Rect::new(98, 2, 2, 46));
        let area: i32 = strips.iter().map(|r| r.width * r.height).sum();
        assert_eq!(area, 100 * 50 - 96 * 46);
    }
}
