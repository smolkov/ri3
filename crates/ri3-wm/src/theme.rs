//! The theme in use (`spec/theme.md`, RFC 0010): the config's, or one
//! applied for this session by `theme <name>`. Borders, title bars and
//! the background are drawn from it; the UIs get it as `theme` events.

use std::path::PathBuf;

use ri3_core::command::ThemeCommand;
use ri3_core::config::edit::{ConfigFile, Edit};
use ri3_core::ipc::Event;
use ri3_core::theme::{self, Entry, Resolved, Variant};
use tracing::{info, warn};

use crate::state::Ri3;

impl Ri3 {
    /// `themes/` next to the config file.
    pub fn themes_dir(&self) -> Option<PathBuf> {
        self.config_path.as_deref().and_then(theme::dir)
    }

    /// The theme `name` (the config's when `None`) with the config's
    /// tables on top.
    pub fn resolve_theme(&self, name: Option<&str>) -> Result<Resolved, String> {
        self.config
            .theme
            .resolve(name, self.themes_dir().as_deref())
    }

    /// Every theme, the one in use marked.
    pub fn theme_list(&self) -> Vec<Entry> {
        let mut list = theme::list(self.themes_dir().as_deref());
        for e in &mut list {
            e.current = e.name == self.theme.name;
        }
        list
    }

    /// Draws with `theme` from now on and tells the UIs.
    pub fn set_theme(&mut self, theme: Resolved) {
        if theme == self.theme {
            return;
        }
        let variant_changed = theme.variant != self.theme.variant;
        info!("theme {}", theme.name);
        self.tree.options.border_width = i32::try_from(theme.windows.border_width).unwrap_or(2);
        self.theme = theme;
        self.relayout();
        self.backend.redraw_all();
        self.emit(&[Event::Theme {
            theme: Box::new(self.theme.clone()),
        }]);
        // Only the session on the computer's own screens speaks for the
        // user's desktop; a nested or headless `ri3` leaves it alone.
        if variant_changed && matches!(self.backend, crate::backend::Backend::Tty(_)) {
            set_color_scheme(self.theme.variant);
        }
    }

    pub fn theme_command(&mut self, cmd: &ThemeCommand) -> Result<(), String> {
        let name = match cmd {
            ThemeCommand::List => {
                self.command_output = Some(list_text(&self.theme_list()));
                return Ok(());
            }
            ThemeCommand::Set { name, save: true } => return self.save_theme(name),
            ThemeCommand::Set { name, save: false } => name.clone(),
            ThemeCommand::Next | ThemeCommand::Prev => theme::step(
                &self.theme_list(),
                &self.theme.name,
                *cmd == ThemeCommand::Next,
            )
            .ok_or("no theme loads")?,
            ThemeCommand::Toggle => self.config.theme.toggled(self.theme.variant).to_owned(),
        };
        let resolved = self.resolve_theme(Some(&name))?;
        self.session_theme = (name != self.config.theme.name).then_some(name);
        self.set_theme(resolved);
        Ok(())
    }

    /// Writes `[theme] name` and reloads.
    fn save_theme(&mut self, name: &str) -> Result<(), String> {
        // Check first, so a bad name never reaches the file.
        self.resolve_theme(Some(name))?;
        let path = self
            .config_path
            .clone()
            .ok_or("there is no config file to save to")?;
        let file = ConfigFile::new(path);
        let edit = if name == theme::DEFAULT {
            Edit::remove(&["theme", "name"])
        } else {
            Edit::set(&["theme", "name"], name)
        };
        file.change(&[edit], || self.reload_config())?;
        Ok(())
    }

    /// The theme after a `reload`: the config's; a session theme ends.
    pub fn reload_theme(&mut self) {
        self.session_theme = None;
        match self.resolve_theme(None) {
            Ok(t) => self.set_theme(t),
            // `Config::load` checked it; a file removed since then.
            Err(e) => warn!("theme: {e}"),
        }
    }
}

/// `theme list`: one theme per line, `*` before the one in use, a broken
/// one with its error.
pub fn list_text(list: &[Entry]) -> String {
    list.iter()
        .map(|e| {
            let mark = if e.current { "* " } else { "  " };
            match &e.error {
                Some(err) => format!("{mark}{} ({err})\n", e.name),
                None => format!("{mark}{}\n", e.name),
            }
        })
        .collect()
}

/// Tells GTK, and the apps the desktop portal serves, whether to be
/// light or dark. Without `gsettings` nothing happens.
pub fn set_color_scheme(variant: Variant) {
    let value = match variant {
        Variant::Light => "default",
        Variant::Dark => "prefer-dark",
    };
    let mut cmd = std::process::Command::new("gsettings");
    cmd.args(color_scheme_args(value));
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => info!("gsettings: {e}; apps keep their colour scheme"),
    }
}

pub fn color_scheme_args(value: &str) -> [&str; 4] {
    ["set", "org.gnome.desktop.interface", "color-scheme", value]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_marks_the_current_and_broken_themes() {
        let list = vec![
            Entry {
                name: "ri3-dark".into(),
                builtin: true,
                variant: Some(Variant::Dark),
                palette: None,
                error: None,
                current: false,
            },
            Entry {
                name: "nord".into(),
                builtin: true,
                variant: Some(Variant::Dark),
                palette: None,
                error: None,
                current: true,
            },
            Entry {
                name: "broken".into(),
                builtin: false,
                variant: None,
                palette: None,
                error: Some("line 3: no".into()),
                current: false,
            },
        ];
        assert_eq!(
            list_text(&list),
            "  ri3-dark\n* nord\n  broken (line 3: no)\n"
        );
    }

    #[test]
    fn the_color_scheme_command() {
        assert_eq!(
            color_scheme_args("prefer-dark"),
            [
                "set",
                "org.gnome.desktop.interface",
                "color-scheme",
                "prefer-dark"
            ]
        );
    }
}
