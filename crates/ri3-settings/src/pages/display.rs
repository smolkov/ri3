//! The Display page (RFC 0008, `spec/settings.md`): the displays as boxes
//! in their layout, and the controls for the selected one.
//!
//! Position and primary are written at once. Mode, scale, rotation and
//! turning a display off are tried with the `output` command first and
//! written only on *Keep*; after 15 seconds without an answer, `reload`
//! brings back the file.

use std::time::{Duration, Instant};

use iced::widget::{
    Column, button, column, container, mouse_area, pick_list, pin, row, stack, text, text_input,
    toggler,
};
use iced::{Alignment, Element, Length, Point};
use ri3_core::config::outputs::Hz;
use ri3_core::config::{Config, Transform};
use ri3_core::outputs::Mode;
use serde::Deserialize;

use super::{Change, LABEL, NOTE, heading, setting, warning};
use crate::config_file::Edit;

/// How long a risky change waits for *Keep*.
pub const KEEP_TIME: Duration = Duration::from_secs(15);

/// The size of the layout area, in window pixels.
const AREA: (f32, f32) = (560.0, 240.0);
/// How close, in window pixels, an edge snaps to a neighbour's.
const SNAP: f32 = 12.0;

/// A rectangle in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    const fn right(self) -> i32 {
        self.x + self.width
    }

    const fn bottom(self) -> i32 {
        self.y + self.height
    }

    /// Whether the insides meet; touching edges do not.
    const fn overlaps(self, o: Self) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
}

/// One display from `get_outputs`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Output {
    pub name: String,
    #[serde(rename = "match", default)]
    pub match_string: String,
    #[serde(default)]
    pub make: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub primary: bool,
    #[serde(default = "one")]
    pub scale: f64,
    #[serde(default)]
    pub transform: Transform,
    #[serde(default)]
    pub current_mode: Option<Mode>,
    #[serde(default)]
    pub modes: Vec<Mode>,
    #[serde(default)]
    pub preferred: Option<Mode>,
    #[serde(default)]
    pub rect: Option<Rect>,
}

const fn yes() -> bool {
    true
}

const fn one() -> f64 {
    1.0
}

impl Output {
    /// The table the page writes: make, model and serial when known, so
    /// the settings follow the display across ports.
    fn table(&self) -> &str {
        if self.match_string.trim().is_empty() || self.match_string.contains("Unknown Unknown") {
            &self.name
        } else {
            &self.match_string
        }
    }

    fn label(&self) -> String {
        let model = format!("{} {}", self.make, self.model);
        let model = model.trim();
        if model.is_empty() || model == "Unknown Unknown" {
            self.name.clone()
        } else {
            format!("{model} ({})", self.name)
        }
    }
}

/// The logical size of a display at `mode`, `scale` and `transform`.
pub fn logical_size(mode: Mode, scale: f64, transform: Transform) -> (i32, i32) {
    let s = if scale > 0.0 { scale } else { 1.0 };
    let w = (f64::from(mode.width) / s).round() as i32;
    let h = (f64::from(mode.height) / s).round() as i32;
    if transform.turns() { (h, w) } else { (w, h) }
}

/// `x` moved onto the nearest edge of another rectangle within
/// `threshold`, for one axis: `(start, length)` of the mover and the
/// others' `(start, end)`.
fn snap_axis(start: i32, len: i32, others: &[(i32, i32)], threshold: i32) -> i32 {
    let mut best: Option<(i32, i32)> = None;
    for &(a, b) in others {
        for candidate in [a, b, a - len, b - len] {
            let d = (candidate - start).abs();
            if d <= threshold && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, candidate));
            }
        }
    }
    best.map_or(start, |(_, c)| c)
}

/// Where display `i` goes when dragged to `(x, y)`: edges snap to the
/// others' edges.
pub fn snap(rects: &[Rect], i: usize, x: i32, y: i32, threshold: i32) -> (i32, i32) {
    let Some(me) = rects.get(i) else {
        return (x, y);
    };
    let others: Vec<Rect> = rects
        .iter()
        .enumerate()
        .filter(|&(j, _)| j != i)
        .map(|(_, r)| *r)
        .collect();
    let xs: Vec<(i32, i32)> = others.iter().map(|r| (r.x, r.right())).collect();
    let ys: Vec<(i32, i32)> = others.iter().map(|r| (r.y, r.bottom())).collect();
    (
        snap_axis(x, me.width, &xs, threshold),
        snap_axis(y, me.height, &ys, threshold),
    )
}

/// Whether display `i` overlaps another.
pub fn overlaps_any(rects: &[Rect], i: usize) -> bool {
    rects.get(i).is_some_and(|me| {
        rects
            .iter()
            .enumerate()
            .any(|(j, r)| j != i && me.overlaps(*r))
    })
}

/// Which side of another display to place one on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    LeftOf,
    RightOf,
    Above,
    Below,
}

impl Side {
    const ALL: [Self; 4] = [Self::LeftOf, Self::RightOf, Self::Above, Self::Below];
}

impl std::fmt::Display for Side {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::LeftOf => "left of",
            Self::RightOf => "right of",
            Self::Above => "above",
            Self::Below => "below",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

impl Align {
    const ALL: [Self; 3] = [Self::Start, Self::Center, Self::End];
}

impl std::fmt::Display for Align {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Start => "start",
            Self::Center => "center",
            Self::End => "end",
        })
    }
}

/// Where `me` goes beside `other`.
pub fn place_next_to(me: Rect, other: Rect, side: Side, align: Align) -> (i32, i32) {
    let along = |start: i32, len: i32, my_len: i32| match align {
        Align::Start => start,
        Align::Center => start + (len - my_len) / 2,
        Align::End => start + len - my_len,
    };
    match side {
        Side::LeftOf => (other.x - me.width, along(other.y, other.height, me.height)),
        Side::RightOf => (other.right(), along(other.y, other.height, me.height)),
        Side::Above => (along(other.x, other.width, me.width), other.y - me.height),
        Side::Below => (along(other.x, other.width, me.width), other.bottom()),
    }
}

/// Display `i` changes size: the displays right of it or below it move
/// by the difference, so nothing overlaps and no gap opens.
pub fn resize(rects: &mut [Rect], i: usize, width: i32, height: i32) {
    let Some(old) = rects.get(i).copied() else {
        return;
    };
    let (dw, dh) = (width - old.width, height - old.height);
    for (j, r) in rects.iter_mut().enumerate() {
        if j == i {
            r.width = width;
            r.height = height;
            continue;
        }
        if r.x >= old.right() {
            r.x += dw;
        }
        if r.y >= old.bottom() {
            r.y += dh;
        }
    }
}

/// The sizes a display offers, largest first.
fn sizes(modes: &[Mode]) -> Vec<(u32, u32)> {
    let mut s: Vec<(u32, u32)> = modes.iter().map(|m| (m.width, m.height)).collect();
    s.sort_by_key(|&(w, h)| std::cmp::Reverse((u64::from(w) * u64::from(h), w)));
    s.dedup();
    s
}

/// The refresh rates at a size, highest first.
fn rates(modes: &[Mode], size: (u32, u32)) -> Vec<u32> {
    let mut r: Vec<u32> = modes
        .iter()
        .filter(|m| (m.width, m.height) == size)
        .map(|m| m.refresh)
        .collect();
    r.sort_unstable_by(|a, b| b.cmp(a));
    r.dedup();
    r
}

/// A size in the resolution list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizeChoice {
    size: (u32, u32),
    native: bool,
}

impl std::fmt::Display for SizeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} × {}", self.size.0, self.size.1)?;
        if self.native {
            f.write_str(" (recommended)")?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateChoice(u32);

impl std::fmt::Display for RateChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} Hz", Hz(self.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleChoice(f64);

impl std::fmt::Display for ScaleChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} %", (self.0 * 100.0).round())
    }
}

const SCALES: [f64; 8] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rotation(Transform);

impl std::fmt::Display for Rotation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Transform::Normal => "Normal",
            Transform::R90 => "90° clockwise",
            Transform::R180 => "Upside down",
            Transform::R270 => "90° counterclockwise",
            Transform::Flipped => "Flipped",
            Transform::Flipped90 => "Flipped, 90°",
            Transform::Flipped180 => "Flipped, upside down",
            Transform::Flipped270 => "Flipped, 270°",
        })
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Select(usize),
    /// The pointer moved over the layout area, in its pixels.
    Pointer(Point),
    Press,
    Release,
    Size(SizeChoice),
    Rate(RateChoice),
    Scale(ScaleChoice),
    Rotate(Rotation),
    Enable(bool),
    Primary,
    PlaceOther(String),
    PlaceSide(Side),
    PlaceAlign(Align),
    Place,
    X(String),
    Y(String),
    SetPosition,
    Keep,
    Revert,
    Tick,
}

/// A risky change being tried: the keys to write on *Keep*.
#[derive(Debug)]
struct Pending {
    since: Instant,
    edits: Vec<Edit>,
}

#[derive(Debug, Default)]
pub struct Display {
    outputs: Vec<Output>,
    selected: usize,
    /// The pointer in the layout area, and the drag: which display, and
    /// where in it the pointer took it.
    pointer: Point,
    drag: Option<(usize, f32, f32)>,
    /// Rectangles while dragging.
    moving: Option<Vec<Rect>>,
    place_other: Option<String>,
    place_side: Option<Side>,
    place_align: Option<Align>,
    typed: Option<(String, String)>,
    pending: Option<Pending>,
    error: Option<String>,
}

impl Display {
    pub fn set_outputs(&mut self, outputs: Vec<Output>) {
        let keep = self.outputs.get(self.selected).map(|o| o.name.clone());
        self.outputs = outputs;
        self.selected = keep
            .and_then(|n| self.outputs.iter().position(|o| o.name == n))
            .unwrap_or(0);
    }

    pub const fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Run when the window closes: a change not kept is undone.
    pub fn closing(&mut self) -> Change {
        match self.pending.take() {
            Some(_) => Change::Command("reload".into()),
            None => Change::None,
        }
    }

    fn rects(&self) -> Vec<Rect> {
        self.outputs
            .iter()
            .map(|o| o.rect.unwrap_or_default())
            .collect()
    }

    /// How many logical pixels one window pixel of the layout area is,
    /// and the logical point at its top-left corner.
    fn view_transform(&self) -> (f32, f32, f32) {
        let rects: Vec<Rect> = self
            .outputs
            .iter()
            .filter(|o| o.enabled)
            .filter_map(|o| o.rect)
            .collect();
        let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
            rects.iter().map(|r| r.x).min(),
            rects.iter().map(|r| r.y).min(),
            rects.iter().map(|r| r.right()).max(),
            rects.iter().map(|r| r.bottom()).max(),
        ) else {
            return (10.0, 0.0, 0.0);
        };
        let (w, h) = ((x1 - x0).max(1) as f32, (y1 - y0).max(1) as f32);
        // Room around the layout for dragging.
        let per = (w / (AREA.0 * 0.7)).max(h / (AREA.1 * 0.7)).max(1.0);
        let ox = x0 as f32 - (AREA.0 * per - w) / 2.0;
        let oy = y0 as f32 - (AREA.1 * per - h) / 2.0;
        (per, ox, oy)
    }

    /// The positions of every enabled display, as written on a move.
    fn position_edits(&self, rects: &[Rect]) -> Vec<Edit> {
        self.outputs
            .iter()
            .zip(rects)
            .filter(|(o, _)| o.enabled)
            .map(|(o, r)| {
                let pos: toml_edit::Array = [i64::from(r.x), i64::from(r.y)].into_iter().collect();
                Edit::set(
                    &["output", o.table(), "position"],
                    toml_edit::Value::Array(pos),
                )
            })
            .collect()
    }

    /// Edits that write `key` for output `o`, and remove it from its
    /// connector table if it was set there, so it is set once.
    fn key_edits(
        o: &Output,
        config: &Config,
        key: &str,
        value: Option<toml_edit::Value>,
    ) -> Vec<Edit> {
        let mut out = Vec::new();
        if o.table() != o.name && config.outputs.iter().any(|r| r.pattern == o.name) {
            out.push(Edit::remove(&["output", &o.name, key]));
        }
        out.push(match value {
            Some(v) => Edit::set(&["output", o.table(), key], v),
            None => Edit::remove(&["output", o.table(), key]),
        });
        out
    }

    /// Tries `commands` now and keeps `edits` for *Keep*.
    fn try_risky(&mut self, commands: Vec<String>, edits: Vec<Edit>) -> Change {
        let mut all = self.pending.take().map(|p| p.edits).unwrap_or_default();
        all.extend(edits);
        self.pending = Some(Pending {
            since: Instant::now(),
            edits: all,
        });
        Change::Commands(commands)
    }

    pub fn update(&mut self, message: Message, config: &Config) -> Change {
        if !matches!(message, Message::Tick | Message::Pointer(_)) {
            self.error = None;
        }
        let i = self.selected;
        let Some(o) = self.outputs.get(i).cloned() else {
            return Change::None;
        };
        let cmd = |change: String| -> String {
            if o.name.contains(' ') {
                format!("output \"{}\" {change}", o.name)
            } else {
                format!("output {} {change}", o.name)
            }
        };
        match message {
            Message::Select(j) => {
                if j < self.outputs.len() {
                    self.selected = j;
                    self.typed = None;
                }
                Change::None
            }
            Message::Pointer(p) => {
                self.pointer = p;
                if let Some((j, gx, gy)) = self.drag {
                    let (per, ox, oy) = self.view_transform();
                    let mut rects = self.moving.clone().unwrap_or_else(|| self.rects());
                    let x = ((p.x - gx) * per + ox).round() as i32;
                    let y = ((p.y - gy) * per + oy).round() as i32;
                    let (x, y) = snap(&rects, j, x, y, (SNAP * per).round() as i32);
                    if let Some(r) = rects.get_mut(j) {
                        r.x = x;
                        r.y = y;
                    }
                    self.moving = Some(rects);
                }
                Change::None
            }
            Message::Press => {
                let (per, ox, oy) = self.view_transform();
                let lx = self.pointer.x * per + ox;
                let ly = self.pointer.y * per + oy;
                let hit = self.outputs.iter().enumerate().find_map(|(j, o)| {
                    let r = o.rect.filter(|_| o.enabled)?;
                    let inside = lx >= r.x as f32
                        && lx < r.right() as f32
                        && ly >= r.y as f32
                        && ly < r.bottom() as f32;
                    inside.then_some((j, r))
                });
                if let Some((j, r)) = hit {
                    self.selected = j;
                    self.typed = None;
                    self.drag = Some((
                        j,
                        self.pointer.x - (r.x as f32 - ox) / per,
                        self.pointer.y - (r.y as f32 - oy) / per,
                    ));
                }
                Change::None
            }
            Message::Release => {
                let drag = self.drag.take();
                let Some(rects) = self.moving.take() else {
                    return Change::None;
                };
                let Some((j, _, _)) = drag else {
                    return Change::None;
                };
                if overlaps_any(&rects, j) {
                    self.error = Some("Displays cannot overlap; the display went back.".into());
                    return Change::None;
                }
                if rects == self.rects() {
                    return Change::None;
                }
                Change::Edits(self.position_edits(&rects))
            }
            Message::Size(s) => {
                let rate = rates(&o.modes, s.size).first().copied().unwrap_or(60_000);
                self.mode_change(
                    &o,
                    Mode {
                        width: s.size.0,
                        height: s.size.1,
                        refresh: rate,
                    },
                    config,
                    &cmd,
                )
            }
            Message::Rate(RateChoice(r)) => {
                let Some(m) = o.current_mode else {
                    return Change::None;
                };
                self.mode_change(&o, Mode { refresh: r, ..m }, config, &cmd)
            }
            Message::Scale(ScaleChoice(s)) => {
                let value = ((s - 1.0).abs() > 1e-9).then(|| s.into());
                self.resized(
                    &o,
                    |m| logical_size(m, s, o.transform),
                    cmd(format!("scale {s}")),
                    Self::key_edits(&o, config, "scale", value),
                )
            }
            Message::Rotate(Rotation(t)) => {
                let value = (t != Transform::Normal).then(|| t.name().into());
                self.resized(
                    &o,
                    |m| logical_size(m, o.scale, t),
                    cmd(format!("transform {}", t.name())),
                    Self::key_edits(&o, config, "transform", value),
                )
            }
            Message::Enable(on) => {
                if !on && self.outputs.iter().filter(|o| o.enabled).count() <= 1 {
                    self.error = Some("The last display that is on cannot be turned off.".into());
                    return Change::None;
                }
                let value = (!on).then(|| false.into());
                let edits = Self::key_edits(&o, config, "enabled", value);
                if on {
                    // Turning on is safe: nothing goes dark.
                    Change::Edits(edits)
                } else {
                    self.try_risky(vec![cmd("disable".into())], edits)
                }
            }
            Message::Primary => {
                let mut edits = Vec::new();
                for other in &self.outputs {
                    if other.name != o.name && other.primary {
                        edits.extend(Self::key_edits(other, config, "primary", None));
                    }
                }
                // Tables that say `primary` for another display.
                for r in &config.outputs {
                    if r.settings.primary == Some(true)
                        && r.pattern != o.table()
                        && r.pattern != o.name
                    {
                        edits.push(Edit::remove(&["output", &r.pattern, "primary"]));
                    }
                }
                edits.extend(Self::key_edits(&o, config, "primary", Some(true.into())));
                Change::Edits(edits)
            }
            Message::PlaceOther(n) => {
                self.place_other = Some(n);
                Change::None
            }
            Message::PlaceSide(s) => {
                self.place_side = Some(s);
                Change::None
            }
            Message::PlaceAlign(a) => {
                self.place_align = Some(a);
                Change::None
            }
            Message::Place => {
                let mut rects = self.rects();
                let Some(other) = self
                    .place_other
                    .as_ref()
                    .and_then(|n| self.outputs.iter().position(|x| &x.name == n))
                else {
                    self.error = Some("Pick the display to place it next to.".into());
                    return Change::None;
                };
                let (Some(me), Some(them)) = (rects.get(i).copied(), rects.get(other).copied())
                else {
                    return Change::None;
                };
                let (x, y) = place_next_to(
                    me,
                    them,
                    self.place_side.unwrap_or(Side::RightOf),
                    self.place_align.unwrap_or(Align::Start),
                );
                if let Some(r) = rects.get_mut(i) {
                    r.x = x;
                    r.y = y;
                }
                self.moved(&rects, i)
            }
            Message::X(s) => {
                let y = self
                    .typed
                    .as_ref()
                    .map(|t| t.1.clone())
                    .unwrap_or_else(|| o.rect.unwrap_or_default().y.to_string());
                self.typed = Some((s, y));
                Change::None
            }
            Message::Y(s) => {
                let x = self
                    .typed
                    .as_ref()
                    .map(|t| t.0.clone())
                    .unwrap_or_else(|| o.rect.unwrap_or_default().x.to_string());
                self.typed = Some((x, s));
                Change::None
            }
            Message::SetPosition => {
                let Some((x, y)) = self.typed.take() else {
                    return Change::None;
                };
                let (Ok(x), Ok(y)) = (x.trim().parse::<i32>(), y.trim().parse::<i32>()) else {
                    self.error = Some("X and Y must be whole numbers.".into());
                    self.typed = Some((x, y));
                    return Change::None;
                };
                let mut rects = self.rects();
                if let Some(r) = rects.get_mut(i) {
                    r.x = x;
                    r.y = y;
                }
                self.moved(&rects, i)
            }
            Message::Keep => match self.pending.take() {
                Some(p) => {
                    // The tried changes plus every position, so the layout
                    // stays as it is now.
                    let mut edits = p.edits;
                    edits.extend(self.position_edits(&self.rects()));
                    Change::Edits(edits)
                }
                None => Change::None,
            },
            Message::Revert => self.closing(),
            Message::Tick => match &self.pending {
                Some(p) if p.since.elapsed() >= KEEP_TIME => self.closing(),
                _ => Change::None,
            },
        }
    }

    fn moved(&mut self, rects: &[Rect], i: usize) -> Change {
        if overlaps_any(rects, i) {
            self.error = Some("That place overlaps another display.".into());
            return Change::None;
        }
        Change::Edits(self.position_edits(rects))
    }

    fn mode_change(
        &mut self,
        o: &Output,
        m: Mode,
        config: &Config,
        cmd: &dyn Fn(String) -> String,
    ) -> Change {
        let spec = format!("{}x{}@{}", m.width, m.height, Hz(m.refresh));
        let value = (Some(m) != o.preferred).then(|| spec.clone().into());
        let edits = Self::key_edits(o, config, "mode", value);
        self.resized(
            o,
            |_| logical_size(m, o.scale, o.transform),
            cmd(format!("mode {spec}")),
            edits,
        )
    }

    /// A change of size: the displays right of and below it move along,
    /// with `output … position` now and their positions on *Keep*.
    fn resized(
        &mut self,
        o: &Output,
        size: impl Fn(Mode) -> (i32, i32),
        command: String,
        edits: Vec<Edit>,
    ) -> Change {
        let mut commands = vec![command];
        let mut rects = self.rects();
        if let (Some(m), Some(j)) = (
            o.current_mode,
            self.outputs.iter().position(|x| x.name == o.name),
        ) {
            let (w, h) = size(m);
            let before = rects.clone();
            resize(&mut rects, j, w, h);
            for (k, (r, old)) in rects.iter().zip(&before).enumerate() {
                if k != j
                    && (r.x, r.y) != (old.x, old.y)
                    && let Some(other) = self.outputs.get(k)
                {
                    commands.push(format!("output {} position {} {}", other.name, r.x, r.y));
                }
            }
        }
        self.try_risky(commands, edits)
    }

    pub fn view<'a>(&'a self) -> Element<'a, Message> {
        if self.outputs.is_empty() {
            return text("No display is connected.").size(LABEL).into();
        }
        let mut col = column![heading("Displays")].spacing(14);
        if let Some(p) = &self.pending {
            let left = KEEP_TIME.saturating_sub(p.since.elapsed()).as_secs();
            col = col.push(
                container(
                    row![
                        text(format!("Keep these settings? Going back in {left} s."))
                            .size(LABEL)
                            .width(Length::Fill),
                        button("Keep").on_press(Message::Keep),
                        button("Go back")
                            .style(button::secondary)
                            .on_press(Message::Revert),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(10)
                .style(container::rounded_box),
            );
        }
        // The list above the layout.
        let names: Vec<String> = self.outputs.iter().map(Output::label).collect();
        let picked = names.get(self.selected).cloned();
        let names2 = names.clone();
        col = col.push(
            pick_list(names, picked, move |n| {
                Message::Select(names2.iter().position(|x| *x == n).unwrap_or(0))
            })
            .width(360),
        );
        col = col.push(self.layout_area());
        col = col.push(
            text("Drag a display to move it; edges snap to the others.")
                .size(NOTE)
                .style(text::secondary),
        );
        if let Some(e) = &self.error {
            col = col.push(warning(e.clone()));
        }
        if let Some(o) = self.outputs.get(self.selected) {
            col = col.push(self.controls(o));
        }
        col.into()
    }

    fn layout_area(&self) -> Element<'_, Message> {
        let (per, ox, oy) = self.view_transform();
        let rects = self.moving.clone().unwrap_or_else(|| self.rects());
        let mut boxes: Vec<Element<'_, Message>> = Vec::new();
        for (j, (o, r)) in self.outputs.iter().zip(&rects).enumerate() {
            if !o.enabled {
                continue;
            }
            let selected = j == self.selected;
            let label = column![
                text(o.name.clone()).size(LABEL),
                text(match o.current_mode {
                    Some(m) => format!("{} × {}", m.width, m.height),
                    None => String::new(),
                })
                .size(NOTE),
                text(if o.primary { "primary" } else { "" }).size(NOTE),
            ]
            .align_x(Alignment::Center);
            let b = container(label)
                .center_x(Length::Fixed((r.width as f32 / per).max(8.0)))
                .center_y(Length::Fixed((r.height as f32 / per).max(8.0)))
                .style(move |t: &iced::Theme| {
                    let p = t.extended_palette();
                    container::Style {
                        background: Some(
                            if selected {
                                p.primary.weak.color
                            } else {
                                p.background.strong.color
                            }
                            .into(),
                        ),
                        border: iced::Border {
                            color: if selected {
                                p.primary.strong.color
                            } else {
                                p.background.weakest.color
                            },
                            width: 2.0,
                            radius: 4.0.into(),
                        },
                        text_color: Some(if selected {
                            p.primary.weak.text
                        } else {
                            p.background.strong.text
                        }),
                        ..container::Style::default()
                    }
                });
            boxes.push(
                pin(b)
                    .x((r.x as f32 - ox) / per)
                    .y((r.y as f32 - oy) / per)
                    .into(),
            );
        }
        let area = container(stack(boxes))
            .width(AREA.0)
            .height(AREA.1)
            .style(container::rounded_box);
        mouse_area(area)
            .on_move(Message::Pointer)
            .on_press(Message::Press)
            .on_release(Message::Release)
            .into()
    }

    fn controls<'a>(&'a self, o: &'a Output) -> Element<'a, Message> {
        let mut col = Column::new().spacing(12);
        col = col.push(setting(
            "On",
            None,
            toggler(o.enabled).on_toggle(Message::Enable),
        ));
        if !o.enabled {
            return col.into();
        }
        let native = o.preferred.map(|m| (m.width, m.height));
        let size_choices: Vec<SizeChoice> = sizes(&o.modes)
            .into_iter()
            .map(|size| SizeChoice {
                size,
                native: Some(size) == native,
            })
            .collect();
        let current_size = o.current_mode.map(|m| (m.width, m.height));
        let selected_size = size_choices
            .iter()
            .find(|c| Some(c.size) == current_size)
            .cloned();
        let rate_choices: Vec<RateChoice> = current_size
            .map(|s| rates(&o.modes, s).into_iter().map(RateChoice).collect())
            .unwrap_or_default();
        let selected_rate = o.current_mode.map(|m| RateChoice(m.refresh));
        let mut scales: Vec<ScaleChoice> = SCALES.iter().copied().map(ScaleChoice).collect();
        if !SCALES.iter().any(|s| (s - o.scale).abs() < 1e-6) {
            scales.push(ScaleChoice(o.scale));
            scales.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let rotations: Vec<Rotation> = Transform::ALL.into_iter().map(Rotation).collect();
        let rect = o.rect.unwrap_or_default();
        let (tx, ty) = self
            .typed
            .clone()
            .unwrap_or_else(|| (rect.x.to_string(), rect.y.to_string()));
        let others: Vec<String> = self
            .outputs
            .iter()
            .filter(|x| x.name != o.name && x.enabled)
            .map(|x| x.name.clone())
            .collect();
        col = col
            .push(setting(
                "Resolution",
                None,
                row![
                    pick_list(size_choices, selected_size, Message::Size).width(220),
                    pick_list(rate_choices, selected_rate, Message::Rate).width(110),
                ]
                .spacing(8),
            ))
            .push(setting(
                "Scale",
                Some("Bigger text and windows on a sharp screen.".into()),
                pick_list(scales, Some(ScaleChoice(o.scale)), Message::Scale).width(120),
            ))
            .push(setting(
                "Rotation",
                None,
                pick_list(rotations, Some(Rotation(o.transform)), Message::Rotate).width(220),
            ))
            .push(setting(
                "Primary display",
                Some("The bar, the runner and new workspaces open on it first.".into()),
                if o.primary {
                    Element::from(text("This is the primary display.").size(NOTE))
                } else {
                    button(text("Make primary").size(NOTE))
                        .on_press(Message::Primary)
                        .into()
                },
            ))
            .push(setting(
                "Position",
                Some("Logical pixels. Enter moves it.".into()),
                row![
                    text("X").size(NOTE),
                    text_input("x", &tx)
                        .on_input(Message::X)
                        .on_submit(Message::SetPosition)
                        .width(70),
                    text("Y").size(NOTE),
                    text_input("y", &ty)
                        .on_input(Message::Y)
                        .on_submit(Message::SetPosition)
                        .width(70),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ));
        if !others.is_empty() {
            col = col.push(setting(
                "Place it",
                None,
                row![
                    pick_list(
                        Side::ALL,
                        self.place_side.or(Some(Side::RightOf)),
                        Message::PlaceSide
                    )
                    .width(100),
                    pick_list(others, self.place_other.clone(), Message::PlaceOther)
                        .placeholder("display")
                        .width(120),
                    pick_list(
                        Align::ALL,
                        self.place_align.or(Some(Align::Start)),
                        Message::PlaceAlign
                    )
                    .width(90),
                    button(text("Place").size(NOTE)).on_press(Message::Place),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ));
        }
        col.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn mode(width: u32, height: u32, hz: u32) -> Mode {
        Mode {
            width,
            height,
            refresh: hz * 1000,
        }
    }

    #[test]
    fn logical_sizes() {
        assert_eq!(
            logical_size(mode(3840, 2160, 60), 2.0, Transform::Normal),
            (1920, 1080)
        );
        assert_eq!(
            logical_size(mode(2560, 1440, 60), 1.0, Transform::R90),
            (1440, 2560)
        );
        assert_eq!(
            logical_size(mode(2880, 1800, 60), 1.5, Transform::Normal),
            (1920, 1200)
        );
    }

    #[test]
    fn edges_snap_to_neighbours() {
        let rects = [r(0, 0, 1920, 1080), r(2000, 30, 1280, 1024)];
        // Close to the right edge and the top: snaps onto both.
        assert_eq!(snap(&rects, 1, 1930, 20, 40), (1920, 0));
        // Far away: stays.
        assert_eq!(snap(&rects, 1, 2500, 500, 40), (2500, 500));
        // Its right edge onto the other's left edge.
        assert_eq!(snap(&rects, 1, -1270, 0, 40), (-1280, 0));
    }

    #[test]
    fn overlap_is_inside_only() {
        let rects = [r(0, 0, 100, 100), r(100, 0, 100, 100)];
        assert!(!overlaps_any(&rects, 1));
        let rects = [r(0, 0, 100, 100), r(99, 0, 100, 100)];
        assert!(overlaps_any(&rects, 1));
    }

    #[test]
    fn placing_beside() {
        let me = r(0, 0, 1280, 1024);
        let other = r(0, 0, 1920, 1080);
        assert_eq!(
            place_next_to(me, other, Side::RightOf, Align::Start),
            (1920, 0)
        );
        assert_eq!(
            place_next_to(me, other, Side::LeftOf, Align::End),
            (-1280, 56)
        );
        assert_eq!(
            place_next_to(me, other, Side::Above, Align::Center),
            (320, -1024)
        );
        assert_eq!(
            place_next_to(me, other, Side::Below, Align::Start),
            (0, 1080)
        );
    }

    #[test]
    fn a_bigger_display_pushes_the_ones_right_and_below() {
        let mut rects = [
            r(0, 0, 1920, 1080),
            r(1920, 0, 1920, 1080),
            r(0, 1080, 1920, 1080),
        ];
        resize(&mut rects, 0, 2560, 1440);
        assert_eq!(
            rects,
            [
                r(0, 0, 2560, 1440),
                r(2560, 0, 1920, 1080),
                r(0, 1440, 1920, 1080)
            ]
        );
        resize(&mut rects, 0, 1280, 720);
        assert_eq!(rects[1].x, 1280);
    }

    #[test]
    fn sizes_and_rates() {
        let modes = [
            mode(1920, 1080, 60),
            mode(2560, 1440, 60),
            mode(1920, 1080, 144),
            mode(1280, 720, 60),
        ];
        assert_eq!(sizes(&modes), vec![(2560, 1440), (1920, 1080), (1280, 720)]);
        assert_eq!(rates(&modes, (1920, 1080)), vec![144_000, 60_000]);
        assert_eq!(RateChoice(59_951).to_string(), "59.951 Hz");
    }

    fn outputs() -> Vec<Output> {
        let o = |name: &str, x: i32, primary: bool| Output {
            name: name.into(),
            match_string: format!("Dell U27 {name}"),
            make: "Dell".into(),
            model: "U27".into(),
            enabled: true,
            primary,
            scale: 1.0,
            transform: Transform::Normal,
            current_mode: Some(mode(1920, 1080, 60)),
            modes: vec![mode(1920, 1080, 60), mode(1280, 720, 60)],
            preferred: Some(mode(1920, 1080, 60)),
            rect: Some(r(x, 0, 1920, 1080)),
        };
        vec![o("DP-1", 0, true), o("DP-2", 1920, false)]
    }

    fn page() -> Display {
        let mut d = Display::default();
        d.set_outputs(outputs());
        d
    }

    #[test]
    fn a_mode_is_tried_then_kept_with_the_positions() {
        let c = Config::default();
        let mut d = page();
        let change = d.update(
            Message::Size(SizeChoice {
                size: (1280, 720),
                native: false,
            }),
            &c,
        );
        let Change::Commands(cmds) = change else {
            panic!("{change:?}")
        };
        assert_eq!(
            cmds,
            [
                "output DP-1 mode 1280x720@60",
                "output DP-2 position 1280 0"
            ]
        );
        assert!(d.is_pending());
        let Change::Edits(edits) = d.update(Message::Keep, &c) else {
            panic!()
        };
        assert_eq!(
            edits[0],
            Edit::set(&["output", "Dell U27 DP-1", "mode"], "1280x720@60")
        );
        assert!(!d.is_pending());
    }

    #[test]
    fn going_back_reloads() {
        let c = Config::default();
        let mut d = page();
        d.update(Message::Scale(ScaleChoice(1.5)), &c);
        assert!(matches!(d.update(Message::Revert, &c), Change::Command(c) if c == "reload"));
        assert!(matches!(d.update(Message::Tick, &c), Change::None));
    }

    #[test]
    fn primary_moves_and_the_last_display_stays_on() {
        let c = Config::parse("[output.\"DP-1\"]\nprimary = true\n").unwrap();
        let mut d = page();
        d.update(Message::Select(1), &c);
        let Change::Edits(edits) = d.update(Message::Primary, &c) else {
            panic!()
        };
        assert!(
            edits.contains(&Edit::remove(&["output", "DP-1", "primary"])),
            "{edits:?}"
        );
        assert_eq!(
            edits.last(),
            Some(&Edit::set(&["output", "Dell U27 DP-2", "primary"], true))
        );
        let mut one = Display::default();
        one.set_outputs(outputs()[..1].to_vec());
        assert!(matches!(
            one.update(Message::Enable(false), &c),
            Change::None
        ));
        assert!(one.error.is_some());
    }

    #[test]
    fn typed_positions_and_placing_write_every_position() {
        let c = Config::default();
        let mut d = page();
        d.update(Message::Select(1), &c);
        d.update(Message::Place, &c);
        assert!(d.error.is_some(), "no display picked");
        d.update(Message::PlaceOther("DP-1".into()), &c);
        d.update(Message::PlaceSide(Side::LeftOf), &c);
        let Change::Edits(edits) = d.update(Message::Place, &c) else {
            panic!()
        };
        let pos = |x: i64, y: i64| -> toml_edit::Value {
            toml_edit::Value::Array([x, y].into_iter().collect())
        };
        assert_eq!(
            edits,
            vec![
                Edit::set(&["output", "Dell U27 DP-1", "position"], pos(0, 0)),
                Edit::set(&["output", "Dell U27 DP-2", "position"], pos(-1920, 0)),
            ]
        );
        d.update(Message::X("100".into()), &c);
        assert!(
            matches!(d.update(Message::SetPosition, &c), Change::None),
            "overlaps"
        );
    }
}
