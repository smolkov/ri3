//! A filtered list with a query field: the runner's, the command
//! panel's and the theme panel's (`spec/panels.md`).
//!
//! The query is matched fuzzily and smart-case against each candidate's
//! fields; every word of it must match. Recent candidates come first.
//! This module has no window: it turns [`Key`]s into a new state and
//! tells the caller what to start.

use std::cmp::Reverse;

use nucleo_matcher::pattern::{Atom, AtomKind, CaseMatching, Normalization};
use nucleo_matcher::{Config, Matcher, Utf32String};

use crate::key::Key;

/// How many rows `Page Up` and `Page Down` move by.
pub const PAGE: usize = 10;

/// Something the list shows and filters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    /// The texts the query is matched against, each with its weight: the
    /// best field's score, times its weight, counts.
    pub fields: Vec<(String, u32)>,
    /// What candidates with the same score are sorted by, ignoring case.
    pub name: String,
    /// Place in the recent list, 0 the most recent.
    pub recent: Option<usize>,
}

/// What a key or click asks of the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// Start this candidate, by its index in the list given to
    /// [`List::new`]; `None` when nothing matches the query.
    Activate(Option<usize>),
    Close,
}

struct Prepared {
    fields: Vec<(Utf32String, u32)>,
    name: String,
    recent: Option<usize>,
}

pub struct List {
    candidates: Vec<Prepared>,
    query: String,
    /// Indices of the candidates that match, in the order shown.
    matches: Vec<usize>,
    selected: usize,
    /// The first match shown.
    first: usize,
    /// How many rows are shown at most.
    rows: usize,
    matcher: Matcher,
}

impl List {
    /// A list of `candidates` that shows up to `rows` rows.
    pub fn new(candidates: Vec<Candidate>, rows: usize) -> Self {
        let candidates = candidates
            .into_iter()
            .map(|c| Prepared {
                fields: c
                    .fields
                    .into_iter()
                    .map(|(t, w)| (Utf32String::from(t.as_str()), w))
                    .collect(),
                name: c.name.to_lowercase(),
                recent: c.recent,
            })
            .collect();
        // A match at the start of a field scores higher, so `workspace`
        // finds `workspace` before `move container to workspace`.
        let mut config = Config::DEFAULT;
        config.prefer_prefix = true;
        let mut list = Self {
            candidates,
            query: String::new(),
            matches: Vec::new(),
            selected: 0,
            first: 0,
            rows: rows.max(1),
            matcher: Matcher::new(config),
        };
        list.filter();
        list
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Replaces the query, as if it had been typed.
    pub fn set_query(&mut self, query: &str) {
        self.edit(|q| query.clone_into(q));
    }

    /// The matches, in the order shown, as indices into the candidates.
    pub fn matches(&self) -> &[usize] {
        &self.matches
    }

    /// Position of the selected row among the matches.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The rows shown: (candidate index, selected).
    pub fn visible(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        self.matches
            .iter()
            .enumerate()
            .skip(self.first)
            .take(self.rows)
            .map(|(i, &c)| (c, i == self.selected))
    }

    /// The selected candidate, by its index in the list given to
    /// [`List::new`].
    pub fn selected_candidate(&self) -> Option<usize> {
        self.matches.get(self.selected).copied()
    }

    /// Selects `candidate` if it matches, and scrolls to it.
    pub fn select(&mut self, candidate: usize) {
        if let Some(i) = self.matches.iter().position(|&c| c == candidate) {
            self.selected = i;
            self.show_selected();
        }
    }

    /// How many rows are shown.
    pub fn shown(&self) -> usize {
        self.matches.len().saturating_sub(self.first).min(self.rows)
    }

    pub fn key(&mut self, key: &Key) -> Action {
        match key {
            Key::Escape => return Action::Close,
            Key::Enter => return Action::Activate(self.matches.get(self.selected).copied()),
            Key::Up | Key::Tab { back: true } => self.step(-1),
            Key::Down | Key::Tab { back: false } => self.step(1),
            Key::PageUp => self.page(false),
            Key::PageDown => self.page(true),
            Key::Text(t) => self.edit(|q| q.push_str(t)),
            Key::Backspace => self.edit(|q| {
                q.pop();
            }),
            Key::DeleteWord => self.edit(|q| {
                let kept = q.trim_end().trim_end_matches(|c: char| !c.is_whitespace());
                q.truncate(kept.len());
            }),
            Key::Clear => self.edit(String::clear),
            Key::Left | Key::Right => {}
        }
        Action::None
    }

    /// A click on shown row `row`.
    pub fn click(&self, row: usize) -> Action {
        match self.matches.get(self.first + row) {
            Some(&c) => Action::Activate(Some(c)),
            None => Action::None,
        }
    }

    /// The mouse wheel: `lines` down (negative: up). The selection stays.
    pub fn scroll(&mut self, lines: i32) {
        let max = self.matches.len().saturating_sub(self.rows);
        let first = self.first.saturating_add_signed(lines as isize);
        self.first = first.min(max);
    }

    fn edit(&mut self, f: impl FnOnce(&mut String)) {
        let before = self.query.clone();
        f(&mut self.query);
        if self.query != before {
            self.filter();
        }
    }

    /// Moves the selection by one, wrapping.
    fn step(&mut self, by: isize) {
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + by).rem_euclid(n as isize) as usize;
        self.show_selected();
    }

    fn page(&mut self, down: bool) {
        let last = self.matches.len().saturating_sub(1);
        self.selected = if down {
            (self.selected + PAGE).min(last)
        } else {
            self.selected.saturating_sub(PAGE)
        };
        self.show_selected();
    }

    /// Scrolls so the selection is shown.
    fn show_selected(&mut self) {
        if self.selected < self.first {
            self.first = self.selected;
        } else if self.selected >= self.first + self.rows {
            self.first = self.selected + 1 - self.rows;
        }
    }

    /// Matches and orders the candidates for the query; the selection
    /// goes back to the first row.
    fn filter(&mut self) {
        self.selected = 0;
        self.first = 0;
        let atoms: Vec<Atom> = self
            .query
            .split_whitespace()
            .map(|w| {
                Atom::new(
                    w,
                    CaseMatching::Smart,
                    Normalization::Smart,
                    AtomKind::Fuzzy,
                    false,
                )
            })
            .collect();
        let mut scored: Vec<(usize, u32)> = Vec::new();
        for (i, c) in self.candidates.iter().enumerate() {
            if let Some(s) = score(&mut self.matcher, c, &atoms) {
                scored.push((i, s));
            }
        }
        let cs = &self.candidates;
        scored.sort_by(|&(a, sa), &(b, sb)| {
            let (ca, cb) = (&cs[a], &cs[b]);
            // Recent ones first, in recent order: `None` sorts last.
            let recent = |c: &Prepared| c.recent.map_or((1, 0), |r| (0, r));
            recent(ca)
                .cmp(&recent(cb))
                .then(Reverse(sa).cmp(&Reverse(sb)))
                .then_with(|| ca.name.cmp(&cb.name))
                .then(a.cmp(&b))
        });
        self.matches = scored.into_iter().map(|(i, _)| i).collect();
    }
}

/// The candidate's score for the query's words, or `None` when a word
/// matches none of its fields. No words: every candidate, score 0.
fn score(matcher: &mut Matcher, c: &Prepared, atoms: &[Atom]) -> Option<u32> {
    let mut total = 0;
    for atom in atoms {
        let best = c
            .fields
            .iter()
            .filter_map(|(text, weight)| {
                atom.score(text.slice(..), matcher)
                    .map(|s| u32::from(s) * weight)
            })
            .max()?;
        total += best;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, generic: &str, recent: Option<usize>) -> Candidate {
        Candidate {
            fields: vec![(name.into(), 2), (generic.into(), 1)],
            name: name.into(),
            recent,
        }
    }

    fn list() -> List {
        List::new(
            vec![
                app("Firefox", "Web Browser", None),
                app("files", "File Manager", None),
                app("Calculator", "Calculator", Some(1)),
                app("Foot", "Terminal", Some(0)),
                app("Firefly", "Note taking", None),
            ],
            3,
        )
    }

    fn type_(l: &mut List, text: &str) {
        for c in text.chars() {
            l.key(&Key::Text(c.to_string()));
        }
    }

    #[test]
    fn empty_query_lists_recent_then_by_name() {
        let l = list();
        // Foot, Calculator (recent), then files, Firefly, Firefox.
        assert_eq!(l.matches(), [3, 2, 1, 4, 0]);
        assert_eq!(
            l.visible().collect::<Vec<_>>(),
            [(3, true), (2, false), (1, false)]
        );
        assert_eq!(l.shown(), 3);
    }

    #[test]
    fn every_word_must_match_and_recent_ones_come_first() {
        let mut l = list();
        type_(&mut l, "fi");
        // Foot does not match `fi`; the rest by score then name.
        assert!(!l.matches().contains(&3));
        assert!(!l.matches().contains(&2));
        type_(&mut l, " web");
        assert_eq!(l.matches(), [0]);
        l.key(&Key::Clear);
        type_(&mut l, "t");
        // Foot (recent) and Calculator (recent) first, in recent order.
        assert_eq!(&l.matches()[..2], [3, 2]);
    }

    #[test]
    fn name_counts_double() {
        let mut l = List::new(
            vec![
                app("Something", "term", None),
                app("term", "Something", None),
            ],
            10,
        );
        type_(&mut l, "term");
        assert_eq!(l.matches(), [1, 0]);
    }

    #[test]
    fn a_match_at_the_start_counts_more() {
        let mut l = List::new(
            vec![
                app("move container to workspace", "", None),
                app("workspace", "", None),
            ],
            10,
        );
        type_(&mut l, "workspace");
        assert_eq!(l.matches(), [1, 0]);
    }

    #[test]
    fn smart_case() {
        let mut l = List::new(vec![app("Alpha", "", None), app("alpha", "", None)], 10);
        type_(&mut l, "A");
        // Upper case matches only upper case.
        assert_eq!(l.matches(), [0]);
        l.key(&Key::Backspace);
        type_(&mut l, "a");
        assert_eq!(l.matches().len(), 2);
    }

    #[test]
    fn query_editing() {
        let mut l = list();
        type_(&mut l, "web brow");
        l.key(&Key::DeleteWord);
        assert_eq!(l.query(), "web ");
        l.key(&Key::DeleteWord);
        assert_eq!(l.query(), "");
        type_(&mut l, "ab  ");
        l.key(&Key::DeleteWord);
        assert_eq!(l.query(), "");
        type_(&mut l, "abc");
        l.key(&Key::Backspace);
        assert_eq!(l.query(), "ab");
        l.key(&Key::Clear);
        assert_eq!(l.query(), "");
        l.key(&Key::Backspace);
        assert_eq!(l.query(), "");
        l.set_query("web");
        assert_eq!(l.matches(), [0]);
    }

    #[test]
    fn selection_wraps_and_resets_on_query_change() {
        let mut l = list();
        l.key(&Key::Up);
        assert_eq!(l.selected(), 4);
        l.key(&Key::Tab { back: false });
        assert_eq!(l.selected(), 0);
        l.key(&Key::Down);
        l.key(&Key::Tab { back: true });
        l.key(&Key::Down);
        assert_eq!(l.selected(), 1);
        assert_eq!(l.key(&Key::Enter), Action::Activate(Some(2)));
        type_(&mut l, "f");
        assert_eq!(l.selected(), 0);
        assert_eq!(l.key(&Key::Escape), Action::Close);
        assert_eq!(l.key(&Key::Left), Action::None);
    }

    #[test]
    fn scrolling_keeps_the_selection_in_view() {
        let mut l = list();
        l.key(&Key::Down);
        l.key(&Key::Down);
        l.key(&Key::Down);
        // Row 3 is selected; rows 1 to 3 are shown.
        assert_eq!(l.visible().map(|(c, _)| c).collect::<Vec<_>>(), [2, 1, 4]);
        assert_eq!(l.visible().filter(|&(_, s)| s).count(), 1);
        // Wrapping to the top scrolls back.
        l.key(&Key::Down);
        l.key(&Key::Down);
        assert_eq!(l.selected(), 0);
        assert_eq!(l.visible().next(), Some((3, true)));
        // Pages stop at the ends.
        l.key(&Key::PageDown);
        assert_eq!(l.selected(), 4);
        assert_eq!(l.visible().last(), Some((0, true)));
        l.key(&Key::PageUp);
        assert_eq!(l.selected(), 0);
    }

    #[test]
    fn wheel_and_clicks() {
        let mut l = list();
        l.scroll(1);
        assert_eq!(l.visible().next(), Some((2, false)));
        l.scroll(10);
        assert_eq!(l.visible().map(|(c, _)| c).collect::<Vec<_>>(), [1, 4, 0]);
        assert_eq!(l.click(2), Action::Activate(Some(0)));
        assert_eq!(l.click(3), Action::None);
        l.scroll(-10);
        assert_eq!(l.click(0), Action::Activate(Some(3)));
    }

    #[test]
    fn no_match_activates_nothing() {
        let mut l = list();
        type_(&mut l, "zzz");
        assert!(l.matches().is_empty());
        assert_eq!(l.shown(), 0);
        assert_eq!(l.key(&Key::Down), Action::None);
        assert_eq!(l.key(&Key::Enter), Action::Activate(None));
    }
}
