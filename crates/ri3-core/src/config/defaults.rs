//! The commented default config and `backup.toml` that `ri3-tool init`
//! writes: every section and key with its default value, commented out,
//! from the same values [`Config::default`] and [`Backup::default`] have,
//! so they never go out of date.
//! See `spec/tool.md`, "init".

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

use super::backup::{DEFAULT_MAX_SIZE, SETS};
use super::bar::Block;
use super::{Backup, Config, DEFAULT_BINDINGS};

/// What `init` sets from the machine; `None` leaves the default,
/// commented out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MachineDefaults {
    /// `[keyboard] layout` and `variant`.
    pub layout: Option<(String, String)>,
    /// `[runner] terminal` and the `Mod+Return` binding.
    pub terminal: Option<String>,
}

/// A TOML string literal.
fn q(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

/// A TOML key, quoted when it needs to be.
fn key(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        s.to_owned()
    } else {
        q(s)
    }
}

/// The default config, commented, with `machine`'s values set.
pub fn defaults_toml(machine: &MachineDefaults) -> String {
    let d = Config::default();
    let mut o = String::new();
    let mut line = |s: &str| {
        o.push_str(s);
        o.push('\n');
    };
    line("# ri3 config. Every key below shows its default value, commented out.");
    line("# Remove the `#` in front of a key to change it. `ri3msg reload` or");
    line("# Mod+Shift+c reads the file again. See `man ri3` and the readme.");
    line("");

    line("[keys]");
    line("# The key `Mod` stands for: Super, Alt, Ctrl or Shift.");
    line(&format!("# mod = {}", q("Super")));
    line("# The built-in bindings below; false starts with none.");
    line("# default-bindings = true");
    line("");
    line("[keys.bindings]");
    line("# A binding here adds to or replaces the built-in one; \"\" removes it.");
    let terminal = machine.terminal.as_deref();
    let mut bindings: Vec<(String, String)> = DEFAULT_BINDINGS
        .iter()
        .map(|(k, c)| ((*k).to_owned(), (*c).to_owned()))
        .collect();
    for n in 1..=10u8 {
        let k = n % 10;
        bindings.push((format!("Mod+{k}"), format!("workspace {n}")));
        bindings.push((
            format!("Mod+Shift+{k}"),
            format!("move container to workspace {n}"),
        ));
        bindings.push((
            format!("Mod+Ctrl+{k}"),
            format!("move container to workspace {n} follow"),
        ));
    }
    for (k, c) in &bindings {
        match terminal {
            Some(t) if k == "Mod+Return" && t != "foot" => {
                line(&format!("{} = {}", key(k), q(&format!("exec {t}"))));
            }
            _ => line(&format!("# {} = {}", key(k), q(c))),
        }
    }
    line("");
    line("# A mode: its own bindings, entered with `mode <name>`.");
    line("# [keys.modes.resize]");
    line("# h = \"resize shrink width 10 px\"");
    line("# Escape = \"mode default\"");
    line("");

    let k = &d.keyboard;
    line("[keyboard]");
    line("# XKB layout(s), comma-separated, with their variants and options.");
    match &machine.layout {
        Some((layout, variant)) => {
            line(&format!("layout = {}", q(layout)));
            if variant.is_empty() {
                line(&format!("# variant = {}", q(&k.variant)));
            } else {
                line(&format!("variant = {}", q(variant)));
            }
        }
        None => {
            line(&format!("# layout = {}", q(&k.layout)));
            line(&format!("# variant = {}", q(&k.variant)));
        }
    }
    line(&format!("# options = {}", q(&k.options)));
    line("# Milliseconds before a held key repeats, and repeats per second.");
    line(&format!("# repeat-delay = {}", k.repeat_delay));
    line(&format!("# repeat-rate = {}", k.repeat_rate));
    line("# Num Lock on at start.");
    line(&format!("# numlock = {}", k.numlock));
    line("");

    line("# Programs to start with the session, one table each.");
    line("# [[startup]]");
    line("# command = \"firefox\"");
    line("# workspace = 2");
    line("");

    line("[focus]");
    line("# Focus wraps around at the edge of a workspace.");
    line(&format!("# wrap = {}", d.tree.focus_wrap));
    line("");
    line("[workspace]");
    line("# Switching to the current workspace goes back to the previous one.");
    line(&format!(
        "# auto-back-and-forth = {}",
        d.tree.auto_back_and_forth
    ));
    line("# Workspaces that open on a display; best in the host file.");
    line("# output = { 9 = \"HDMI-A-1\" }");
    line("");
    line("# One table per workspace, 1 to 10: its name and icon in the bar, the");
    line("# displays it opens on (the first connected), its first layout, and");
    line("# whether the bar shows it even when it does not exist.");
    line("# [workspace.2]");
    line("# name = \"web\"");
    line("# icon = \"W\"");
    line("# output = [\"HDMI-A-1\", \"eDP-1\"]");
    line("# layout = \"tabbed\"");
    line("# persistent = true");
    line("# label = \"{icon}\"");
    line("");

    line("[windows]");
    line("# Border of tiled and floating windows: normal (a title bar and a");
    line("# border), pixel (a border only) or none; the width is in [theme.windows].");
    line(&format!("# border = \"{}\"", d.tree.border.name()));
    line(&format!(
        "# floating-border = \"{}\"",
        d.tree.floating_border.name()
    ));
    line("# Borders left out: none, smart (the only window of a workspace) or");
    line("# both (at the edges of the screen).");
    line(&format!(
        "# hide-edge-borders = \"{}\"",
        d.tree.hide_edge_borders.name()
    ));
    line("# The pointer follows the focus to another display: output, or none.");
    line(&format!(
        "# mouse-warping = \"{}\"",
        d.tree.mouse_warping.name()
    ));
    line("");
    line("[floating]");
    line("# First size of a window that floats, in pixels or percent of the screen;");
    line("# without it, a window's own size, or half the screen.");
    line("# size = [\"50%\", \"50%\"]");
    line("# min-size = [100, 100]");
    line("# max-size = [\"100%\", \"100%\"]");
    line("# Pixels a floating window moves per `move`.");
    line(&format!("# step = {}", d.tree.floating_step));
    line("# Dialogs and windows of a fixed size float, with this border:");
    line("# normal, pixel or none (they draw their own title bar).");
    line(&format!("# dialogs = {}", d.tree.floating.dialogs));
    line(&format!(
        "# dialog-border = \"{}\"",
        d.tree.floating.dialog_border.name()
    ));
    line("");
    line("# Window rules, by app id, title, or for X11 apps class and instance,");
    line("# each a regular expression. Built in: the settings window and password");
    line("# prompts (gcr-prompter, pinentry, Firefox) float; a rule here wins.");
    line("# [[window]]");
    line("# app-id = \"^pavucontrol$\"");
    line("# floating = true");
    line("# size = [800, 500]");
    line("# position = \"center\"");
    line("# border = \"normal\"");
    line("# workspace = 3");
    line("");

    line("# Displays by connector or by \"<make> <model> <serial>\"; best in the");
    line("# host file, hosts/<hostname>.toml next to this one.");
    line("# [output.\"eDP-1\"]");
    line("# mode = \"1920x1080@60\"");
    line("# scale = 1.0");
    line("# position = [0, 0]");
    line("# transform = \"normal\"");
    line("# enabled = true");
    line("# primary = false");
    line("");
    line("# Input devices: \"*\", \"type:keyboard|pointer|touchpad|touch\", or a");
    line("# device name (best in the host file).");
    line("# [input.\"type:touchpad\"]");
    line("# tap = true");
    line("# natural-scroll = false");
    line("# accel-profile = \"adaptive\"");
    line("# accel-speed = 0.0");
    line("# disable-while-typing = true");
    line("");

    let b = &d.bar;
    line("[bar]");
    line("# Show the status bar.");
    line(&format!("# enabled = {}", b.enabled));
    line("# top or bottom.");
    line(&format!(
        "# position = {}",
        q(match b.position {
            super::Position::Top => "top",
            super::Position::Bottom => "bottom",
        })
    ));
    line("# Pixels.");
    line(&format!("# height = {}", b.height));
    line("# Family and size; the theme's font when not set.");
    line(&format!("# font = {}", q(&font(&b.font))));
    line("# The bar program.");
    line(&format!("# command = {}", q(&b.command)));
    line("# The blocks on the right, in order.");
    let blocks: Vec<String> = b.blocks.iter().map(block).collect();
    line(&format!("# blocks = [{}]", blocks.join(", ")));
    line("");
    line("[bar.workspaces]");
    line("# Each workspace's label: {num}, {name} and {icon} of [workspace.<n>];");
    line("# an empty one is left out with its `:` and spaces.");
    line(&format!("# label = {}", q(&b.workspaces.label)));
    line("# Pixels a workspace's button is at least wide.");
    line(&format!("# min-width = {}", b.workspaces.min_width));
    line("");

    line("[sound]");
    line("# Percent per volume step.");
    line(&format!("# step = {}", d.sound.step));
    line("");
    line("[runner]");
    line("# Put in front of programs that run in a terminal.");
    match terminal {
        Some(t) => line(&format!("terminal = {}", q(t))),
        None => line(&format!("# terminal = {}", q(&d.runner.terminal))),
    }
    line("");
    line("[notices]");
    line("# Short messages in a corner: reload results, startup errors, `notify`.");
    line("# false sends them to the log only.");
    line(&format!("# enabled = {}", d.notices.enabled));
    line("# Seconds an info notice stays; a warning twice that, an error until clicked.");
    line(&format!("# timeout = {}", d.notices.timeout.as_secs()));
    line("");
    line("[screenshot]");
    line("# Where screenshots are saved; without it, Screenshots in the pictures");
    line("# directory.");
    line("# directory = \"~/Pictures/Screenshots\"");
    line("# Their name, with the date and time, without `.png`.");
    line(&format!("# name = {}", q(&d.screenshot.name)));
    line("");
    line("[xwayland]");
    line("# X11 programs (VirtualBox, older apps) and their clipboard; false: none.");
    line(&format!("# enabled = {}", d.xwayland.enabled));
    line("");
    line("[lock]");
    line("# The lock screen program.");
    line(&format!("# command = {}", q(&d.lock.command)));
    line("# Lock before the computer sleeps.");
    line(&format!("# before-sleep = {}", d.lock.before_sleep));
    line("");
    line("[idle]");
    line("# Seconds without input before locking and turning the screens off; 0 never.");
    let secs = |t: Option<std::time::Duration>| t.map_or(0, |t| t.as_secs());
    line(&format!("# lock = {}", secs(d.idle.lock)));
    line(&format!("# screens-off = {}", secs(d.idle.screens_off)));
    line("");

    let t = &d.theme;
    line("[theme]");
    line("# The theme: built in, or a file in themes/ next to this one.");
    line(&format!("# name = {}", q(&t.name)));
    line("# The themes `theme toggle` switches between.");
    line(&format!("# light = {}", q(&t.light)));
    line(&format!("# dark = {}", q(&t.dark)));
    line("# Family and size of the text in panels and titles.");
    line(&format!("# font = {}", q(&font(&t.font))));
    line("# [theme.palette], [theme.windows], [theme.bar], [theme.panels] and");
    line("# [theme.lock] change single colours on top of the theme.");
    o
}

/// The default `backup.toml`, commented.
pub fn backup_defaults_toml() -> String {
    let bk = Backup::default();
    let mut o = String::new();
    let mut line = |s: &str| {
        o.push_str(s);
        o.push('\n');
    };
    line("# ri3-tool backup settings; ri3 itself does not read this file.");
    line("# Every key below shows its default value, commented out.");
    line("");
    line("[backup]");
    line("# The git repository of the backups.");
    line("# repository = \"~/.local/share/ri3/backup\"");
    line("# Where `ri3-tool sync` and `backup` push; none by default.");
    line("# remote = \"git@github.com:you/desktop-config.git\"");
    line("# Push after every backup when a remote is set.");
    line(&format!("# push = {}", bk.push));
    let names: Vec<String> = SETS
        .iter()
        .filter(|(n, _)| *n != "ri3")
        .map(|(n, _)| q(n))
        .collect();
    let _ = write!(
        o,
        "# Sets of usual files to back up besides ri3's own: {}.\n# sets = []\n",
        names.join(", ")
    );
    let mut line = |s: &str| {
        o.push_str(s);
        o.push('\n');
    };
    line("# More files or directories (ending in /) under ~.");
    line("# paths = []");
    line("# Paths and * patterns to leave out.");
    line("# exclude = []");
    line("# Larger files are skipped.");
    line(&format!(
        "# max-size = {}",
        q(&format!("{}MiB", DEFAULT_MAX_SIZE >> 20))
    ));
    line("");
    line("# Packages `ri3-tool setup` installs on a new machine, after asking;");
    line("# names only. `ri3-tool backup add <package>` adds one.");
    line("# [backup.packages]");
    line("# debian = []");
    o
}

/// Writes the default config (no machine values) to `path` when no file
/// is there, creating its directory. `Ok(false)`: a file was there and
/// is left alone. The text is checked like `reload` before it is
/// written, and the file is created with `create_new`, so an existing
/// file is never replaced. See `spec/configuration.md`, "First start".
pub fn write_default_config(path: &Path) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    let text = defaults_toml(&MachineDefaults::default());
    Config::parse(&text).map_err(|e| format!("the default config is invalid (a bug): {e}"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(f) => f,
        // Written by someone else since the check above.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(format!("cannot create {}: {e}", path.display())),
    };
    if let Err(e) = file.write_all(text.as_bytes()) {
        // A half-written file would be read as the user's config.
        let _ = std::fs::remove_file(path);
        return Err(format!("cannot write {}: {e}", path.display()));
    }
    Ok(true)
}

fn font(f: &super::Font) -> String {
    format!("{} {}", f.family, f.size)
}

fn block(b: &Block) -> String {
    match b {
        Block::Clock { format } => format!("{{ type = \"clock\", format = {} }}", q(format)),
        Block::Battery => "{ type = \"battery\" }".into(),
        Block::Network => "{ type = \"network\" }".into(),
        Block::Volume => "{ type = \"volume\" }".into(),
        Block::Command {
            command, interval, ..
        } => format!(
            "{{ type = \"command\", command = {}, interval = {interval} }}",
            q(command)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every commented key, uncommented: the defaults written out.
    /// Examples under a commented table header stay commented.
    fn uncommented(text: &str) -> String {
        let mut example = false;
        let mut out = Vec::new();
        for l in text.lines() {
            if l.is_empty() {
                example = false;
            }
            if l.starts_with("# [") {
                example = true;
            }
            match l.strip_prefix("# ") {
                Some(rest) if rest.contains(" = ") && !example => out.push(rest.to_owned()),
                _ => out.push(l.to_owned()),
            }
        }
        out.join("\n")
    }

    #[test]
    fn the_default_config_loads_to_the_defaults() {
        let text = defaults_toml(&MachineDefaults::default());
        let c = Config::parse(&text).unwrap();
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        assert_eq!(c, Config::default());
    }

    #[test]
    fn every_value_written_is_the_default() {
        let text = defaults_toml(&MachineDefaults::default());
        // Values of the examples that are not defaults are left out.
        let only_defaults: String = uncommented(&text)
            .lines()
            .filter(|l| {
                // `repository` is `None` for the default path.
                ![
                    "output = {",
                    "remote = ",
                    "repository = ",
                    "size = [",
                    "directory = ",
                ]
                .iter()
                .any(|x| l.starts_with(x))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut c = Config::parse(&only_defaults).unwrap();
        // Where a value was written is not part of its value.
        for b in c.modes.values_mut().flatten() {
            b.line = None;
        }
        c.theme.name_line = None;
        let mut d = Config::default();
        for m in [&mut c, &mut d] {
            for list in m.modes.values_mut() {
                list.sort_by(|a, b| a.combo.cmp(&b.combo));
            }
        }
        assert_eq!(c, d, "{only_defaults}");
    }

    #[test]
    fn the_default_backup_file_loads_to_the_defaults() {
        let text = backup_defaults_toml();
        assert_eq!(
            super::super::backup::parse_file(&text),
            Ok(Backup::default())
        );
        let only_defaults: String = uncommented(&text)
            .lines()
            .filter(|l| {
                !["remote = ", "repository = "]
                    .iter()
                    .any(|x| l.starts_with(x))
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            super::super::backup::parse_file(&only_defaults),
            Ok(Backup::default()),
            "{only_defaults}"
        );
        assert!(!defaults_toml(&MachineDefaults::default()).contains("[backup"));
    }

    #[test]
    fn a_missing_config_is_written_once() {
        let dir = std::env::temp_dir().join(format!("ri3-first-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("ri3").join("config");
        assert_eq!(write_default_config(&path), Ok(true));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, defaults_toml(&MachineDefaults::default()));
        assert_eq!(Config::load(&path).unwrap(), Config::default());
        // An existing file, even an empty one, is never replaced.
        std::fs::write(&path, "").unwrap();
        assert_eq!(write_default_config(&path), Ok(false));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn machine_values_are_set() {
        let text = defaults_toml(&MachineDefaults {
            layout: Some(("de".into(), "nodeadkeys".into())),
            terminal: Some("alacritty".into()),
        });
        let c = Config::parse(&text).unwrap();
        assert_eq!(c.keyboard.layout, "de");
        assert_eq!(c.keyboard.variant, "nodeadkeys");
        assert_eq!(c.runner.terminal, "alacritty");
        let mod_return = crate::keys::KeyCombo::parse("Mod+Return", c.modifier).unwrap();
        let b = c.bindings("default").iter().find(|b| b.combo == mod_return);
        assert_eq!(b.unwrap().text, "exec alacritty");
    }
}
