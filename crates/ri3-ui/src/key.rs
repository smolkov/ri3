//! The keys ri3's panels and lists react to, from iced's key events.

/// A key a panel reacts to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
    Tab {
        back: bool,
    },
    /// Also `Ctrl+p`.
    Up,
    /// Also `Ctrl+n`.
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Backspace,
    /// `Ctrl+w` or `Ctrl+Backspace`: delete the word before the cursor.
    DeleteWord,
    /// `Ctrl+u`: delete all that is typed.
    Clear,
    /// Text typed, such as a letter of a password.
    Text(String),
}

impl Key {
    /// The panel key for an iced key press.
    pub fn from_iced(
        key: &iced::keyboard::Key,
        modifiers: iced::keyboard::Modifiers,
        text: Option<&str>,
    ) -> Option<Self> {
        use iced::keyboard::key::Named;
        let ctrl = modifiers.control();
        Some(match key {
            iced::keyboard::Key::Named(named) => match named {
                Named::Escape => Self::Escape,
                Named::Enter => Self::Enter,
                Named::Tab => Self::Tab {
                    back: modifiers.shift(),
                },
                Named::ArrowUp => Self::Up,
                Named::ArrowDown => Self::Down,
                Named::ArrowLeft => Self::Left,
                Named::ArrowRight => Self::Right,
                Named::PageUp => Self::PageUp,
                Named::PageDown => Self::PageDown,
                Named::Backspace if ctrl => Self::DeleteWord,
                Named::Backspace => Self::Backspace,
                Named::Space if ctrl || modifiers.alt() || modifiers.logo() => return None,
                Named::Space => Self::Text(" ".into()),
                _ => return None,
            },
            iced::keyboard::Key::Character(c) if ctrl && !modifiers.alt() => {
                match c.to_lowercase().as_str() {
                    "p" => Self::Up,
                    "n" => Self::Down,
                    "w" => Self::DeleteWord,
                    "u" => Self::Clear,
                    _ => return None,
                }
            }
            _ if ctrl || modifiers.alt() || modifiers.logo() => return None,
            _ => Self::Text(
                text.filter(|t| !t.chars().any(char::is_control))?
                    .to_owned(),
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::{Key as K, Modifiers, key::Named};

    #[test]
    fn keys_from_iced() {
        let none = Modifiers::empty();
        assert_eq!(
            Key::from_iced(&K::Named(Named::Tab), Modifiers::SHIFT, None),
            Some(Key::Tab { back: true })
        );
        assert_eq!(
            Key::from_iced(&K::Character("m".into()), none, Some("m")),
            Some(Key::Text("m".into()))
        );
        assert_eq!(
            Key::from_iced(&K::Character("c".into()), Modifiers::CTRL, Some("c")),
            None
        );
        assert_eq!(
            Key::from_iced(&K::Named(Named::PageDown), none, None),
            Some(Key::PageDown)
        );
    }

    #[test]
    fn ctrl_keys_edit_and_move() {
        let ctrl = Modifiers::CTRL;
        let k = |c: &str| Key::from_iced(&K::Character(c.into()), ctrl, Some("\u{17}"));
        assert_eq!(k("w"), Some(Key::DeleteWord));
        assert_eq!(k("u"), Some(Key::Clear));
        assert_eq!(k("p"), Some(Key::Up));
        assert_eq!(k("n"), Some(Key::Down));
        assert_eq!(
            Key::from_iced(&K::Named(Named::Backspace), ctrl, None),
            Some(Key::DeleteWord)
        );
        // A control character typed is not text.
        assert_eq!(
            Key::from_iced(&K::Character("x".into()), Modifiers::empty(), Some("\u{8}")),
            None
        );
    }
}
