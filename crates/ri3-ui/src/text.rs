//! Measuring text with iced's own font system, to cut it to a width.

use std::borrow::Cow;

use iced::advanced::graphics::text::cosmic_text::{Buffer, Metrics, Shaping};
use iced::advanced::graphics::text::{font_system, to_attributes};
use iced::font::Family;

const ELLIPSIS: char = '…';

/// The width of `text` in one line, in pixels.
pub fn width(text: &str, font: iced::Font, size: f32) -> f32 {
    let Ok(mut fonts) = font_system().write() else {
        return 0.0;
    };
    let raw = fonts.raw();
    let mut buffer = Buffer::new(raw, Metrics::new(size, size * 1.3));
    buffer.set_size(raw, None, None);
    buffer.set_text(raw, text, &to_attributes(font), Shaping::Advanced, None);
    buffer.shape_until_scroll(raw, false);
    buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
}

/// `text` cut so it fits in `max` pixels, ending in "…" when cut.
pub fn ellipsize(text: &str, font: iced::Font, size: f32, max: f32) -> Cow<'_, str> {
    if width(text, font, size) <= max {
        return Cow::Borrowed(text);
    }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
    let fits = |n: usize| {
        let cut = format!("{}{ELLIPSIS}", &text[..ends[n]]);
        (width(&cut, font, size) <= max).then_some(cut)
    };
    // The longest prefix that fits, by binary search.
    let (mut lo, mut hi) = (0, ends.len());
    let mut best = None;
    while lo < hi {
        let mid = (lo + hi) / 2;
        match fits(mid) {
            Some(cut) => {
                best = Some(cut);
                lo = mid + 1;
            }
            None => hi = mid,
        }
    }
    Cow::Owned(best.unwrap_or_else(|| {
        if width(&ELLIPSIS.to_string(), font, size) <= max {
            ELLIPSIS.to_string()
        } else {
            String::new()
        }
    }))
}

/// Whether a font family is installed. The generic families always are.
pub fn installed(font: iced::Font) -> bool {
    let Family::Name(name) = font.family else {
        return true;
    };
    let Ok(mut fonts) = font_system().write() else {
        return true;
    };
    fonts
        .raw()
        .db()
        .faces()
        .any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_stays_and_long_text_is_cut() {
        let font = iced::Font::DEFAULT;
        let size = 13.0;
        if width("abc", font, size) == 0.0 {
            // No fonts on this machine: nothing to measure.
            return;
        }
        assert_eq!(ellipsize("abc", font, size, 1000.0), "abc");
        let long = "a long window title that cannot fit in a small space";
        let max = width(long, font, size) / 2.0;
        let cut = ellipsize(long, font, size, max);
        assert!(cut.ends_with('…'), "{cut}");
        assert!(width(&cut, font, size) <= max);
        assert!(cut.len() > 5);
        assert_eq!(ellipsize(long, font, size, 0.5), "");
    }

    #[test]
    fn generic_families_are_installed() {
        assert!(installed(iced::Font::MONOSPACE));
        assert!(!installed(crate::font("No Such Font 4b7e")));
    }
}
