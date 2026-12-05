//! Key combinations, as written in the config: `Mod+Shift+q`.

use std::fmt;

/// A set of modifier keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(1);
    pub const CTRL: Self = Self(2);
    pub const ALT: Self = Self(4);
    pub const SUPER: Self = Self(8);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Parses one modifier name, such as `Super` or `ctrl`.
    pub fn parse_one(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "shift" => Some(Self::SHIFT),
            "ctrl" | "control" => Some(Self::CTRL),
            "alt" | "mod1" => Some(Self::ALT),
            "super" | "mod4" | "logo" => Some(Self::SUPER),
            _ => None,
        }
    }
}

impl fmt::Display for Modifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = [
            (Self::SUPER, "Super"),
            (Self::CTRL, "Ctrl"),
            (Self::ALT, "Alt"),
            (Self::SHIFT, "Shift"),
        ];
        let mut first = true;
        for (m, name) in names {
            if self.contains(m) {
                if !first {
                    f.write_str("+")?;
                }
                f.write_str(name)?;
                first = false;
            }
        }
        Ok(())
    }
}

/// The key of a combination, without modifiers.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// A digit `0`–`9`. Matched by the physical number-row key, so it works
    /// with `Shift` and on layouts where that key types something else.
    Digit(u8),
    /// An XKB key symbol name, in lower case: `return`, `p`, `xf86audiomute`.
    Sym(String),
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Digit(d) => write!(f, "{d}"),
            Self::Sym(s) => f.write_str(s),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyCombo {
    pub mods: Modifiers,
    pub key: Key,
    /// Runs when the key is let go, not when it is pressed.
    pub release: bool,
}

impl KeyCombo {
    /// Parses `Mod+Shift+q` or `--release Mod+x`. `Mod` means `modifier`.
    pub fn parse(text: &str, modifier: Modifiers) -> Result<Self, String> {
        let (release, combo) = match text.trim().strip_prefix("--release") {
            Some(rest) => (true, rest.trim()),
            None => (false, text.trim()),
        };
        let parts: Vec<&str> = combo.split('+').map(str::trim).collect();
        let (key, mod_names) = parts.split_last().expect("split gives one part");
        if key.is_empty() {
            return Err(format!("`{text}` has no key after the modifiers"));
        }
        let mut mods = Modifiers::NONE;
        for name in mod_names {
            let m = if name.eq_ignore_ascii_case("mod") {
                modifier
            } else {
                Modifiers::parse_one(name).ok_or_else(|| {
                    format!("unknown modifier `{name}`; use Mod, Super, Shift, Ctrl or Alt")
                })?
            };
            mods = mods.with(m);
        }
        let key = match key.as_bytes() {
            [d @ b'0'..=b'9'] => Key::Digit(d - b'0'),
            _ => Key::Sym(key.to_ascii_lowercase()),
        };
        Ok(Self { mods, key, release })
    }
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.release {
            f.write_str("--release ")?;
        }
        if !self.mods.is_empty() {
            write!(f, "{}+", self.mods)?;
        }
        write!(f, "{}", self.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_means_the_configured_modifier() {
        let c = KeyCombo::parse("Mod+Shift+Q", Modifiers::SUPER).unwrap();
        assert_eq!(c.mods, Modifiers::SUPER.with(Modifiers::SHIFT));
        assert_eq!(c.key, Key::Sym("q".into()));
        assert_eq!(c.to_string(), "Super+Shift+q");
        let alt = KeyCombo::parse("Mod+Return", Modifiers::ALT).unwrap();
        assert_eq!(alt.to_string(), "Alt+return");
    }

    #[test]
    fn digits_and_release() {
        let c = KeyCombo::parse("--release Mod+0", Modifiers::SUPER).unwrap();
        assert!(c.release);
        assert_eq!(c.key, Key::Digit(0));
        assert_eq!(c.to_string(), "--release Super+0");
    }

    #[test]
    fn same_combo_written_differently_is_equal() {
        let a = KeyCombo::parse("Mod+Shift+h", Modifiers::SUPER).unwrap();
        let b = KeyCombo::parse("shift+super+H", Modifiers::SUPER).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn bad_combos() {
        assert!(KeyCombo::parse("Mod+", Modifiers::SUPER).is_err());
        assert_eq!(
            KeyCombo::parse("Hyper+x", Modifiers::SUPER).unwrap_err(),
            "unknown modifier `Hyper`; use Mod, Super, Shift, Ctrl or Alt"
        );
    }
}
