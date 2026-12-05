//! Turning one output's layout into render elements.

use std::collections::HashMap;

use ri3_core::geometry::Rect;
use ri3_core::theme::{Rgba, Theme};
use ri3_core::tree::{NodeId, OutputLayout, TitleState};
use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::element::{AsRenderElements, Kind};
use smithay::backend::renderer::{Color32F, ImportAll, ImportMem, Renderer};
use smithay::desktop::Window;
use smithay::render_elements;
use smithay::utils::{Point, Scale};

use crate::state::Ri3;

render_elements! {
    pub OutputElement<R> where R: ImportAll + ImportMem;
    Surface = WaylandSurfaceRenderElement<R>,
    Solid = SolidColorRenderElement,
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

impl Decorations {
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
fn border_strips(rect: Rect, content: Rect) -> [Rect; 4] {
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
    /// Elements for one output, topmost first. `origin` is the output's
    /// position, as elements are drawn relative to it.
    pub fn output_elements<R>(
        &mut self,
        renderer: &mut R,
        layout: &OutputLayout,
        origin: Point<i32, smithay::utils::Logical>,
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + 'static,
    {
        let theme = Theme::default();
        let mut elements = Vec::new();
        let local = |r: Rect| Rect::new(r.x - origin.x, r.y - origin.y, r.width, r.height);

        // Frames are tiled first, then floating from bottom to top; draw
        // from the top down, each window above its own border.
        for frame in layout.frames.iter().rev() {
            let Some(window) = self.windows.get(&frame.window) else {
                continue;
            };
            let c = local(frame.content);
            let loc = Point::from((c.x, c.y)) - window.geometry().loc;
            elements.extend(window_elements(window, renderer, loc));
            let border = if frame.focused {
                theme.focused_border()
            } else {
                theme.unfocused_border()
            };
            for (i, strip) in border_strips(local(frame.rect), c).into_iter().enumerate() {
                let side = u8::try_from(i).unwrap_or(0);
                if let Some(e) = self.decorations.element((frame.node, side), strip, border) {
                    elements.push(OutputElement::Solid(e));
                }
            }
        }
        for bar in &layout.title_bars {
            let fill = match bar.state {
                TitleState::Focused => theme.accent,
                TitleState::Active => theme.surface,
                TitleState::Inactive => theme.background,
            };
            if let Some(e) = self
                .decorations
                .element((bar.node, 4), local(bar.rect), fill)
            {
                elements.push(OutputElement::Solid(e));
            }
        }
        self.decorations.prune();
        elements
    }
}

fn window_elements<R>(
    window: &Window,
    renderer: &mut R,
    loc: Point<i32, smithay::utils::Logical>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + 'static,
{
    AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(
        window,
        renderer,
        loc.to_physical(1),
        Scale::from(1.0),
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
