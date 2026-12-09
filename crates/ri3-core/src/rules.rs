//! Window rules: `[[window]]` in the config, and the built-in ones.
//!
//! A rule matches a new window by app id, title, or for Xwayland class
//! and instance, and decides whether it floats, its size and place, its
//! border and workspace. See `spec/window-management.md`, "Window rules".

use regex::Regex;

use crate::tree::{BorderStyle, Placement, Position, Size2, WindowId};

/// A regular expression from the config, matched anywhere in the value.
#[derive(Clone, Debug)]
pub struct Pattern(Regex);

impl Pattern {
    pub fn new(text: &str) -> Result<Self, String> {
        Regex::new(text)
            .map(Self)
            .map_err(|e| format!("invalid regular expression `{text}`: {e}"))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    fn is_match(&self, value: &str) -> bool {
        self.0.is_match(value)
    }
}

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for Pattern {}

/// What a rule sets; `None` leaves a key to the rules before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    pub floating: Option<bool>,
    pub focus: Option<bool>,
    pub size: Option<Size2>,
    pub position: Option<Position>,
    pub border: Option<BorderStyle>,
    pub workspace: Option<u8>,
}

impl Actions {
    /// `later`'s keys win, key by key.
    fn merge(&mut self, later: &Self) {
        self.floating = later.floating.or(self.floating);
        self.focus = later.focus.or(self.focus);
        self.size = later.size.or(self.size);
        self.position = later.position.or(self.position);
        self.border = later.border.or(self.border);
        self.workspace = later.workspace.or(self.workspace);
    }
}

/// One `[[window]]` table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub app_id: Option<Pattern>,
    pub title: Option<Pattern>,
    pub class: Option<Pattern>,
    pub instance: Option<Pattern>,
    pub actions: Actions,
}

/// What is known about a new window when it maps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewWindow<'a> {
    pub app_id: &'a str,
    pub title: &'a str,
    /// Xwayland `WM_CLASS` class and instance; `None` for Wayland windows,
    /// which `class` and `instance` never match.
    pub class: Option<&'a str>,
    pub instance: Option<&'a str>,
    /// Its `xdg_toplevel` parent.
    pub parent: Option<WindowId>,
    /// Its minimum and maximum size are the same: it cannot be resized.
    pub fixed_size: bool,
    /// It said it is a modal dialog (`xdg-dialog-v1`).
    pub modal: bool,
    /// The size it asked for, such as its minimum size.
    pub preferred: Option<(i32, i32)>,
}

/// What `[[startup]]` says about the first window of a program it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub workspace: Option<u8>,
    pub floating: bool,
}

impl Rule {
    /// Whether every match key the rule has matches `w`. A rule with no
    /// match key matches nothing.
    pub fn matches(&self, w: &NewWindow) -> bool {
        let keys = [
            (&self.app_id, Some(w.app_id)),
            (&self.title, Some(w.title)),
            (&self.class, w.class),
            (&self.instance, w.instance),
        ];
        let mut any = false;
        for (pattern, value) in keys {
            if let Some(p) = pattern {
                any = true;
                if !value.is_some_and(|v| p.is_match(v)) {
                    return false;
                }
            }
        }
        any
    }
}

/// `ri3`'s own rules, before `dialogs` and the user's: the settings window
/// and password prompts float, centred; prompts take the focus and, as the
/// dialogs they are, the border style `dialogs` holds.
pub fn built_in(dialogs: Option<BorderStyle>) -> Vec<Rule> {
    let prompt = Actions {
        floating: Some(true),
        border: dialogs,
        focus: Some(true),
        position: Some(Position::Center),
        ..Actions::default()
    };
    let settings = Actions {
        floating: Some(true),
        size: Some([crate::tree::Length::Px(900), crate::tree::Length::Px(640)]),
        position: Some(Position::Center),
        ..Actions::default()
    };
    let p = |s: &str| Pattern::new(s).ok();
    vec![
        Rule {
            app_id: p("^ri3-settings$"),
            actions: settings,
            ..Rule::default()
        },
        Rule {
            app_id: p("^gcr-prompter$"),
            actions: prompt.clone(),
            ..Rule::default()
        },
        Rule {
            app_id: p("^pinentry"),
            actions: prompt.clone(),
            ..Rule::default()
        },
        Rule {
            class: p("^Pinentry"),
            actions: prompt.clone(),
            ..Rule::default()
        },
        Rule {
            app_id: p("^firefox$"),
            title: p("^Password Required"),
            actions: prompt,
            ..Rule::default()
        },
    ]
}

impl NewWindow<'_> {
    /// A dialog: it has a parent, is modal, or cannot be resized.
    pub const fn is_dialog(&self) -> bool {
        self.parent.is_some() || self.modal || self.fixed_size
    }
}

/// Where a new window opens. What decides, the last one that sets a key
/// winning: the built-in rules, then `dialogs` (a dialog floats, with the
/// border style `dialogs` holds; `None` when `[floating] dialogs` is off),
/// then the user's `rules` in file order, then the `[[startup]]` entry
/// that started it.
pub fn placement(
    rules: &[Rule],
    dialogs: Option<BorderStyle>,
    w: &NewWindow,
    launch: Option<Launch>,
) -> Placement {
    let mut a = Actions::default();
    for rule in built_in(dialogs).iter().filter(|r| r.matches(w)) {
        a.merge(&rule.actions);
    }
    if let Some(border) = dialogs
        && w.is_dialog()
    {
        a.merge(&Actions {
            floating: Some(true),
            border: Some(border),
            ..Actions::default()
        });
    }
    for rule in rules.iter().filter(|r| r.matches(w)) {
        a.merge(&rule.actions);
    }
    if let Some(l) = launch {
        a.merge(&Actions {
            floating: l.floating.then_some(true),
            workspace: l.workspace,
            ..Actions::default()
        });
    }
    Placement {
        floating: a.floating.unwrap_or(false),
        size: a.size,
        position: a.position.unwrap_or_default(),
        border: a.border,
        workspace: a.workspace,
        focus: a.focus.unwrap_or(false),
        parent: w.parent,
        preferred: w.preferred,
        min_size: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Length;

    /// `[floating] dialogs` on, with its default border.
    const D: Option<BorderStyle> = Some(BorderStyle::None);

    fn window<'a>(app_id: &'a str, title: &'a str) -> NewWindow<'a> {
        NewWindow {
            app_id,
            title,
            ..NewWindow::default()
        }
    }

    fn rule(app_id: &str, actions: Actions) -> Rule {
        Rule {
            app_id: Pattern::new(app_id).ok(),
            actions,
            ..Rule::default()
        }
    }

    fn floats() -> Actions {
        Actions {
            floating: Some(true),
            ..Actions::default()
        }
    }

    #[test]
    fn patterns_match_anywhere_and_every_key_must_match() {
        let r = Rule {
            app_id: Pattern::new("fox").ok(),
            title: Pattern::new("^Library$").ok(),
            ..Rule::default()
        };
        assert!(r.matches(&window("firefox", "Library")));
        assert!(!r.matches(&window("firefox", "Library - Mozilla")));
        assert!(
            !Rule::default().matches(&window("a", "b")),
            "no keys: no match"
        );
        let class = Rule {
            class: Pattern::new(".*").ok(),
            ..Rule::default()
        };
        assert!(
            !class.matches(&window("a", "b")),
            "class never matches Wayland"
        );
        assert!(Pattern::new("(").is_err());
    }

    #[test]
    fn later_rules_win_key_by_key() {
        let rules = [
            rule(
                "^foot$",
                Actions {
                    floating: Some(true),
                    workspace: Some(3),
                    ..Actions::default()
                },
            ),
            rule(
                "foot",
                Actions {
                    workspace: Some(4),
                    border: Some(BorderStyle::None),
                    ..Actions::default()
                },
            ),
        ];
        let p = placement(&rules, D, &window("foot", ""), None);
        assert!(p.floating);
        assert_eq!(p.workspace, Some(4));
        assert_eq!(p.border, Some(BorderStyle::None));
        let p = placement(&rules, D, &window("kitty", ""), None);
        assert_eq!(p, Placement::default());
    }

    #[test]
    fn built_in_rules_float_settings_and_prompts() {
        let p = placement(&[], D, &window("ri3-settings", "Settings"), None);
        assert!(p.floating);
        assert!(!p.focus);
        assert_eq!(p.size, Some([Length::Px(900), Length::Px(640)]));
        for w in [
            window("gcr-prompter", "Unlock Keyring"),
            window("pinentry-gnome3", ""),
            window("firefox", "Password Required - Mozilla Firefox"),
            NewWindow {
                class: Some("Pinentry-gtk-2"),
                ..window("", "")
            },
        ] {
            let p = placement(&[], D, &w, None);
            assert!(p.floating && p.focus, "{w:?}");
            assert_eq!(p.border, Some(BorderStyle::None), "as dialogs");
            assert_eq!(p.position, Position::Center);
        }
        let p = placement(&[], None, &window("gcr-prompter", ""), None);
        assert!(p.floating);
        assert_eq!(p.border, None, "dialogs off: `[windows] border`");
        assert!(!placement(&[], D, &window("firefox", "Mozilla Firefox"), None).floating);
        // A user rule undoes a built-in one.
        let tile = rule(
            "^ri3-settings$",
            Actions {
                floating: Some(false),
                ..Actions::default()
            },
        );
        assert!(!placement(&[tile], D, &window("ri3-settings", ""), None).floating);
    }

    #[test]
    fn dialogs_float_unless_turned_off_or_overruled() {
        let dialog = NewWindow {
            parent: Some(WindowId(7)),
            ..window("firefox", "Open File")
        };
        let p = placement(&[], D, &dialog, None);
        assert!(p.floating);
        assert_eq!(p.parent, Some(WindowId(7)));
        assert_eq!(p.border, Some(BorderStyle::None), "no decoration");
        let p = placement(&[], Some(BorderStyle::Pixel), &dialog, None);
        assert_eq!(p.border, Some(BorderStyle::Pixel), "`dialog-border`");
        let modal = NewWindow {
            modal: true,
            ..window("code", "")
        };
        assert!(placement(&[], D, &modal, None).floating, "a modal dialog");
        let plain = window("code", "Visual Studio Code");
        let p = placement(&[], D, &plain, None);
        assert!(!p.floating);
        assert_eq!(p.border, None, "other windows keep `[windows] border`");
        assert!(!placement(&[], None, &dialog, None).floating);
        let fixed = NewWindow {
            fixed_size: true,
            ..window("x", "")
        };
        assert!(placement(&[], D, &fixed, None).floating);
        let tile = rule(
            "firefox",
            Actions {
                floating: Some(false),
                ..Actions::default()
            },
        );
        assert!(!placement(&[tile], D, &dialog, None).floating);
    }

    #[test]
    fn startup_comes_last() {
        let rules = [rule(
            "htop",
            Actions {
                workspace: Some(2),
                ..floats()
            },
        )];
        let launch = Launch {
            workspace: Some(9),
            floating: false,
        };
        let p = placement(&rules, D, &window("htop", ""), Some(launch));
        assert_eq!(p.workspace, Some(9));
        assert!(p.floating, "`floating = false` in startup is not a setting");
        let launch = Launch {
            workspace: None,
            floating: true,
        };
        let p = placement(&[], D, &window("foot", ""), Some(launch));
        assert!(p.floating);
    }
}
