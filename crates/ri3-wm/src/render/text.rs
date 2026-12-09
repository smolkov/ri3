//! Title bar text, drawn with `cosmic-text` into memory buffers that the
//! renderer uploads. Each title bar keeps its buffer until its title,
//! size or colours change.

use std::collections::HashMap;

use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Wrap,
};
use ri3_core::geometry::Rect;
use ri3_core::theme::Rgba;
use ri3_core::tree::NodeId;
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::utils::Transform;

/// Space left of the title, in pixels.
const PADDING: i32 = 6;

/// What a title bar's pixels depend on.
#[derive(Clone, PartialEq, Eq)]
struct Key {
    title: String,
    width: i32,
    height: i32,
    fg: Rgba,
    bg: Rgba,
}

/// Fonts are loaded on first use, as that takes a moment.
#[derive(Default)]
pub struct TitleText {
    fonts: Option<(FontSystem, SwashCache)>,
    buffers: HashMap<NodeId, (Key, MemoryRenderBuffer)>,
    used: Vec<NodeId>,
}

impl TitleText {
    /// The buffer for title bar `node`, drawn again only if needed.
    /// `rect` is in physical pixels at `scale`.
    pub fn buffer(
        &mut self,
        node: NodeId,
        title: &str,
        rect: Rect,
        scale: f64,
        fg: Rgba,
        bg: Rgba,
    ) -> MemoryRenderBuffer {
        self.used.push(node);
        let key = Key {
            title: title.to_owned(),
            width: rect.width,
            height: rect.height,
            fg,
            bg,
        };
        if let Some((k, b)) = self.buffers.get(&node)
            && *k == key
        {
            return b.clone();
        }
        let (fonts, cache) = self
            .fonts
            .get_or_insert_with(|| (FontSystem::new(), SwashCache::new()));
        let padding = (f64::from(PADDING) * scale).round() as i32;
        let pixels = rasterize(
            fonts,
            cache,
            title,
            rect.width,
            rect.height,
            padding,
            fg,
            bg,
        );
        let buffer = MemoryRenderBuffer::from_slice(
            &pixels,
            Fourcc::Argb8888,
            (rect.width, rect.height),
            1,
            Transform::Normal,
            None,
        );
        self.buffers.insert(node, (key, buffer.clone()));
        buffer
    }

    /// A picture of `text`, `size` pixels large.
    pub fn label(
        &mut self,
        text: &str,
        size: (i32, i32),
        padding: i32,
        fg: Rgba,
        bg: Rgba,
    ) -> MemoryRenderBuffer {
        let (fonts, cache) = self
            .fonts
            .get_or_insert_with(|| (FontSystem::new(), SwashCache::new()));
        let pixels = rasterize(fonts, cache, text, size.0, size.1, padding, fg, bg);
        MemoryRenderBuffer::from_slice(&pixels, Fourcc::Argb8888, size, 1, Transform::Normal, None)
    }

    /// Forgets buffers of title bars not drawn since the last call.
    pub fn prune(&mut self) {
        let used: std::collections::HashSet<_> = self.used.drain(..).collect();
        self.buffers.retain(|k, _| used.contains(k));
    }
}

#[allow(clippy::too_many_arguments)]
/// `text` on `bg`, vertically centred and cut with "…" when too long, as
/// ARGB8888 pixels (little endian: blue, green, red, alpha).
pub fn rasterize(
    fonts: &mut FontSystem,
    cache: &mut SwashCache,
    text: &str,
    width: i32,
    height: i32,
    padding: i32,
    fg: Rgba,
    bg: Rgba,
) -> Vec<u8> {
    let (w, h) = (width.max(0), height.max(0));
    let mut pixels: Vec<u8> = std::iter::repeat_n([bg.2, bg.1, bg.0, bg.3], (w * h) as usize)
        .flatten()
        .collect();
    if text.is_empty() || w <= 2 * padding || h == 0 {
        return pixels;
    }
    #[allow(clippy::cast_precision_loss)]
    let font_size = (h as f32 * 0.6).max(1.0);
    let line_height = font_size * 1.2;
    let mut buffer = Buffer::new(fonts, Metrics::new(font_size, line_height));
    let mut b = buffer.borrow_with(fonts);
    #[allow(clippy::cast_precision_loss)]
    b.set_size(Some((w - 2 * padding) as f32), Some(line_height));
    b.set_wrap(Wrap::None);
    b.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
    b.set_text(
        text,
        &Attrs::new().family(Family::SansSerif),
        Shaping::Advanced,
        None,
    );
    b.shape_until_scroll(true);
    #[allow(clippy::cast_possible_truncation)]
    let top = ((h as f32 - line_height) / 2.0).round() as i32;
    let color = Color::rgba(fg.0, fg.1, fg.2, fg.3);
    b.draw(cache, color, |x, y, gw, gh, c| {
        let alpha = u32::from(c.a());
        if alpha == 0 {
            return;
        }
        for dy in 0..gh as i32 {
            for dx in 0..gw as i32 {
                let (px, py) = (x + dx + padding, y + dy + top);
                if px < 0 || py < 0 || px >= w - padding || py >= h {
                    continue;
                }
                let i = ((py * w + px) * 4) as usize;
                let src = [c.b(), c.g(), c.r()];
                for (ch, s) in src.into_iter().enumerate() {
                    let d = u32::from(pixels[i + ch]);
                    let v = (u32::from(s) * alpha + d * (255 - alpha)) / 255;
                    pixels[i + ch] = u8::try_from(v).unwrap_or(255);
                }
            }
        }
    });
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    const BG: Rgba = Rgba(10, 20, 30, 255);
    const FG: Rgba = Rgba(250, 250, 250, 255);

    fn changed(pixels: &[u8]) -> usize {
        pixels
            .chunks_exact(4)
            .filter(|p| *p != [BG.2, BG.1, BG.0, BG.3])
            .count()
    }

    #[test]
    fn title_draws_text_inside_the_padding() {
        let mut fonts = FontSystem::new();
        let mut cache = SwashCache::new();
        let empty = rasterize(&mut fonts, &mut cache, "", 200, 20, PADDING, FG, BG);
        assert_eq!(empty.len(), 200 * 20 * 4);
        assert_eq!(changed(&empty), 0);
        let long = "a very long window title that cannot fit ".repeat(10);
        let pixels = rasterize(&mut fonts, &mut cache, &long, 200, 20, PADDING, FG, BG);
        if fonts.db().faces().next().is_none() {
            return; // No fonts installed: nothing to draw with.
        }
        assert!(changed(&pixels) > 50, "text is drawn");
        // Nothing in the padding columns on either side.
        for y in 0..20 {
            for x in (0..PADDING).chain(200 - PADDING..200) {
                let i = ((y * 200 + x) * 4) as usize;
                assert_eq!(pixels[i..i + 4], [BG.2, BG.1, BG.0, BG.3], "x {x} y {y}");
            }
        }
    }
}
