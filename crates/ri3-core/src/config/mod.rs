//! The config file: `$XDG_CONFIG_HOME/ri3/config.toml`, in TOML.
//!
//! See `spec/configuration.md`. This module loads the parts RFC 0001
//! builds: `[keys]`, `[keyboard]`, `[[startup]]` (`command` and
//! `workspace`), `[focus] wrap` and `[workspace] auto-back-and-forth`,
//! the `[bar]` of RFC 0002, the `[sound]` of RFC 0003, the `[runner]`
//! of RFC 0004, the `[lock]` and `[idle]` of RFC 0006, and the
//! `[output]`, `[input]` and `[workspace] output` of RFC 0007, the
//! `[theme]` of RFC 0010, the `[notices]` of RFC 0013, and the
//! `[windows]`, `[floating]` and `[[window]]` rules of RFC 0015, and
//! the `[workspace.<n>]` tables and `[bar.workspaces]` of RFC 0016, and
//! the `[screenshot]` of RFC 0022.
//! Sections the spec defines but `ri3` does not build yet load with a
//! warning; anything else is an error with its line.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml::Spanned;

pub mod backup;
pub mod bar;
pub mod defaults;
pub mod edit;
pub mod host;
pub mod input;
pub mod lock;
pub mod outputs;
pub mod windows;
pub mod workspaces;

pub use backup::Backup;
pub use bar::{Bar, Block, Font, Position, Workspaces as BarWorkspaces};
pub use defaults::{MachineDefaults, backup_defaults_toml, defaults_toml, write_default_config};
pub use input::{DeviceKind, InputRule, InputSettings};
pub use lock::{Idle, LOCK_PROGRAM, Lock};
pub use outputs::{ModeSpec, OutputRule, OutputSettings, Transform};
pub use workspaces::{WorkspaceLabel, format_label};

/// `[sound]`: settings for the sound commands and the volume block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct Sound {
    /// Percent per `volume up` / `volume down` and scroll step.
    pub step: u8,
}

pub const SOUND_STEP_RANGE: std::ops::RangeInclusive<u8> = 1..=25;

impl Default for Sound {
    fn default() -> Self {
        Self { step: 5 }
    }
}

/// `[runner]`: settings for the application runner, `ri3-run`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runner {
    /// Put before a `Terminal=true` program; run through `sh -c`.
    pub terminal: String,
}

impl Default for Runner {
    fn default() -> Self {
        Self {
            terminal: "foot".into(),
        }
    }
}

/// `[notices]`: the notices `ri3-status` shows (RFC 0013).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notices {
    /// `false`: notices go to the log only.
    pub enabled: bool,
    /// How long an `info` notice stays; a `warning` twice that.
    pub timeout: std::time::Duration,
}

/// `[xwayland]`: X11 programs through Xwayland (RFC 0018).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Xwayland {
    /// `false`: no Xwayland, no `DISPLAY`.
    pub enabled: bool,
}

impl Default for Xwayland {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// `[notices] timeout`, in seconds.
pub const NOTICE_TIMEOUT_RANGE: std::ops::RangeInclusive<u64> = 1..=600;

impl Default for Notices {
    fn default() -> Self {
        Self {
            enabled: true,
            timeout: std::time::Duration::from_secs(3),
        }
    }
}

use crate::command::{self, Command};
use crate::keys::{KeyCombo, Modifiers};
use crate::theme::{self, RawTheme, ThemeConfig};
use crate::tree::{TreeOptions, WORKSPACES};
use bar::RawBar;

/// The bindings every session starts with. `Mod` is `[keys] mod`.
/// See `spec/keybindings.md`, `spec/workspaces.md` and
/// `spec/window-management.md`.
pub const DEFAULT_BINDINGS: &[(&str, &str)] = &[
    ("Mod+Return", "exec foot"),
    ("Mod+Shift+q", "kill"),
    ("Mod+Shift+e", "session-dialog"),
    ("Mod+Shift+c", "reload"),
    ("Mod+f", "fullscreen toggle"),
    ("Mod+Shift+space", "floating toggle"),
    ("Mod+space", "focus mode toggle"),
    ("Mod+s", "layout stacked"),
    ("Mod+w", "layout tabbed"),
    ("Mod+e", "layout toggle split"),
    ("Mod+b", "split horizontal"),
    ("Mod+v", "split vertical"),
    ("Mod+a", "focus parent"),
    ("Mod+Shift+a", "focus child"),
    ("Mod+h", "focus left"),
    ("Mod+j", "focus down"),
    ("Mod+k", "focus up"),
    ("Mod+l", "focus right"),
    ("Mod+Left", "focus left"),
    ("Mod+Down", "focus down"),
    ("Mod+Up", "focus up"),
    ("Mod+Right", "focus right"),
    ("Mod+Shift+h", "move left"),
    ("Mod+Shift+j", "move down"),
    ("Mod+Shift+k", "move up"),
    ("Mod+Shift+l", "move right"),
    ("Mod+Shift+Left", "move left"),
    ("Mod+Shift+Down", "move down"),
    ("Mod+Shift+Up", "move up"),
    ("Mod+Shift+Right", "move right"),
    ("Mod+Tab", "workspace back-and-forth"),
    ("Mod+Ctrl+Right", "workspace next"),
    ("Mod+Ctrl+Left", "workspace prev"),
    ("Mod+Ctrl+Shift+Right", "move container to workspace next"),
    ("Mod+Ctrl+Shift+Left", "move container to workspace prev"),
    ("Mod+d", "runner"),
    ("Mod+Shift+p", "command-panel"),
    ("Mod+Shift+t", "theme-panel"),
    ("Mod+Ctrl+l", "lock"),
    ("Mod+comma", "settings"),
    ("Print", "screenshot area"),
    ("Mod+Shift+s", "screenshot area"),
    ("Shift+Print", "screenshot area --file"),
    ("Ctrl+Print", "screenshot output"),
    ("Ctrl+Shift+Print", "screenshot output --file"),
    ("Alt+Print", "screenshot window"),
];

/// Top-level sections the spec defines that are not built yet.
const LATER_SECTIONS: &[&str] = &["agent", "startup-options"];

pub const DEFAULT_MODE: &str = "default";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub combo: KeyCombo,
    pub commands: Vec<Command>,
    /// The command text as written.
    pub text: String,
    /// Line in the config file; `None` for built-in defaults.
    pub line: Option<usize>,
    /// The host file the binding is in; `None` for the config.
    pub file: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keyboard {
    pub layout: String,
    pub variant: String,
    pub options: String,
    /// Milliseconds before a held key repeats.
    pub repeat_delay: u32,
    /// Repeats per second.
    pub repeat_rate: u32,
    pub numlock: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            layout: "us".into(),
            variant: String::new(),
            options: String::new(),
            repeat_delay: 300,
            repeat_rate: 30,
            numlock: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Startup {
    pub command: String,
    /// Workspace the program's first window opens on.
    pub workspace: Option<u8>,
    /// The program's first window floats.
    pub floating: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub modifier: Modifiers,
    /// Bindings by mode name. Always has [`DEFAULT_MODE`].
    pub modes: BTreeMap<String, Vec<Binding>>,
    pub keyboard: Keyboard,
    pub startup: Vec<Startup>,
    pub tree: TreeOptions,
    pub bar: Bar,
    pub sound: Sound,
    pub runner: Runner,
    pub notices: Notices,
    pub screenshot: crate::screenshot::Files,
    pub lock: Lock,
    pub idle: Idle,
    pub xwayland: Xwayland,
    /// `[output."<match>"]` tables, in file order.
    pub outputs: Vec<OutputRule>,
    /// `[input."<match>"]` tables.
    pub inputs: Vec<InputRule>,
    pub theme: ThemeConfig,
    /// `[[window]]` rules, in file order.
    pub rules: Vec<crate::rules::Rule>,
    /// Things that load but are not used, such as sections not built yet.
    pub warnings: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self::parse("").expect("the empty config is valid")
    }
}

/// A config that cannot be used. The old config stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigError {
    pub line: Option<usize>,
    pub message: String,
    /// The host file the error is in; `None` for the config.
    pub file: Option<PathBuf>,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{}: ", file.display())?;
        }
        match self.line {
            Some(l) => write!(f, "line {l}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for ConfigError {}

// ---- the file as written --------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RawConfig {
    keys: RawKeys,
    keyboard: RawKeyboard,
    startup: Vec<Spanned<RawStartup>>,
    focus: RawFocus,
    workspace: workspaces::RawWorkspace,
    output: BTreeMap<String, Spanned<outputs::RawOutput>>,
    input: BTreeMap<String, Spanned<input::RawInput>>,
    windows: windows::RawWindows,
    floating: windows::RawFloating,
    window: Vec<Spanned<windows::RawRule>>,
    // Sections from the spec that are not built yet.
    bar: RawBar,
    sound: RawSound,
    runner: RawRunner,
    notices: RawNotices,
    screenshot: RawScreenshot,
    lock: lock::RawLock,
    idle: lock::RawIdle,
    xwayland: RawXwayland,
    theme: RawTheme,
    /// Moved to `backup.toml`; skipped with a warning.
    backup: Option<toml::Value>,
    agent: Option<toml::Value>,
    startup_options: Option<toml::Value>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RawKeys {
    #[serde(rename = "mod")]
    modifier: Spanned<String>,
    default_bindings: bool,
    bindings: BTreeMap<String, Spanned<String>>,
    modes: BTreeMap<String, BTreeMap<String, Spanned<String>>>,
}

impl Default for RawKeys {
    fn default() -> Self {
        Self {
            modifier: Spanned::new(0..0, "Super".into()),
            default_bindings: true,
            bindings: BTreeMap::new(),
            modes: BTreeMap::new(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RawKeyboard {
    layout: Option<String>,
    variant: Option<String>,
    options: Option<String>,
    repeat_delay: Option<u32>,
    repeat_rate: Option<u32>,
    numlock: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawStartup {
    command: String,
    workspace: Option<Spanned<i64>>,
    floating: Option<bool>,
    // Spec keys not built yet.
    restart: Option<toml::Value>,
    on_reload: Option<toml::Value>,
    delay: Option<toml::Value>,
    enabled: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RawSound {
    step: Option<Spanned<i64>>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RawRunner {
    terminal: Option<Spanned<String>>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RawNotices {
    enabled: Option<bool>,
    timeout: Option<Spanned<i64>>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RawScreenshot {
    directory: Option<Spanned<String>>,
    name: Option<Spanned<String>>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RawXwayland {
    enabled: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RawFocus {
    wrap: Option<bool>,
}

// ---- loading --------------------------------------------------------------

/// The config's file name.
pub const FILE_NAME: &str = "config.toml";

/// The config's file name before `config.toml`.
pub const OLD_FILE_NAME: &str = "config";

/// Renames the config from its old name, `config`, to `path`
/// (`…/config.toml`) when only the old one exists, so it is never
/// replaced by the default config. Returns the old path when it renamed.
/// A `path` with another file name is left alone (`--config`).
pub fn rename_old(path: &Path) -> Result<Option<PathBuf>, String> {
    if path.file_name().and_then(|n| n.to_str()) != Some(FILE_NAME) {
        return Ok(None);
    }
    let old = path.with_file_name(OLD_FILE_NAME);
    let old_is_file = std::fs::symlink_metadata(&old).is_ok_and(|m| !m.is_dir());
    if !old_is_file || std::fs::symlink_metadata(path).is_ok() {
        return Ok(None);
    }
    std::fs::rename(&old, path)
        .map_err(|e| format!("cannot rename {} to {}: {e}", old.display(), path.display()))?;
    Ok(Some(old))
}

impl Config {
    /// The config file path: `$XDG_CONFIG_HOME/ri3/config.toml`, or
    /// `~/.config/ri3/config.toml`.
    pub fn default_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("ri3").join(FILE_NAME))
    }

    /// Loads `path` and this machine's [host file](host). A missing
    /// file gives the defaults. The theme is looked up in the `themes/`
    /// directory next to it.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        Self::load_for_host(path, host::host_name().as_deref())
    }

    /// Loads `path` and the host file of `host`, `None` for none.
    pub fn load_for_host(path: &Path, host: Option<&str>) -> Result<Self, ConfigError> {
        let read = |p: &Path, file: Option<PathBuf>| match std::fs::read_to_string(p) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(ConfigError {
                message: format!("cannot read {}: {e}", p.display()),
                file,
                ..Default::default()
            }),
        };
        let text = read(path, None)?;
        let host_path = host.map(|h| host::host_path(path, h));
        let host_text = match &host_path {
            Some(p) => read(p, Some(p.clone()))?,
            None => None,
        };
        let config = match (&text, &host_text, &host_path) {
            (None, None, _) => Self::default(),
            (t, Some(h), Some(p)) => {
                Self::parse_with_host(t.as_deref().unwrap_or_default(), Some((p, h)))?
            }
            (t, _, _) => Self::parse(t.as_deref().unwrap_or_default())?,
        };
        config.check_theme(theme::dir(path).as_deref())?;
        Ok(config)
    }

    /// Whether the config's theme loads from the built-in themes or
    /// `dir`; [`Config::parse`] cannot read theme files.
    pub fn check_theme(&self, dir: Option<&Path>) -> Result<(), ConfigError> {
        self.theme
            .resolve(None, dir)
            .map(|_| ())
            .map_err(|message| ConfigError {
                line: self.theme.name_line,
                message,
                ..Default::default()
            })
    }

    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        Self::parse_with_host(text, None)
    }

    /// Parses the config `text` merged with a host file's `(path, text)`.
    /// Errors and warnings name the host file when they are in it.
    pub fn parse_with_host(text: &str, host: Option<(&Path, &str)>) -> Result<Self, ConfigError> {
        let joined = host::Joined::new(text, host);
        let raw: RawConfig = joined.raw().map_err(|e| joined.locate(e))?;
        let mut config = Self::build(raw, &joined.text).map_err(|e| joined.locate(e))?;
        config.warnings = std::mem::take(&mut config.warnings)
            .into_iter()
            .map(|w| joined.locate_warning(w))
            .collect();
        for bindings in config.modes.values_mut() {
            for b in bindings {
                if let Some(line) = b.line {
                    let (file, line) = joined.locate_line(line);
                    b.line = Some(line);
                    b.file = file;
                }
            }
        }
        Ok(config)
    }

    fn build(raw: RawConfig, text: &str) -> Result<Self, ConfigError> {
        let at = |span: Range<usize>, message: String| ConfigError {
            line: Some(line_of(text, &span)),
            message,
            ..Default::default()
        };
        let mut warnings = Vec::new();

        // [keys]
        let mod_span = raw.keys.modifier.span();
        let modifier = Modifiers::parse_one(raw.keys.modifier.get_ref()).ok_or_else(|| {
            at(
                mod_span.clone(),
                format!(
                    "unknown modifier `{}` for `mod`; use Super, Alt, Ctrl or Shift",
                    raw.keys.modifier.get_ref()
                ),
            )
        })?;
        let mut modes = BTreeMap::new();
        let mut defaults = Vec::new();
        if raw.keys.default_bindings {
            for (combo, cmd) in DEFAULT_BINDINGS.iter().copied().chain(workspace_defaults()) {
                defaults.push(Binding {
                    combo: KeyCombo::parse(combo, modifier).expect("default combo is valid"),
                    commands: command::parse(cmd).expect("default command is valid"),
                    text: cmd.to_owned(),
                    line: None,
                    file: None,
                });
            }
        }
        modes.insert(
            DEFAULT_MODE.to_owned(),
            merge(defaults, &raw.keys.bindings, modifier, text)?,
        );
        for (name, bindings) in &raw.keys.modes {
            if name == DEFAULT_MODE {
                return Err(ConfigError {
                    line: None,
                    message: "`[keys.modes.default]` is not allowed; the default mode's bindings go in `[keys.bindings]`".into(),
                    ..Default::default()
                });
            }
            modes.insert(name.clone(), merge(Vec::new(), bindings, modifier, text)?);
        }
        for (name, bindings) in &modes {
            for b in bindings {
                for c in &b.commands {
                    if let Command::Mode(m) = c
                        && !modes.contains_key(m)
                    {
                        return Err(ConfigError {
                            line: b.line,
                            message: format!(
                                "`{}` switches to mode `{m}`, which does not exist",
                                b.text
                            ),
                            ..Default::default()
                        });
                    }
                }
            }
            let leaves = bindings.iter().any(|b| {
                b.commands
                    .iter()
                    .any(|c| matches!(c, Command::Mode(m) if m != name))
            });
            if name != DEFAULT_MODE && !leaves {
                warnings.push(format!("mode `{name}` has no key that leaves it"));
            }
        }

        // [keyboard]
        let d = Keyboard::default();
        let k = raw.keyboard;
        let keyboard = Keyboard {
            layout: k.layout.unwrap_or(d.layout),
            variant: k.variant.unwrap_or(d.variant),
            options: k.options.unwrap_or(d.options),
            repeat_delay: k.repeat_delay.unwrap_or(d.repeat_delay),
            repeat_rate: k.repeat_rate.unwrap_or(d.repeat_rate),
            numlock: k.numlock.unwrap_or(d.numlock),
        };

        // [[startup]]
        let mut startup = Vec::new();
        for entry in raw.startup {
            let span = entry.span();
            let s = entry.into_inner();
            if s.command.trim().is_empty() {
                return Err(at(span, "a `[[startup]]` entry needs a `command`".into()));
            }
            for (key, set) in [
                ("restart", s.restart.is_some()),
                ("on-reload", s.on_reload.is_some()),
                ("delay", s.delay.is_some()),
            ] {
                if set {
                    warnings.push(format!(
                        "line {}: `{key}` in `[[startup]]` is not supported yet and is ignored",
                        line_of(text, &span)
                    ));
                }
            }
            if s.enabled == Some(false) {
                continue;
            }
            let workspace = match s.workspace {
                None => None,
                Some(w) => {
                    let n = *w.get_ref();
                    match u8::try_from(n) {
                        Ok(n) if (1..=WORKSPACES).contains(&n) => Some(n),
                        _ => {
                            return Err(at(
                                w.span(),
                                format!(
                                    "workspace must be a number from 1 to {WORKSPACES}, got {n}"
                                ),
                            ));
                        }
                    }
                }
            };
            startup.push(Startup {
                command: s.command,
                workspace,
                floating: s.floating.unwrap_or(false),
            });
        }

        // Everything else.
        let defaults = TreeOptions::default();
        let ws = raw.workspace.build(at)?;
        let mut tree = TreeOptions {
            focus_wrap: raw.focus.wrap.unwrap_or(defaults.focus_wrap),
            auto_back_and_forth: ws
                .auto_back_and_forth
                .unwrap_or(defaults.auto_back_and_forth),
            workspaces: ws.settings,
            ..defaults
        };
        windows::build_options(raw.windows, raw.floating, &mut tree, &at)?;
        let rules = windows::build_rules(raw.window, &at)?;
        let theme = raw.theme.build(text, &mut warnings)?;
        let mut bar = raw.bar.build(text, &theme.font, &mut warnings)?;
        bar.workspaces.each = ws.labels;
        let sound = match raw.sound.step {
            None => Sound::default(),
            Some(step) => match u8::try_from(*step.get_ref()) {
                Ok(s) if SOUND_STEP_RANGE.contains(&s) => Sound { step: s },
                _ => {
                    return Err(at(
                        step.span(),
                        format!(
                            "sound step must be from {} to {} percent, got {}",
                            SOUND_STEP_RANGE.start(),
                            SOUND_STEP_RANGE.end(),
                            step.get_ref()
                        ),
                    ));
                }
            },
        };
        let runner = match raw.runner.terminal {
            None => Runner::default(),
            Some(t) if t.get_ref().trim().is_empty() => {
                return Err(at(
                    t.span(),
                    "runner terminal must not be empty; use a command such as \"foot\"".into(),
                ));
            }
            Some(t) => Runner {
                terminal: t.get_ref().trim().to_owned(),
            },
        };
        let notices = Notices {
            enabled: raw.notices.enabled.unwrap_or(true),
            timeout: match raw.notices.timeout {
                None => Notices::default().timeout,
                Some(t) => match u64::try_from(*t.get_ref()) {
                    Ok(secs) if NOTICE_TIMEOUT_RANGE.contains(&secs) => {
                        std::time::Duration::from_secs(secs)
                    }
                    _ => {
                        return Err(at(
                            t.span(),
                            format!(
                                "notices timeout must be from {} to {} seconds, got {}",
                                NOTICE_TIMEOUT_RANGE.start(),
                                NOTICE_TIMEOUT_RANGE.end(),
                                t.get_ref()
                            ),
                        ));
                    }
                },
            },
        };
        let mut screenshot = crate::screenshot::Files::default();
        if let Some(d) = raw.screenshot.directory {
            crate::screenshot::check_directory(d.get_ref()).map_err(|e| at(d.span(), e))?;
            screenshot.directory = Some(d.into_inner());
        }
        if let Some(n) = raw.screenshot.name {
            crate::screenshot::check_name(n.get_ref()).map_err(|e| at(n.span(), e))?;
            screenshot.name = n.into_inner();
        }
        let lock = raw.lock.build(at)?;
        let idle = raw.idle.build(at)?;
        let outputs = outputs::build_outputs(raw.output, at, |s| line_of(text, s), &mut warnings)?;
        let inputs = input::build_inputs(raw.input, at, &mut warnings)?;
        if raw.backup.is_some() {
            warnings.push(backup::MOVED_WARNING.to_owned());
        }
        let later = [raw.agent.is_some(), raw.startup_options.is_some()];
        for (name, set) in LATER_SECTIONS.iter().zip(later) {
            if set {
                warnings.push(format!("`[{name}]` is not supported yet and is ignored"));
            }
        }

        Ok(Self {
            modifier,
            modes,
            keyboard,
            startup,
            tree,
            bar,
            sound,
            runner,
            notices,
            screenshot,
            lock,
            idle,
            xwayland: Xwayland {
                enabled: raw.xwayland.enabled.unwrap_or(true),
            },
            outputs,
            inputs,
            theme,
            rules,
            warnings,
        })
    }

    pub fn bindings(&self, mode: &str) -> &[Binding] {
        self.modes.get(mode).map_or(&[], Vec::as_slice)
    }
}

/// `Mod+1`…`Mod+0` and their `Shift` and `Ctrl` forms.
fn workspace_defaults() -> impl Iterator<Item = (&'static str, &'static str)> {
    const KEYS: [(&str, &str, &str, &str); 10] = [
        ("Mod+1", "Mod+Shift+1", "Mod+Ctrl+1", "1"),
        ("Mod+2", "Mod+Shift+2", "Mod+Ctrl+2", "2"),
        ("Mod+3", "Mod+Shift+3", "Mod+Ctrl+3", "3"),
        ("Mod+4", "Mod+Shift+4", "Mod+Ctrl+4", "4"),
        ("Mod+5", "Mod+Shift+5", "Mod+Ctrl+5", "5"),
        ("Mod+6", "Mod+Shift+6", "Mod+Ctrl+6", "6"),
        ("Mod+7", "Mod+Shift+7", "Mod+Ctrl+7", "7"),
        ("Mod+8", "Mod+Shift+8", "Mod+Ctrl+8", "8"),
        ("Mod+9", "Mod+Shift+9", "Mod+Ctrl+9", "9"),
        ("Mod+0", "Mod+Shift+0", "Mod+Ctrl+0", "10"),
    ];
    const COMMANDS: [[&str; 3]; 10] = [
        [
            "workspace 1",
            "move container to workspace 1",
            "move container to workspace 1 follow",
        ],
        [
            "workspace 2",
            "move container to workspace 2",
            "move container to workspace 2 follow",
        ],
        [
            "workspace 3",
            "move container to workspace 3",
            "move container to workspace 3 follow",
        ],
        [
            "workspace 4",
            "move container to workspace 4",
            "move container to workspace 4 follow",
        ],
        [
            "workspace 5",
            "move container to workspace 5",
            "move container to workspace 5 follow",
        ],
        [
            "workspace 6",
            "move container to workspace 6",
            "move container to workspace 6 follow",
        ],
        [
            "workspace 7",
            "move container to workspace 7",
            "move container to workspace 7 follow",
        ],
        [
            "workspace 8",
            "move container to workspace 8",
            "move container to workspace 8 follow",
        ],
        [
            "workspace 9",
            "move container to workspace 9",
            "move container to workspace 9 follow",
        ],
        [
            "workspace 10",
            "move container to workspace 10",
            "move container to workspace 10 follow",
        ],
    ];
    KEYS.into_iter()
        .zip(COMMANDS)
        .flat_map(|((a, b, c, _), [x, y, z])| [(a, x), (b, y), (c, z)])
}

/// The user's bindings on top of `base`: same keys replace, an empty
/// command removes, the same keys twice in the file is an error.
fn merge(
    mut base: Vec<Binding>,
    user: &BTreeMap<String, Spanned<String>>,
    modifier: Modifiers,
    text: &str,
) -> Result<Vec<Binding>, ConfigError> {
    let at = |span: &Range<usize>, message: String| ConfigError {
        line: Some(line_of(text, span)),
        message,
        ..Default::default()
    };
    let mut seen: BTreeMap<KeyCombo, String> = BTreeMap::new();
    for (combo_text, cmd) in user {
        let span = cmd.span();
        let combo = KeyCombo::parse(combo_text, modifier).map_err(|m| at(&span, m))?;
        if let Some(first) = seen.insert(combo.clone(), combo_text.clone()) {
            return Err(at(
                &span,
                format!("`{combo_text}` and `{first}` are the same keys ({combo}), bound twice"),
            ));
        }
        base.retain(|b| b.combo != combo);
        let cmd_text = cmd.get_ref().trim();
        if cmd_text.is_empty() {
            continue;
        }
        let commands = command::parse(cmd_text).map_err(|e| at(&span, e.to_string()))?;
        base.push(Binding {
            combo,
            commands,
            text: cmd_text.to_owned(),
            line: Some(line_of(text, &span)),
            file: None,
        });
    }
    Ok(base)
}

/// The 1-based line of a byte span's start.
pub(crate) fn line_of(text: &str, span: &Range<usize>) -> usize {
    text[..span.start.min(text.len())].matches('\n').count() + 1
}

#[cfg(test)]
mod tests;
