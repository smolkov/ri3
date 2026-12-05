//! Colours. See `spec/theme.md`. Only the built-in `ri3-dark` theme exists
//! so far; everything that draws takes its colours from a [`Theme`].

/// A colour as red, green, blue and alpha, each 0–255.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    /// From `0xRRGGBB`, fully opaque.
    pub const fn hex(rgb: u32) -> Self {
        Self((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
    }

    /// Each channel as 0.0–1.0, for renderers.
    pub fn to_f32(self) -> [f32; 4] {
        [self.0, self.1, self.2, self.3].map(|c| f32::from(c) / 255.0)
    }
}

/// The eight palette roles of `spec/theme.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub background: Rgba,
    pub surface: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub urgent: Rgba,
    pub warning: Rgba,
    pub success: Rgba,
}

impl Theme {
    /// The default theme.
    pub const RI3_DARK: Self = Self {
        background: Rgba::hex(0x1c1f24),
        surface: Rgba::hex(0x2a2e35),
        text: Rgba::hex(0xd8dee9),
        text_muted: Rgba::hex(0x8a919c),
        accent: Rgba::hex(0x5e9ee6),
        urgent: Rgba::hex(0xe06c75),
        warning: Rgba::hex(0xe5c07b),
        success: Rgba::hex(0x98c379),
    };

    pub const fn focused_border(&self) -> Rgba {
        self.accent
    }

    pub const fn unfocused_border(&self) -> Rgba {
        self.surface
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::RI3_DARK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_float() {
        assert_eq!(Rgba::hex(0x5e9ee6), Rgba(0x5e, 0x9e, 0xe6, 255));
        assert_eq!(Rgba(255, 0, 51, 255).to_f32(), [1.0, 0.0, 0.2, 1.0]);
    }
}
