//! Screenshots: what `screenshot` takes, `[screenshot]`, file names, and
//! the area selected with the mouse. See `spec/screenshots.md`. Taking
//! the picture is the compositor's part.

use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};

use chrono::format::{Item, StrftimeItems};
use chrono::{DateTime, Local};

use crate::geometry::Rect;

/// What a screenshot shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    /// An area selected with the mouse.
    #[default]
    Area,
    /// The focused window.
    Window,
    /// The focused output.
    Output,
}

/// Where a screenshot goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    #[default]
    Clipboard,
    File,
    Both,
}

impl Destination {
    pub const fn clipboard(self) -> bool {
        matches!(self, Self::Clipboard | Self::Both)
    }

    pub const fn file(self) -> bool {
        matches!(self, Self::File | Self::Both)
    }
}

/// `screenshot [area|window|output] [--clipboard|--file|--both]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Screenshot {
    pub target: Target,
    pub destination: Destination,
}

impl Screenshot {
    /// The words after `screenshot`, in any order.
    pub fn parse(words: &[&str]) -> Result<Self, String> {
        let mut target = None;
        let mut destination = None;
        for word in words {
            let twice = match *word {
                "area" => target.replace(Target::Area).is_some(),
                "window" => target.replace(Target::Window).is_some(),
                "output" => target.replace(Target::Output).is_some(),
                "--clipboard" => destination.replace(Destination::Clipboard).is_some(),
                "--file" => destination.replace(Destination::File).is_some(),
                "--both" => destination.replace(Destination::Both).is_some(),
                w => {
                    return Err(format!(
                        "unexpected `{w}`; use area, window or output, and --clipboard, --file or --both"
                    ));
                }
            };
            if twice {
                return Err(format!(
                    "unexpected `{word}`; use one of area, window and output, and one of --clipboard, --file and --both"
                ));
            }
        }
        Ok(Self {
            target: target.unwrap_or_default(),
            destination: destination.unwrap_or_default(),
        })
    }
}

impl fmt::Display for Screenshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.target {
            Target::Area => "area",
            Target::Window => "window",
            Target::Output => "output",
        })?;
        f.write_str(match self.destination {
            Destination::Clipboard => "",
            Destination::File => " --file",
            Destination::Both => " --both",
        })
    }
}

// ---- files ------------------------------------------------------------------

/// `[screenshot] name` when it is not set.
pub const DEFAULT_NAME: &str = "%Y-%m-%d-%H%M%S";
/// The directory in the pictures directory when none is set.
const DEFAULT_DIR: &str = "Screenshots";
/// The most files one name is tried for: `name.png`, `name-2.png`, ….
pub const MAX_SAME_NAME: u32 = 99;

/// `[screenshot]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    /// As written: absolute or from `~/`; `None` for `Screenshots` in
    /// the pictures directory.
    pub directory: Option<String>,
    /// A `strftime` format, without `.png`.
    pub name: String,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            directory: None,
            name: DEFAULT_NAME.to_owned(),
        }
    }
}

/// Whether `dir` may be `[screenshot] directory`.
pub fn check_directory(dir: &str) -> Result<(), String> {
    if dir.starts_with('/') || dir.starts_with("~/") || dir == "~" {
        Ok(())
    } else {
        Err(format!(
            "screenshot directory must be absolute or start with `~/`, got `{dir}`"
        ))
    }
}

/// Whether `name` may be `[screenshot] name`.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("screenshot name must not be empty".into());
    }
    if StrftimeItems::new(name).any(|i| i == Item::Error) {
        return Err(format!("screenshot name `{name}` is not a time format"));
    }
    // Also what a format such as `%D` gives.
    match format_name(name, &Local::now()) {
        Some(n) if n.contains(['/', '\0']) => Err(format!(
            "screenshot name must not contain `/`, and `{name}` gives `{n}`"
        )),
        Some(n) if !n.trim().is_empty() => Ok(()),
        _ => Err(format!("screenshot name `{name}` is not a time format")),
    }
}

fn format_name(format: &str, now: &DateTime<Local>) -> Option<String> {
    let mut out = String::new();
    write!(out, "{}", now.format(format)).ok()?;
    Some(out)
}

impl Files {
    /// The directory for `home`; `user_dirs` is the text of
    /// `user-dirs.dirs`, which names the pictures directory.
    pub fn directory(&self, home: &Path, user_dirs: Option<&str>) -> PathBuf {
        match &self.directory {
            Some(d) if d == "~" => home.to_owned(),
            Some(d) => match d.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => PathBuf::from(d),
            },
            None => user_dirs
                .and_then(|t| pictures_dir(home, t))
                .unwrap_or_else(|| home.join("Pictures"))
                .join(DEFAULT_DIR),
        }
    }

    /// The names to try in turn, for a screenshot taken now.
    pub fn file_names(&self) -> impl Iterator<Item = String> + use<> {
        let now = Local::now();
        let name = format_name(&self.name, &now)
            .or_else(|| format_name(DEFAULT_NAME, &now))
            .unwrap_or_default()
            .replace('/', "-");
        (1..=MAX_SAME_NAME).map(move |n| match n {
            1 => format!("{name}.png"),
            n => format!("{name}-{n}.png"),
        })
    }
}

/// `XDG_PICTURES_DIR` in a `user-dirs.dirs`: `"$HOME/…"` or absolute.
fn pictures_dir(home: &Path, user_dirs: &str) -> Option<PathBuf> {
    let value = user_dirs
        .lines()
        .filter_map(|l| l.trim().strip_prefix("XDG_PICTURES_DIR="))
        .next_back()?
        .trim()
        .trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some("") => Some(home.to_owned()),
        Some(rest) => rest.strip_prefix('/').map(|r| home.join(r)),
        None => value.starts_with('/').then(|| PathBuf::from(value)),
    }
}

// ---- selecting ----------------------------------------------------------------

/// A drag shorter than this both ways, in logical pixels, is a click.
const CLICK: f64 = 4.0;

/// A point on an output, in logical pixels from its top left corner.
pub type Spot = (f64, f64);

/// Whether the button went down and up in about the same place.
pub fn is_click(from: Spot, to: Spot) -> bool {
    (from.0 - to.0).abs() < CLICK && (from.1 - to.1).abs() < CLICK
}

/// The area dragged from `from` to `to` on an output of scale `scale` and
/// `size` physical pixels: physical, inside the output, at least a pixel.
pub fn area(from: Spot, to: Spot, scale: f64, size: (i32, i32)) -> Rect {
    let span = |a: f64, b: f64, len: i32| {
        let len = len.max(1);
        let px = |v: f64| ((v * scale).round() as i32).clamp(0, len);
        let start = px(a.min(b)).min(len - 1);
        (start, (px(a.max(b)) - start).max(1))
    };
    let (x, w) = span(from.0, to.0, size.0);
    let (y, h) = span(from.1, to.1, size.1);
    Rect::new(x, y, w, h)
}

/// The topmost of `windows` (physical, topmost first) at `at`, cut to an
/// output of `size`; else all of the output.
pub fn window_at(windows: &[Rect], at: Spot, scale: f64, size: (i32, i32)) -> Rect {
    let (x, y) = ((at.0 * scale).floor() as i32, (at.1 * scale).floor() as i32);
    windows
        .iter()
        .find(|r| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
        .and_then(|r| cut(*r, size))
        .unwrap_or(Rect::new(0, 0, size.0, size.1))
}

/// The part of `rect` inside a picture of `size`.
pub fn cut(rect: Rect, size: (i32, i32)) -> Option<Rect> {
    let (x, y) = (rect.x.max(0), rect.y.max(0));
    let (right, bottom) = (rect.right().min(size.0), rect.bottom().min(size.1));
    (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_any_order_with_defaults() {
        let parse = |t: &str| Screenshot::parse(&t.split_whitespace().collect::<Vec<_>>());
        assert_eq!(parse(""), Ok(Screenshot::default()));
        assert_eq!(parse("area --clipboard"), parse(""));
        assert_eq!(parse("--file window"), parse("window --file"));
        assert_eq!(parse("output --both").unwrap().to_string(), "output --both");
        assert!(parse("area window").is_err());
        assert!(parse("--file --clipboard").is_err());
        assert!(parse("--file --file").is_err());
        assert!(parse("screen").unwrap_err().contains("unexpected `screen`"));
    }

    #[test]
    fn directories() {
        let home = Path::new("/home/u");
        let dir = |d: Option<&str>, dirs: Option<&str>| {
            Files {
                directory: d.map(str::to_owned),
                ..Files::default()
            }
            .directory(home, dirs)
        };
        assert_eq!(dir(Some("~/s"), None), Path::new("/home/u/s"));
        assert_eq!(dir(Some("/s"), None), Path::new("/s"));
        let pictures = Path::new("/home/u/Pictures/Screenshots");
        assert_eq!(dir(None, None), pictures);
        assert_eq!(dir(None, Some("XDG_MUSIC_DIR=\"$HOME/m\"\n")), pictures);
        assert_eq!(
            dir(None, Some("# c\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\n")),
            Path::new("/home/u/Bilder/Screenshots")
        );
        assert_eq!(
            dir(None, Some("XDG_PICTURES_DIR=\"/data/p\"")),
            Path::new("/data/p/Screenshots")
        );
        assert!(check_directory("~/x").is_ok());
        assert!(check_directory("/x").is_ok());
        assert!(check_directory("x").is_err());
        assert!(check_directory("").is_err());
        assert!(check_directory("~user/x").is_err());
    }

    #[test]
    fn names() {
        assert!(check_name(DEFAULT_NAME).is_ok());
        assert!(check_name("shot").is_ok());
        for bad in ["", " ", "%Q", "a/b", "%D"] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
        let files = Files {
            name: "shot".into(),
            ..Files::default()
        };
        let names: Vec<String> = files.file_names().collect();
        assert_eq!(names.len(), 99);
        assert_eq!(names[..2], ["shot.png", "shot-2.png"]);
        assert_eq!(names[98], "shot-99.png");
    }

    #[test]
    fn areas_in_every_direction_stay_inside() {
        let size = (1920, 1080);
        let want = Rect::new(100, 200, 300, 50);
        for (from, to) in [
            ((100.0, 200.0), (400.0, 250.0)),
            ((400.0, 250.0), (100.0, 200.0)),
            ((400.0, 200.0), (100.0, 250.0)),
            ((100.0, 250.0), (400.0, 200.0)),
        ] {
            assert_eq!(area(from, to, 1.0, size), want);
        }
        // Beyond the edges: up to the edge.
        assert_eq!(
            area((1900.0, 1000.0), (5000.0, 5000.0), 1.0, size),
            Rect::new(1900, 1000, 20, 80)
        );
        assert_eq!(
            area((10.0, 10.0), (-50.0, -50.0), 1.0, size),
            Rect::new(0, 0, 10, 10)
        );
        // A line is a pixel thick, also at the edge.
        assert_eq!(
            area((0.0, 1080.0), (100.0, 1080.0), 1.0, size),
            Rect::new(0, 1079, 100, 1)
        );
        // Fractional scale rounds to physical pixels.
        assert_eq!(
            area((10.0, 10.0), (20.5, 21.0), 1.5, size),
            Rect::new(15, 15, 16, 17)
        );
    }

    #[test]
    fn clicks_and_the_window_under_them() {
        assert!(is_click((10.0, 10.0), (13.0, 7.0)));
        assert!(!is_click((10.0, 10.0), (10.0, 14.0)));
        let windows = [Rect::new(100, 100, 50, 50), Rect::new(-10, 0, 500, 500)];
        let at = |p| window_at(&windows, p, 2.0, (400, 300));
        assert_eq!(at((60.0, 60.0)), windows[0], "the topmost");
        assert_eq!(at((10.0, 10.0)), Rect::new(0, 0, 400, 300), "cut");
        let none = window_at(&windows[..1], (0.0, 0.0), 1.0, (400, 300));
        assert_eq!(none, Rect::new(0, 0, 400, 300), "the output");
    }

    #[test]
    fn cutting() {
        assert_eq!(
            cut(Rect::new(-5, -5, 20, 20), (10, 10)),
            Some(Rect::new(0, 0, 10, 10))
        );
        assert_eq!(cut(Rect::new(10, 0, 5, 5), (10, 10)), None);
    }
}
