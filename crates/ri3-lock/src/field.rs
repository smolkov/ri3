//! The password field, without a window: keys in, what to check out.

use ri3_ui::key::Key;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Typing,
    /// PAM is checking the password; keys are ignored.
    Checking,
    /// The last password was wrong.
    Wrong,
    /// The password was right; the lock is ending.
    Unlocking,
}

/// What a key asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    /// Check this password.
    Check(Zeroizing<String>),
}

pub struct Field {
    /// Overwritten when cleared and when dropped.
    password: Zeroizing<String>,
    pub status: Status,
    /// Guessed from the letters typed: an uppercase letter without
    /// `Shift`, or a lowercase one with it.
    pub caps_lock: bool,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            password: Zeroizing::new(String::new()),
            status: Status::Typing,
            caps_lock: false,
        }
    }
}

impl Field {
    /// The characters typed, shown as dots.
    pub fn len(&self) -> usize {
        self.password.chars().count()
    }

    pub fn key(&mut self, key: &Key, shift: bool) -> Outcome {
        if matches!(self.status, Status::Checking | Status::Unlocking) {
            return Outcome::None;
        }
        match key {
            Key::Text(t) => {
                if let Some(c) = t.chars().rev().find(|c| c.is_alphabetic())
                    && c.is_uppercase() != c.is_lowercase()
                {
                    self.caps_lock = c.is_uppercase() != shift;
                }
                self.status = Status::Typing;
                self.password.push_str(t);
            }
            Key::Backspace => {
                self.password.pop();
            }
            Key::Escape | Key::Clear | Key::DeleteWord => self.clear(),
            Key::Enter if self.password.is_empty() => {}
            Key::Enter => {
                self.status = Status::Checking;
                let password = Zeroizing::new(self.password.as_str().to_owned());
                self.clear();
                return Outcome::Check(password);
            }
            _ => {}
        }
        Outcome::None
    }

    /// PAM's answer.
    pub fn checked(&mut self, right: bool) {
        self.status = if right {
            Status::Unlocking
        } else {
            Status::Wrong
        };
    }

    fn clear(&mut self) {
        // Replacing drops (and so overwrites) the old buffer.
        self.password = Zeroizing::new(String::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_(f: &mut Field, s: &str) {
        for c in s.chars() {
            let shift = c.is_uppercase();
            assert_eq!(f.key(&Key::Text(c.to_string()), shift), Outcome::None);
        }
    }

    #[test]
    fn typing_editing_and_enter() {
        let mut f = Field::default();
        assert_eq!(f.key(&Key::Enter, false), Outcome::None, "empty: nothing");
        type_(&mut f, "secreX");
        f.key(&Key::Backspace, false);
        type_(&mut f, "t");
        assert_eq!(f.len(), 6);
        assert_eq!(
            f.key(&Key::Enter, false),
            Outcome::Check(Zeroizing::new("secret".into()))
        );
        assert_eq!(f.status, Status::Checking);
        assert_eq!(f.len(), 0);
    }

    #[test]
    fn keys_are_ignored_while_checking() {
        let mut f = Field::default();
        type_(&mut f, "pw");
        f.key(&Key::Enter, false);
        type_(&mut f, "more");
        assert_eq!(f.len(), 0);
        assert_eq!(f.key(&Key::Enter, false), Outcome::None);
    }

    #[test]
    fn a_wrong_password_then_typing_again() {
        let mut f = Field::default();
        type_(&mut f, "wrong");
        f.key(&Key::Enter, false);
        f.checked(false);
        assert_eq!(f.status, Status::Wrong);
        type_(&mut f, "r");
        assert_eq!(f.status, Status::Typing);
        f.key(&Key::Enter, false);
        f.checked(true);
        assert_eq!(f.status, Status::Unlocking);
        type_(&mut f, "x");
        assert_eq!(f.len(), 0, "no typing while unlocking");
    }

    #[test]
    fn escape_and_ctrl_u_clear() {
        let mut f = Field::default();
        for key in [Key::Escape, Key::Clear, Key::DeleteWord] {
            type_(&mut f, "abc");
            f.key(&key, false);
            assert_eq!(f.len(), 0, "{key:?}");
        }
    }

    #[test]
    fn caps_lock_is_guessed_from_letters() {
        let mut f = Field::default();
        f.key(&Key::Text("A".into()), false);
        assert!(f.caps_lock, "uppercase without Shift");
        f.key(&Key::Text("1".into()), false);
        assert!(f.caps_lock, "a digit changes nothing");
        f.key(&Key::Text("a".into()), true);
        assert!(f.caps_lock, "lowercase with Shift");
        f.key(&Key::Text("a".into()), false);
        assert!(!f.caps_lock);
        f.key(&Key::Text("A".into()), true);
        assert!(!f.caps_lock);
    }
}
