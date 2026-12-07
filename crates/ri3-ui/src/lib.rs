//! What ri3's built-in UIs share: the iced theme made from the ri3
//! palette, colours, fonts, keys and the filtered list. See `spec/theme.md` and
//! `spec/architecture.md#ui-toolkit`.

pub mod history;
pub mod key;
pub mod list;
pub mod list_view;
pub mod text;

pub use key::Key;

use iced::font::Family;
use ri3_core::theme::{Rgba, Theme};

/// An iced colour from a palette colour.
pub fn color(c: Rgba) -> iced::Color {
    let [r, g, b, a] = c.to_f32();
    iced::Color { r, g, b, a }
}

/// The iced theme for `theme`: `accent` is iced's primary colour and
/// `urgent` its danger colour.
pub fn iced_theme(theme: &Theme) -> iced::Theme {
    iced::Theme::custom(
        "ri3",
        iced::theme::Palette {
            background: color(theme.background),
            text: color(theme.text),
            primary: color(theme.accent),
            success: color(theme.success),
            warning: color(theme.warning),
            danger: color(theme.urgent),
        },
    )
}

/// The iced font for a family name. `sans`, `serif` and `monospace` are
/// the system's default fonts of that kind.
pub fn font(family: &str) -> iced::Font {
    let family = match family {
        "sans" | "sans-serif" => Family::SansSerif,
        "serif" => Family::Serif,
        "monospace" | "mono" => Family::Monospace,
        // iced keeps the name for the whole program; fonts change only on
        // reload, so this leaks a few bytes each time at most.
        name => Family::Name(Box::leak(name.to_owned().into_boxed_str())),
    };
    iced::Font {
        family,
        ..iced::Font::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_maps_to_iced_roles() {
        let t = Theme::default();
        let p = iced_theme(&t).palette();
        assert_eq!(p.primary, color(t.accent));
        assert_eq!(p.danger, color(t.urgent));
        assert_eq!(p.background, color(t.background));
    }

    #[test]
    fn generic_and_named_families() {
        assert_eq!(font("sans").family, Family::SansSerif);
        assert_eq!(font("monospace").family, Family::Monospace);
        assert_eq!(font("Inter").family, Family::Name("Inter"));
    }
}
