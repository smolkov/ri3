//! Notices (RFC 0013, `spec/status-bar.md#notices`): which are shown,
//! their stacking and timers, with no I/O; `app.rs` gives each one a
//! layer surface in a corner of its output.

use std::time::Duration;

use iced::widget::{column, container, mouse_area, row, text};
use iced::{Background, Element, Length};
use ri3_core::notice::Level;
use ri3_core::theme::Theme;

/// The most notices shown at once; a new one removes the oldest.
pub const MAX: usize = 3;
/// A notice's width, in pixels.
pub const WIDTH: u32 = 360;
/// Space inside a notice, and between notices and the output's edge.
pub const PAD: f32 = 8.0;
/// Space between two notices.
pub const GAP: u32 = 6;
/// The coloured stripe on the left.
pub const STRIPE: f32 = 4.0;

/// One notice on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub id: u64,
    pub level: Level,
    pub text: String,
    pub output: String,
    /// How often the same text came; shown from 2.
    pub count: u32,
    /// The time it stays when it came; `None` until clicked.
    timeout: Option<Duration>,
    /// The time left.
    remaining: Option<Duration>,
    /// The pointer is on it: its timer waits.
    hovered: bool,
}

impl Shown {
    /// The first line, with the count when it came more than once.
    pub fn title(&self) -> String {
        let first = self.text.lines().next().unwrap_or_default();
        if self.count > 1 {
            format!("{first} ({})", self.count)
        } else {
            first.to_owned()
        }
    }

    /// The lines after the first.
    pub fn body(&self) -> impl Iterator<Item = &str> {
        self.text.lines().skip(1)
    }
}

/// What changed, for the surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Added(u64),
    /// Same text again: its count and timer changed, and it moved to the
    /// top.
    Repeated(u64),
    Removed(u64),
}

/// The notices shown, newest first.
#[derive(Debug, Default)]
pub struct Notices {
    list: Vec<Shown>,
    next: u64,
}

impl Notices {
    pub fn list(&self) -> &[Shown] {
        &self.list
    }

    pub fn get(&self, id: u64) -> Option<&Shown> {
        self.list.iter().find(|n| n.id == id)
    }

    /// Shows a notice for `timeout`, `None` until clicked. The same level
    /// and text as one shown restarts that one's timer and counts it.
    pub fn push(
        &mut self,
        level: Level,
        text: &str,
        output: &str,
        timeout: Option<Duration>,
    ) -> Vec<Change> {
        if let Some(i) = self
            .list
            .iter()
            .position(|n| n.level == level && n.text == text)
        {
            let mut n = self.list.remove(i);
            n.count += 1;
            n.timeout = timeout;
            n.remaining = timeout;
            let id = n.id;
            self.list.insert(0, n);
            return vec![Change::Repeated(id)];
        }
        let mut changes = Vec::new();
        while self.list.len() >= MAX {
            if let Some(old) = self.list.pop() {
                changes.push(Change::Removed(old.id));
            }
        }
        let id = self.next;
        self.next += 1;
        self.list.insert(
            0,
            Shown {
                id,
                level,
                text: text.to_owned(),
                output: output.to_owned(),
                count: 1,
                timeout,
                remaining: timeout,
                hovered: false,
            },
        );
        changes.push(Change::Added(id));
        changes
    }

    /// Time passed: notices whose time is up go. Returns their ids.
    pub fn tick(&mut self, passed: Duration) -> Vec<u64> {
        let mut gone = Vec::new();
        self.list.retain_mut(|n| {
            if n.hovered {
                return true;
            }
            let Some(left) = n.remaining else {
                return true;
            };
            match left.checked_sub(passed).filter(|l| !l.is_zero()) {
                Some(l) => {
                    n.remaining = Some(l);
                    true
                }
                None => {
                    gone.push(n.id);
                    false
                }
            }
        });
        gone
    }

    /// The pointer moved onto (`true`) or off a notice. Leaving gives it
    /// its whole time again, so it can be read to the end.
    pub fn hover(&mut self, id: u64, on: bool) {
        if let Some(n) = self.list.iter_mut().find(|n| n.id == id) {
            n.hovered = on;
            if !on {
                n.remaining = n.timeout;
            }
        }
    }

    /// A click closes a notice. False if it was gone already.
    pub fn close(&mut self, id: u64) -> bool {
        let before = self.list.len();
        self.list.retain(|n| n.id != id);
        self.list.len() != before
    }

    /// Notices on an output that went away.
    pub fn output_removed(&mut self, output: &str) -> Vec<u64> {
        let gone = self
            .list
            .iter()
            .filter(|n| n.output == output)
            .map(|n| n.id)
            .collect();
        self.list.retain(|n| n.output != output);
        gone
    }

    /// Whether a timer runs, so time must be counted.
    pub fn ticking(&self) -> bool {
        self.list
            .iter()
            .any(|n| !n.hovered && n.remaining.is_some())
    }

    /// How far notice `id` is from the corner: the heights of the newer
    /// notices on its output, with gaps.
    pub fn offset(&self, id: u64, height: impl Fn(&Shown) -> u32) -> u32 {
        let Some(me) = self.get(id) else {
            return 0;
        };
        self.list
            .iter()
            .take_while(|n| n.id != id)
            .filter(|n| n.output == me.output)
            .map(|n| height(n) + GAP)
            .sum()
    }
}

/// Breaks `text` into lines no wider than `max`, at spaces; a word
/// wider than `max` is broken where it must be. `width` measures text.
pub fn wrap(text: &str, max: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if width(&candidate) <= max {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // The word alone; broken if it is still too wide.
            for c in word.chars() {
                line.push(c);
                if width(&line) > max && line.chars().count() > 1 {
                    line.pop();
                    out.push(std::mem::take(&mut line));
                    line.push(c);
                }
            }
        }
        out.push(line);
    }
    out
}

/// The text of a notice as drawn: the title, then the body, wrapped.
pub struct Layout {
    pub title: Vec<String>,
    pub body: Vec<String>,
}

impl Layout {
    pub fn new(n: &Shown, font: iced::Font, size: f32) -> Self {
        let max = WIDTH as f32 - STRIPE - 3.0 * PAD - icon_width(font, size);
        let measure = |s: &str| ri3_ui::text::width(s, font, size);
        Self {
            title: wrap(&n.title(), max, measure),
            body: n.body().flat_map(|l| wrap(l, max, measure)).collect(),
        }
    }

    pub fn lines(&self) -> usize {
        self.title.len() + self.body.len()
    }

    /// The surface's height for text of `size` pixels.
    pub fn height(&self, size: f32) -> u32 {
        (2.0 * PAD + self.lines() as f32 * line_height(size)).ceil() as u32
    }
}

fn line_height(size: f32) -> f32 {
    (size * 1.3).ceil()
}

fn icon_width(font: iced::Font, size: f32) -> f32 {
    ri3_ui::text::width("✗", font, size).max(size * 0.8)
}

/// The mark before the title.
pub fn icon(level: Level) -> &'static str {
    match level {
        Level::Info => "✓",
        Level::Warning => "!",
        Level::Error => "✗",
    }
}

/// The colour of a level: `accent`, `warning` or `urgent`.
pub fn level_color(theme: &Theme, level: Level) -> ri3_core::theme::Rgba {
    match level {
        Level::Info => theme.accent,
        Level::Warning => theme.warning,
        Level::Error => theme.urgent,
    }
}

/// A notice: `surface` with a stripe in the level's colour; a click
/// closes it, the pointer on it holds its timer.
pub fn view<'a, M: Clone + 'a>(
    n: &Shown,
    theme: &Theme,
    font: iced::Font,
    size: f32,
    close: M,
    hover: impl Fn(bool) -> M,
) -> Element<'a, M> {
    let color = ri3_ui::color;
    let layout = Layout::new(n, font, size);
    let lh = line_height(size);
    let line = |s: String, c| {
        text(s)
            .font(font)
            .size(size)
            .color(color(c))
            .height(Length::Fixed(lh))
            .wrapping(text::Wrapping::None)
    };
    let mut lines = column![];
    for t in layout.title {
        lines = lines.push(line(t, theme.text));
    }
    for b in layout.body {
        lines = lines.push(line(b, theme.text_muted));
    }
    let level = level_color(theme, n.level);
    let stripe = container(text(""))
        .width(Length::Fixed(STRIPE))
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(color(level))),
            ..container::Style::default()
        });
    let icon = text(icon(n.level))
        .font(font)
        .size(size)
        .color(color(level))
        .width(Length::Fixed(icon_width(font, size)))
        .height(Length::Fixed(lh));
    let content = row![
        stripe,
        container(row![icon, lines].spacing(PAD)).padding(PAD)
    ];
    let bg = color(theme.surface);
    let body = container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            ..container::Style::default()
        });
    mouse_area(body)
        .on_press(close)
        .on_enter(hover(true))
        .on_exit(hover(false))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const S3: Duration = Duration::from_secs(3);

    fn added(changes: &[Change]) -> u64 {
        match changes.last() {
            Some(Change::Added(id)) => *id,
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn newest_on_top_at_most_three() {
        let mut n = Notices::default();
        let a = added(&n.push(Level::Info, "a", "DP-1", Some(S3)));
        let b = added(&n.push(Level::Info, "b", "DP-1", Some(S3)));
        let c = added(&n.push(Level::Info, "c", "DP-1", Some(S3)));
        let changes = n.push(Level::Info, "d", "DP-1", Some(S3));
        assert_eq!(changes[0], Change::Removed(a));
        let d = added(&changes);
        let ids: Vec<u64> = n.list().iter().map(|s| s.id).collect();
        assert_eq!(ids, [d, c, b]);
    }

    #[test]
    fn the_same_text_counts_and_restarts_its_timer() {
        let mut n = Notices::default();
        let a = added(&n.push(Level::Info, "Config reloaded", "DP-1", Some(S3)));
        let b = added(&n.push(Level::Info, "other", "DP-1", Some(S3)));
        assert!(n.tick(Duration::from_secs(2)).is_empty());
        assert_eq!(
            n.push(Level::Info, "Config reloaded", "DP-1", Some(S3)),
            [Change::Repeated(a)]
        );
        assert_eq!(n.list()[0].id, a);
        assert_eq!(n.list()[0].title(), "Config reloaded (2)");
        // `b` runs out first; `a` has its full time again.
        assert_eq!(n.tick(Duration::from_secs(1)), [b]);
        assert!(n.tick(Duration::from_secs(1)).is_empty());
        assert_eq!(n.tick(Duration::from_secs(1)), [a]);
        // The same text at another level is another notice.
        n.push(Level::Info, "x", "DP-1", Some(S3));
        assert!(matches!(
            n.push(Level::Error, "x", "DP-1", None)[..],
            [Change::Added(_)]
        ));
    }

    #[test]
    fn errors_stay_until_clicked_and_hovering_holds_the_timer() {
        let mut n = Notices::default();
        let e = added(&n.push(Level::Error, "bad", "DP-1", None));
        assert!(!n.ticking());
        assert!(n.tick(Duration::from_secs(3600)).is_empty());
        assert!(n.close(e));
        assert!(!n.close(e));

        let i = added(&n.push(Level::Info, "hi", "DP-1", Some(S3)));
        assert!(n.ticking());
        n.hover(i, true);
        assert!(!n.ticking());
        assert!(n.tick(Duration::from_secs(10)).is_empty());
        n.tick(Duration::from_secs(2));
        n.hover(i, false);
        assert!(n.tick(Duration::from_secs(2)).is_empty());
        assert_eq!(n.tick(Duration::from_secs(1)), [i]);
    }

    #[test]
    fn offsets_stack_per_output() {
        let mut n = Notices::default();
        let a = added(&n.push(Level::Info, "a", "DP-1", None));
        let b = added(&n.push(Level::Info, "b", "HDMI-A-1", None));
        let c = added(&n.push(Level::Info, "c", "DP-1", None));
        let h = |_: &Shown| 40;
        assert_eq!(n.offset(c, h), 0);
        assert_eq!(n.offset(b, h), 0);
        assert_eq!(n.offset(a, h), 40 + GAP);
        assert_eq!(n.output_removed("DP-1"), [c, a]);
        assert_eq!(n.list().len(), 1);
    }

    #[test]
    fn wrapping_at_spaces_and_inside_long_words() {
        // Each character is 10 pixels wide.
        let w = |s: &str| s.chars().count() as f32 * 10.0;
        assert_eq!(wrap("one two three", 70.0, w), ["one two", "three"]);
        assert_eq!(wrap("abcdefghij", 40.0, w), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a\n\nb", 40.0, w), ["a", "", "b"]);
        assert_eq!(wrap("", 40.0, w), [""]);
    }

    #[test]
    fn title_and_body() {
        let mut n = Notices::default();
        n.push(
            Level::Error,
            "Config not reloaded\nline 12: x",
            "DP-1",
            None,
        );
        let s = &n.list()[0];
        assert_eq!(s.title(), "Config not reloaded");
        assert_eq!(s.body().collect::<Vec<_>>(), ["line 12: x"]);
    }
}
