//! Rectangles and directions.

use std::fmt;
use std::str::FromStr;

use serde::Serialize;

/// A rectangle in logical pixels. `x` and `y` are the top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(&self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.height
    }

    pub const fn center(&self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    /// The rectangle with `n` pixels taken off every side. Never negative.
    pub fn shrink(&self, n: i32) -> Self {
        let n = n.max(0).min(self.width / 2).min(self.height / 2);
        Self::new(
            self.x + n,
            self.y + n,
            self.width - 2 * n,
            self.height - 2 * n,
        )
    }

    /// The overlap of both, if it is not empty.
    pub fn intersect(&self, other: Rect) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        (right > x && bottom > y).then(|| Self::new(x, y, right - x, bottom - y))
    }

    /// Moved by `dx`, `dy`.
    pub const fn translate(&self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    /// Centered on `outer`, keeping its size.
    pub const fn centered_in(&self, outer: &Rect) -> Self {
        Self::new(
            outer.x + (outer.width - self.width) / 2,
            outer.y + (outer.height - self.height) / 2,
            self.width,
            self.height,
        )
    }
}

/// The two axes a split can lay its children out on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// A direction on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub const fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Up | Self::Down => Axis::Vertical,
        }
    }

    /// Right and down are forward: toward higher coordinates and later children.
    pub const fn is_forward(self) -> bool {
        matches!(self, Self::Right | Self::Down)
    }

    pub const fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }

    /// How far `to` lies beyond `from`'s edge in this direction, if it lies
    /// fully on that side.
    pub fn gap(self, from: &Rect, to: &Rect) -> Option<i32> {
        let gap = match self {
            Self::Left => from.x - to.right(),
            Self::Right => to.x - from.right(),
            Self::Up => from.y - to.bottom(),
            Self::Down => to.y - from.bottom(),
        };
        (gap >= 0).then_some(gap)
    }

    /// Whether `a` and `b` overlap on the axis across this direction.
    pub fn overlaps_across(self, a: &Rect, b: &Rect) -> bool {
        match self.axis() {
            Axis::Horizontal => a.y < b.bottom() && b.y < a.bottom(),
            Axis::Vertical => a.x < b.right() && b.x < a.right(),
        }
    }

    /// Distance between the centers of `a` and `b` across this direction.
    pub fn distance_across(self, a: &Rect, b: &Rect) -> i32 {
        let (ax, ay) = a.center();
        let (bx, by) = b.center();
        match self.axis() {
            Axis::Horizontal => (ay - by).abs(),
            Axis::Vertical => (ax - bx).abs(),
        }
    }
}

impl FromStr for Direction {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        match s {
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            "up" => Ok(Self::Up),
            "down" => Ok(Self::Down),
            _ => Err(()),
        }
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_never_goes_negative() {
        assert_eq!(Rect::new(0, 0, 10, 10).shrink(2), Rect::new(2, 2, 6, 6));
        assert_eq!(Rect::new(0, 0, 3, 10).shrink(5), Rect::new(1, 1, 1, 8));
    }

    #[test]
    fn gap_only_for_rects_fully_beyond_the_edge() {
        let a = Rect::new(100, 0, 100, 100);
        assert_eq!(Direction::Left.gap(&a, &Rect::new(0, 0, 100, 100)), Some(0));
        assert_eq!(Direction::Left.gap(&a, &Rect::new(50, 0, 100, 100)), None);
        assert_eq!(
            Direction::Right.gap(&a, &Rect::new(250, 0, 10, 10)),
            Some(50)
        );
        assert_eq!(Direction::Down.gap(&a, &Rect::new(0, 100, 10, 10)), Some(0));
    }

    #[test]
    fn intersect() {
        let a = Rect::new(0, 0, 100, 100);
        assert_eq!(
            a.intersect(Rect::new(50, -10, 100, 30)),
            Some(Rect::new(50, 0, 50, 20))
        );
        assert_eq!(a.intersect(Rect::new(100, 0, 10, 10)), None);
    }
}
