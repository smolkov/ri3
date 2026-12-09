//! Border styles and where floating windows go: `[windows]`, `[floating]`
//! and the placement a window rule decides. See RFC 0015 and
//! `spec/window-management.md`, "Borders" and "Floating windows".

use serde::Serialize;

use crate::geometry::Rect;

/// Largest border width, in pixels, for the theme and `border pixel <n>`.
pub const MAX_BORDER_WIDTH: i32 = 20;

/// How a window is decorated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BorderStyle {
    /// A title bar above the window and a border on the other sides.
    Normal,
    /// A border on all four sides.
    #[default]
    Pixel,
    /// Nothing.
    None,
}

impl BorderStyle {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Pixel, Self::None];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == s)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Pixel => "pixel",
            Self::None => "none",
        }
    }

    /// The style `border toggle` goes to.
    pub const fn next(self) -> Self {
        match self {
            Self::Normal => Self::Pixel,
            Self::Pixel => Self::None,
            Self::None => Self::Normal,
        }
    }
}

/// `[windows] hide-edge-borders`: which borders of tiled windows are left
/// out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HideEdgeBorders {
    #[default]
    None,
    /// No border on the only tiled window of a workspace.
    Smart,
    /// No border where a window touches the edge of the usable area.
    Both,
}

impl HideEdgeBorders {
    pub const ALL: [Self; 3] = [Self::None, Self::Smart, Self::Both];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == s)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Smart => "smart",
            Self::Both => "both",
        }
    }
}

/// `[windows] mouse-warping` (RFC 0017): whether the pointer follows the
/// focus to another output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseWarping {
    #[default]
    Output,
    None,
}

impl MouseWarping {
    pub const ALL: [Self; 2] = [Self::Output, Self::None];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == s)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::None => "none",
        }
    }

    /// Where the pointer goes after a command: the middle of `target`
    /// (the focused window, or the usable area of an empty workspace),
    /// when the focus moved to another output and the pointer is not in
    /// `target` already. `None`: it stays.
    pub fn warp(self, moved_output: bool, target: Rect, pointer: (f64, f64)) -> Option<(f64, f64)> {
        if self == Self::None || !moved_output || target.width <= 0 || target.height <= 0 {
            return None;
        }
        let (x, y) = pointer;
        let inside = x >= f64::from(target.x)
            && x < f64::from(target.right())
            && y >= f64::from(target.y)
            && y < f64::from(target.bottom());
        if inside {
            return None;
        }
        let (cx, cy) = target.center();
        Some((f64::from(cx), f64::from(cy)))
    }
}

/// A window's own border, set by the `border` command or a rule; it wins
/// over `[windows]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Border {
    pub style: BorderStyle,
    /// `border pixel <n>`: a width for this window only.
    pub width: Option<i32>,
}

/// What the `border` command does to the focused window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorderCommand {
    Set(BorderStyle),
    /// `border pixel <n>`.
    Pixel(i32),
    /// `normal` → `pixel` → `none` → `normal`.
    Toggle,
}

/// A length in pixels, or a percentage of the output's usable area.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Length {
    Px(i32),
    Percent(u8),
}

impl Length {
    /// Parses `"60%"`; integers are read by the config as [`Length::Px`].
    pub fn parse_percent(s: &str) -> Option<Self> {
        let n: u8 = s.trim().strip_suffix('%')?.trim().parse().ok()?;
        (n <= 100).then_some(Self::Percent(n))
    }

    /// The length in pixels, `of` being 100 %.
    pub fn resolve(self, of: i32) -> i32 {
        match self {
            Self::Px(px) => px,
            Self::Percent(p) => of.saturating_mul(i32::from(p)) / 100,
        }
    }
}

/// Width and height.
pub type Size2 = [Length; 2];

/// Where a floating window opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum Position {
    /// Centred on its parent window when it has one on the same output,
    /// else on the output.
    #[default]
    Center,
    /// `[x, y]`: pixels from the usable area's top left corner, or a
    /// percentage of the free room: `0%` at the left or top edge, `100%`
    /// at the right or bottom edge.
    At(Size2),
}

/// `[floating]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatingOptions {
    /// The first size of a window that floats; `None`: its own size, or
    /// its tiled size.
    pub size: Option<Size2>,
    pub min_size: Size2,
    pub max_size: Size2,
    /// Dialogs and fixed-size windows float.
    pub dialogs: bool,
    /// The border style of a window that floats because it is a dialog.
    pub dialog_border: BorderStyle,
}

impl Default for FloatingOptions {
    fn default() -> Self {
        Self {
            size: None,
            min_size: [Length::Px(100), Length::Px(100)],
            max_size: [Length::Percent(100), Length::Percent(100)],
            dialogs: true,
            dialog_border: BorderStyle::None,
        }
    }
}

impl FloatingOptions {
    /// The border dialogs get, when `dialogs` makes them float.
    pub const fn dialogs(&self) -> Option<BorderStyle> {
        if self.dialogs {
            Some(self.dialog_border)
        } else {
            None
        }
    }

    /// `size` (or `base`) for a window on an output whose usable area is
    /// `area`, clamped to `min-size` and `max-size`; at least 1 pixel.
    pub fn clamp(&self, size: Option<Size2>, base: (i32, i32), area: Rect) -> (i32, i32) {
        let (w, h) = size.or(self.size).map_or(base, |[w, h]| {
            (w.resolve(area.width), h.resolve(area.height))
        });
        let one = |v: i32, min: Length, max: Length, of: i32| {
            let max = max.resolve(of).max(1);
            let min = min.resolve(of).clamp(1, max);
            v.clamp(min, max)
        };
        (
            one(w, self.min_size[0], self.max_size[0], area.width),
            one(h, self.min_size[1], self.max_size[1], area.height),
        )
    }
}

/// Spaces the decoration of a window takes on each side: left, top,
/// right, bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Insets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Insets {
    /// `rect` without the insets; never negative.
    pub fn inside(self, rect: Rect) -> Rect {
        Rect::new(
            rect.x + self.left,
            rect.y + self.top,
            (rect.width - self.left - self.right).max(0),
            (rect.height - self.top - self.bottom).max(0),
        )
    }

    /// The rectangle `content` needs with the insets around it.
    pub const fn around(self, content: Rect) -> Rect {
        Rect::new(
            content.x - self.left,
            content.y - self.top,
            content.width + self.left + self.right,
            content.height + self.top + self.bottom,
        )
    }
}

/// Where a floating window goes in `area` with size `outer`: see
/// [`Position`]. `parent` is the rectangle of its parent window.
pub fn place(outer: (i32, i32), position: Position, area: Rect, parent: Option<Rect>) -> Rect {
    let (w, h) = outer;
    let r = match position {
        Position::Center => Rect::new(0, 0, w, h).centered_in(&parent.unwrap_or(area)),
        Position::At([x, y]) => {
            let at = |l: Length, free: i32| match l {
                Length::Px(px) => px,
                Length::Percent(_) => l.resolve(free.max(0)),
            };
            Rect::new(
                area.x + at(x, area.width - w),
                area.y + at(y, area.height - h),
                w,
                h,
            )
        }
    };
    // Kept inside the area where it fits.
    let fit = |pos: i32, len: i32, start: i32, room: i32| {
        if len >= room {
            start
        } else {
            pos.clamp(start, start + room - len)
        }
    };
    Rect::new(
        fit(r.x, w, area.x, area.width),
        fit(r.y, h, area.y, area.height),
        w,
        h,
    )
}

/// How a new window opens: what the rules decided. The default opens it
/// tiled on the focused workspace, as a plain `add_window` does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub floating: bool,
    /// Size while floating; see [`FloatingOptions::clamp`].
    pub size: Option<Size2>,
    pub position: Position,
    pub border: Option<BorderStyle>,
    /// Opens on this workspace without switching to it, unless `focus`.
    pub workspace: Option<u8>,
    /// Takes the focus even on another workspace, which is then shown.
    pub focus: bool,
    /// The window's parent window, to centre a floating window on.
    pub parent: Option<super::WindowId>,
    /// The window's own size, when it has a fixed one.
    pub preferred: Option<(i32, i32)>,
    /// The smallest size the window can take; a floating window gets at
    /// least this, even over `max-size`.
    pub min_size: Option<(i32, i32)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0, 30, 1000, 500);

    #[test]
    fn styles_and_edges_parse_by_name() {
        for s in BorderStyle::ALL {
            assert_eq!(BorderStyle::parse(s.name()), Some(s));
        }
        assert_eq!(BorderStyle::parse("thick"), None);
        assert_eq!(BorderStyle::Normal.next(), BorderStyle::Pixel);
        assert_eq!(BorderStyle::None.next(), BorderStyle::Normal);
        assert_eq!(
            HideEdgeBorders::parse("smart"),
            Some(HideEdgeBorders::Smart)
        );
        assert_eq!(HideEdgeBorders::parse("vertical"), None);
    }

    #[test]
    fn the_pointer_warps_only_to_another_output() {
        assert_eq!(MouseWarping::parse("output"), Some(MouseWarping::Output));
        assert_eq!(MouseWarping::parse("container"), None);
        let target = Rect::new(1920, 0, 1000, 600);
        let w = MouseWarping::Output;
        assert_eq!(w.warp(true, target, (10.0, 10.0)), Some((2420.0, 300.0)));
        assert_eq!(w.warp(false, target, (10.0, 10.0)), None, "same output");
        assert_eq!(w.warp(true, target, (1920.0, 0.0)), None, "already inside");
        assert_eq!(
            w.warp(true, target, (2920.0, 10.0)),
            Some((2420.0, 300.0)),
            "the right edge is outside"
        );
        assert_eq!(MouseWarping::None.warp(true, target, (10.0, 10.0)), None);
        assert_eq!(w.warp(true, Rect::new(0, 0, 0, 0), (10.0, 10.0)), None);
    }

    #[test]
    fn lengths_resolve_against_the_area() {
        assert_eq!(Length::parse_percent("60%"), Some(Length::Percent(60)));
        assert_eq!(Length::parse_percent("101%"), None);
        assert_eq!(Length::parse_percent("60"), None);
        assert_eq!(Length::Percent(60).resolve(1000), 600);
        assert_eq!(Length::Px(42).resolve(1000), 42);
    }

    #[test]
    fn floating_sizes_are_clamped() {
        let f = FloatingOptions::default();
        assert_eq!(f.clamp(None, (300, 200), AREA), (300, 200));
        assert_eq!(f.clamp(None, (10, 2000), AREA), (100, 500));
        let f = FloatingOptions {
            size: Some([Length::Percent(50), Length::Percent(50)]),
            max_size: [Length::Px(400), Length::Percent(100)],
            ..f
        };
        assert_eq!(f.clamp(None, (1, 1), AREA), (400, 250));
        let rule = Some([Length::Px(200), Length::Px(100)]);
        assert_eq!(f.clamp(rule, (1, 1), AREA), (200, 100));
        // A minimum over the maximum gives the maximum.
        let f = FloatingOptions {
            min_size: [Length::Px(900), Length::Px(900)],
            max_size: [Length::Px(800), Length::Px(800)],
            ..f
        };
        assert_eq!(f.clamp(None, (1, 1), AREA), (800, 800));
    }

    #[test]
    fn floating_windows_are_placed_inside_the_area() {
        let c = place((200, 100), Position::Center, AREA, None);
        assert_eq!(c, Rect::new(400, 230, 200, 100));
        let parent = Rect::new(0, 30, 400, 200);
        let c = place((200, 100), Position::Center, AREA, Some(parent));
        assert_eq!(c, Rect::new(100, 80, 200, 100));
        let corner = Position::At([Length::Percent(100), Length::Percent(100)]);
        assert_eq!(
            place((200, 100), corner, AREA, None),
            Rect::new(800, 430, 200, 100)
        );
        let off = Position::At([Length::Px(950), Length::Px(-50)]);
        assert_eq!(
            place((200, 100), off, AREA, None),
            Rect::new(800, 30, 200, 100),
            "pulled back inside"
        );
        let big = place((2000, 100), Position::Center, AREA, None);
        assert_eq!(big.x, 0, "too wide: at the left edge");
    }

    #[test]
    fn insets_shrink_and_grow() {
        let i = Insets {
            left: 2,
            top: 20,
            right: 2,
            bottom: 2,
        };
        let r = Rect::new(10, 10, 100, 100);
        assert_eq!(i.inside(r), Rect::new(12, 30, 96, 78));
        assert_eq!(i.around(i.inside(r)), r);
    }
}
