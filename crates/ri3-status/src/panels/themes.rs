//! The theme panel's list (`spec/panels.md#theme-panel`): every theme
//! with whether it is light or dark and its palette. Moving the
//! selection previews a theme on the real desktop; `Enter` keeps it,
//! `Escape` or a click outside goes back to the theme from before. No
//! window and no I/O here: keys go in, the lines to send come out.

use ri3_core::theme::{Entry, Role};
use ri3_ui::Key;
use ri3_ui::list::{Action, Candidate, List};
use ri3_ui::list_view::{Content, ROWS};

/// What a key or click asks of the panel's owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    /// Send this line to `ri3`, and keep the panel open.
    Preview(String),
    /// Send this line, then close the panel.
    Done(String),
    /// Close the panel; nothing was previewed.
    Close,
}

pub struct Themes {
    entries: Vec<Entry>,
    list: List,
    /// The theme in use when the panel opened.
    original: String,
    /// The theme shown now.
    shown: String,
}

impl Themes {
    /// The panel as it opens, with the current theme selected.
    pub fn new(entries: Vec<Entry>) -> Self {
        let candidates = entries
            .iter()
            .enumerate()
            .map(|(i, e)| Candidate {
                fields: vec![(e.name.clone(), 1)],
                // Kept in the list's order when scores tie.
                name: format!("{i:04}"),
                recent: None,
            })
            .collect();
        let mut list = List::new(candidates, ROWS);
        let current = entries.iter().position(|e| e.current);
        if let Some(i) = current {
            list.select(i);
        }
        let original = current
            .and_then(|i| entries.get(i))
            .map(|e| e.name.clone())
            .unwrap_or_default();
        Self {
            entries,
            list,
            shown: original.clone(),
            original,
        }
    }

    pub fn query(&self) -> &str {
        self.list.query()
    }

    pub fn key(&mut self, key: &Key) -> Outcome {
        match self.list.key(key) {
            Action::Close => self.leave(),
            Action::Activate(i) => self.keep(i),
            Action::None => self.preview(),
        }
    }

    /// A click on shown row `row` keeps that theme.
    pub fn click(&mut self, row: usize) -> Outcome {
        match self.list.click(row) {
            Action::Activate(i) => self.keep(i),
            _ => Outcome::None,
        }
    }

    pub fn scroll(&mut self, lines: i32) {
        self.list.scroll(lines);
    }

    /// The panel closes without `Enter`: back to the theme from before.
    pub fn leave(&mut self) -> Outcome {
        if self.shown == self.original || self.original.is_empty() {
            return Outcome::Close;
        }
        self.shown.clone_from(&self.original);
        Outcome::Done(format!("theme {}", self.original))
    }

    fn keep(&mut self, i: Option<usize>) -> Outcome {
        match i.and_then(|i| self.entries.get(i)) {
            Some(e) if e.usable() => {
                // Kept: leaving after this changes nothing.
                self.original.clone_from(&e.name);
                self.shown.clone_from(&e.name);
                Outcome::Done(format!("theme {} save", e.name))
            }
            _ => Outcome::None,
        }
    }

    /// Shows the selected theme, if it is another usable one.
    fn preview(&mut self) -> Outcome {
        let Some(e) = self
            .list
            .selected_candidate()
            .and_then(|i| self.entries.get(i))
        else {
            return Outcome::None;
        };
        if !e.usable() || e.name == self.shown {
            return Outcome::None;
        }
        self.shown.clone_from(&e.name);
        Outcome::Preview(format!("theme {}", e.name))
    }

    /// The rows shown: what each shows, and whether it is selected.
    pub fn rows(&self) -> Vec<(Content, bool)> {
        if self.list.matches().is_empty() {
            return vec![(Content::Message("No theme matches".into()), false)];
        }
        self.list
            .visible()
            .filter_map(|(i, selected)| {
                let e = self.entries.get(i)?;
                let mark = if e.name == self.original { " ✓" } else { "" };
                let description = match (&e.error, e.variant) {
                    (Some(err), _) => err.clone(),
                    (None, Some(v)) => v.to_string(),
                    (None, None) => String::new(),
                };
                let colours = e
                    .palette
                    .map(|p| Role::ALL.map(|r| p.get(r)).to_vec())
                    .unwrap_or_default();
                Some((
                    Content::Swatches {
                        name: format!("{}{mark}", e.name),
                        description,
                        colours,
                        dim: !e.usable(),
                    },
                    selected,
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> Vec<Entry> {
        let mut l = ri3_core::theme::list(None);
        for e in &mut l {
            e.current = e.name == "nord";
        }
        l.push(Entry {
            name: "broken".into(),
            builtin: false,
            variant: None,
            palette: None,
            error: Some("line 2: no".into()),
            current: false,
        });
        l
    }

    #[test]
    fn opens_on_the_current_theme_and_previews_as_it_moves() {
        let mut t = Themes::new(entries());
        let (row, selected) = t.rows().into_iter().find(|(_, s)| *s).unwrap();
        assert!(selected);
        assert!(matches!(row, Content::Swatches { ref name, .. } if name == "nord ✓"));
        assert_eq!(
            t.key(&Key::Down),
            Outcome::Preview("theme one-light".into())
        );
        assert_eq!(t.key(&Key::Up), Outcome::Preview("theme nord".into()));
        // Escape after moving away goes back.
        t.key(&Key::Down);
        assert_eq!(t.key(&Key::Escape), Outcome::Done("theme nord".into()));
        // Escape without a change only closes.
        let mut t = Themes::new(entries());
        assert_eq!(t.key(&Key::Escape), Outcome::Close);
    }

    #[test]
    fn enter_keeps_and_saves_and_broken_themes_are_skipped() {
        let mut t = Themes::new(entries());
        for c in "tokyo".chars() {
            t.key(&Key::Text(c.to_string()));
        }
        assert_eq!(
            t.key(&Key::Enter),
            Outcome::Done("theme tokyo-night save".into())
        );
        assert_eq!(t.leave(), Outcome::Close);

        let mut t = Themes::new(entries());
        t.key(&Key::Clear);
        for c in "broken".chars() {
            t.key(&Key::Text(c.to_string()));
        }
        assert_eq!(t.key(&Key::Enter), Outcome::None);
        let rows = t.rows();
        assert!(
            matches!(&rows[0].0, Content::Swatches { dim: true, description, .. } if description.contains("line 2"))
        );
    }
}
