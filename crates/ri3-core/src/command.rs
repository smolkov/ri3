//! Commands: parsing text into [`Command`]s and running them on the tree.
//!
//! Every action is a command (`spec/architecture.md`, Commands). Key
//! bindings, IPC and the config all go through [`run`]. Several commands
//! joined with `;` run in order as one unit: if one fails, the tree is left
//! as it was and no effects happen.

use std::fmt;

use crate::geometry::Direction;
use crate::tree::{Layout, Tree, TreeError, WindowId, WorkspaceTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Focus(Direction),
    FocusParent,
    FocusChild,
    FocusModeToggle,
    Move(Direction),
    MoveToWorkspace {
        target: WorkspaceTarget,
        follow: bool,
    },
    MoveWorkspaceToOutput(Direction),
    Workspace(WorkspaceTarget),
    Layout(Layout),
    LayoutToggleSplit,
    Split(Layout),
    /// `None` toggles.
    Floating(Option<bool>),
    FullscreenToggle,
    Kill,
    Exec(String),
    Reload,
    Exit,
    Mode(String),
    /// A quick panel or sound command, carried out by `ri3-status`.
    Ui(UiAction),
    /// Opens or closes the application runner, `ri3-run`.
    Runner,
    /// Locks the session with the `[lock] command`.
    Lock,
}

/// What `ri3-status` does for a [`Command::Ui`]: open a quick panel, or
/// change the sound (`spec/status-bar.md#quick-panels`, `spec/sound.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    WifiPanel,
    SoundPanel,
    VolumeUp,
    VolumeDown,
    VolumeMuteToggle,
    MicMuteToggle,
    CommandPanel,
}

impl UiAction {
    pub const ALL: [Self; 7] = [
        Self::WifiPanel,
        Self::SoundPanel,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::VolumeMuteToggle,
        Self::MicMuteToggle,
        Self::CommandPanel,
    ];

    /// The command text, which is also the `action` of the `ui` event.
    pub const fn name(self) -> &'static str {
        match self {
            Self::WifiPanel => "wifi-panel",
            Self::SoundPanel => "sound-panel",
            Self::VolumeUp => "volume up",
            Self::VolumeDown => "volume down",
            Self::VolumeMuteToggle => "volume mute toggle",
            Self::MicMuteToggle => "mic mute toggle",
            Self::CommandPanel => "command-panel",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name)
    }
}

/// Something a command asks the compositor to do beyond changing the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Ask the window to close.
    Close(WindowId),
    /// Run a program through `sh -c`.
    Spawn(String),
    Reload,
    Exit,
    /// Switch key binding mode. The caller checks that the mode exists.
    Mode(String),
    /// Pass the action on to `ri3-status` as a `ui` event.
    Ui(UiAction),
    /// Start `ri3-run`, or stop it while it runs.
    Runner,
    /// Lock the session, unless it is locked.
    Lock,
}

/// A command that could not be parsed or run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandError {
    /// The command text that failed.
    pub command: String,
    pub message: String,
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}`: {}", self.command, self.message)
    }
}

impl std::error::Error for CommandError {}

/// One argument of a command, as the command panel asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arg {
    /// One of these words, in this order.
    Words(&'static [&'static str]),
    /// `1` to `10`, `next`, `prev` or `back-and-forth`.
    Workspace,
    /// A key binding mode's name.
    Mode,
    /// Free text, named for the user, such as `program`.
    Text(&'static str),
    /// This word, or nothing.
    Optional(&'static str),
}

impl Arg {
    /// The choices the panel offers; `modes` are the config's mode names.
    /// An empty choice stands for an `Optional` word left out. `Text`
    /// offers none.
    pub fn choices(self, modes: &[String]) -> Vec<String> {
        match self {
            Self::Words(words) => words.iter().map(|w| (*w).to_owned()).collect(),
            Self::Workspace => (1..=10)
                .map(|n| n.to_string())
                .chain(["next", "prev", "back-and-forth"].map(str::to_owned))
                .collect(),
            Self::Mode => modes.to_vec(),
            Self::Text(_) => Vec::new(),
            Self::Optional(word) => vec![String::new(), word.to_owned()],
        }
    }
}

/// A command's name, arguments and one-line description, for the command
/// panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandInfo {
    pub name: &'static str,
    pub args: &'static [Arg],
    pub description: &'static str,
}

const DIRECTIONS: Arg = Arg::Words(&["left", "right", "up", "down"]);

/// Every command, in the order the command panel lists them.
pub const COMMANDS: &[CommandInfo] = &[
    CommandInfo {
        name: "focus",
        args: &[Arg::Words(&[
            "left",
            "right",
            "up",
            "down",
            "parent",
            "child",
            "mode toggle",
        ])],
        description: "Move focus by direction, to the parent or child container, or between tiled and floating windows.",
    },
    CommandInfo {
        name: "move",
        args: &[DIRECTIONS],
        description: "Move the focused container.",
    },
    CommandInfo {
        name: "move container to workspace",
        args: &[Arg::Workspace, Arg::Optional("follow")],
        description: "Move the focused container to a workspace; with `follow`, switch there too.",
    },
    CommandInfo {
        name: "move workspace to output",
        args: &[DIRECTIONS],
        description: "Move the current workspace to the output in that direction.",
    },
    CommandInfo {
        name: "workspace",
        args: &[Arg::Workspace],
        description: "Switch to a workspace.",
    },
    CommandInfo {
        name: "layout",
        args: &[Arg::Words(&[
            "splith",
            "splitv",
            "tabbed",
            "stacked",
            "toggle split",
        ])],
        description: "Change the layout of the focused container's parent.",
    },
    CommandInfo {
        name: "split",
        args: &[Arg::Words(&["horizontal", "vertical"])],
        description: "Open the next window beside the focused one in that direction.",
    },
    CommandInfo {
        name: "floating",
        args: &[Arg::Words(&["enable", "disable", "toggle"])],
        description: "Make the focused window float, or tile it again.",
    },
    CommandInfo {
        name: "fullscreen toggle",
        args: &[],
        description: "Show the focused window over the whole output.",
    },
    CommandInfo {
        name: "kill",
        args: &[],
        description: "Close the focused window, or every window in the focused container.",
    },
    CommandInfo {
        name: "exec",
        args: &[Arg::Text("program")],
        description: "Start a program.",
    },
    CommandInfo {
        name: "reload",
        args: &[],
        description: "Read the config file again.",
    },
    CommandInfo {
        name: "exit",
        args: &[],
        description: "End the session.",
    },
    CommandInfo {
        name: "mode",
        args: &[Arg::Mode],
        description: "Switch to a key binding mode; `mode default` goes back.",
    },
    CommandInfo {
        name: "runner",
        args: &[],
        description: "Open or close the application runner.",
    },
    CommandInfo {
        name: "lock",
        args: &[],
        description: "Lock the session.",
    },
    CommandInfo {
        name: "command-panel",
        args: &[],
        description: "Open or close the command panel.",
    },
    CommandInfo {
        name: "wifi-panel",
        args: &[],
        description: "Open or close the Wi-Fi quick panel.",
    },
    CommandInfo {
        name: "sound-panel",
        args: &[],
        description: "Open or close the sound quick panel.",
    },
    CommandInfo {
        name: "volume",
        args: &[Arg::Words(&["up", "down", "mute toggle"])],
        description: "Change the output volume by `[sound] step`, or mute it.",
    },
    CommandInfo {
        name: "mic mute toggle",
        args: &[],
        description: "Mute or unmute the default microphone.",
    },
];

/// Splits a command line at `;` outside quotes. Quotes and backslashes
/// are read as `sh` reads them, so an `exec` line quoted for `sh`, such
/// as the runner sends, stays one command.
fn split_chain(text: &str) -> Vec<&str> {
    #[derive(PartialEq)]
    enum Quote {
        None,
        Single,
        Double,
    }
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quote = Quote::None;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match (&quote, c) {
            (Quote::Single, '\'') | (Quote::Double, '"') => quote = Quote::None,
            (Quote::None | Quote::Double, '\\') => escaped = true,
            (Quote::None, '\'') => quote = Quote::Single,
            (Quote::None, '"') => quote = Quote::Double,
            (Quote::None, ';') => {
                parts.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
        .into_iter()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect()
}

/// Parses one command line, which may hold several commands joined by `;`.
pub fn parse(text: &str) -> Result<Vec<Command>, CommandError> {
    let parts = split_chain(text);
    if parts.is_empty() {
        return Err(CommandError {
            command: text.trim().to_owned(),
            message: "empty command".into(),
        });
    }
    parts
        .into_iter()
        .map(|p| {
            Command::parse(p).map_err(|message| CommandError {
                command: p.to_owned(),
                message,
            })
        })
        .collect()
}

impl Command {
    /// Parses a single command, without `;`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let dir = |w: Option<&&str>| -> Result<Direction, String> {
            w.and_then(|w| w.parse().ok())
                .ok_or_else(|| "needs a direction: left, right, up or down".to_owned())
        };
        let ws = |w: Option<&&str>| -> Result<WorkspaceTarget, String> {
            let w = w.ok_or("needs a workspace: 1 to 10, next, prev or back-and-forth")?;
            WorkspaceTarget::parse(w).map_err(|e| e.to_string())
        };
        let end = |rest: &[&str], cmd: Self| -> Result<Self, String> {
            match rest {
                [] => Ok(cmd),
                [extra, ..] => Err(format!("unexpected `{extra}`")),
            }
        };
        match words.as_slice() {
            [] => Err("empty command".into()),
            ["focus", "parent", rest @ ..] => end(rest, Self::FocusParent),
            ["focus", "child", rest @ ..] => end(rest, Self::FocusChild),
            ["focus", "mode", "toggle", rest @ ..] => end(rest, Self::FocusModeToggle),
            ["focus", rest @ ..] => {
                end(&rest[1.min(rest.len())..], Self::Focus(dir(rest.first())?))
            }
            ["move", "container" | "window", "to", "workspace", rest @ ..] => {
                let target = ws(rest.first())?;
                match &rest[1.min(rest.len())..] {
                    [] => Ok(Self::MoveToWorkspace {
                        target,
                        follow: false,
                    }),
                    ["follow"] => Ok(Self::MoveToWorkspace {
                        target,
                        follow: true,
                    }),
                    [extra, ..] => Err(format!("unexpected `{extra}`; only `follow` may follow")),
                }
            }
            ["move", "workspace", "to", "output", rest @ ..] => end(
                &rest[1.min(rest.len())..],
                Self::MoveWorkspaceToOutput(dir(rest.first())?),
            ),
            ["move", rest @ ..] => end(&rest[1.min(rest.len())..], Self::Move(dir(rest.first())?)),
            ["workspace", rest @ ..] => end(
                &rest[1.min(rest.len())..],
                Self::Workspace(ws(rest.first())?),
            ),
            ["layout", "toggle", "split", rest @ ..] => end(rest, Self::LayoutToggleSplit),
            ["layout", l, rest @ ..] => {
                let layout = match *l {
                    "splith" => Layout::SplitH,
                    "splitv" => Layout::SplitV,
                    "tabbed" => Layout::Tabbed,
                    "stacked" | "stacking" => Layout::Stacked,
                    other => {
                        return Err(format!(
                            "unknown layout `{other}`; use splith, splitv, tabbed, stacked or toggle split"
                        ));
                    }
                };
                end(rest, Self::Layout(layout))
            }
            ["layout"] => {
                Err("needs a layout: splith, splitv, tabbed, stacked or toggle split".into())
            }
            ["split", s, rest @ ..] => {
                let layout = match *s {
                    "horizontal" | "h" => Layout::SplitH,
                    "vertical" | "v" => Layout::SplitV,
                    other => {
                        return Err(format!(
                            "unknown split `{other}`; use horizontal or vertical"
                        ));
                    }
                };
                end(rest, Self::Split(layout))
            }
            ["split"] => Err("needs a direction: horizontal or vertical".into()),
            ["floating", s, rest @ ..] => {
                let enable = match *s {
                    "enable" => Some(true),
                    "disable" => Some(false),
                    "toggle" => None,
                    other => {
                        return Err(format!("unknown `{other}`; use enable, disable or toggle"));
                    }
                };
                end(rest, Self::Floating(enable))
            }
            ["floating"] => Err("needs enable, disable or toggle".into()),
            ["fullscreen", "toggle", rest @ ..] | ["fullscreen", rest @ ..] => {
                end(rest, Self::FullscreenToggle)
            }
            ["kill", rest @ ..] => end(rest, Self::Kill),
            ["exec", ..] => {
                let program = text.trim_start()["exec".len()..].trim();
                let program = program
                    .strip_prefix('"')
                    .and_then(|p| p.strip_suffix('"'))
                    .unwrap_or(program);
                if program.is_empty() {
                    Err("needs a program to start".into())
                } else {
                    Ok(Self::Exec(program.to_owned()))
                }
            }
            ["reload", rest @ ..] => end(rest, Self::Reload),
            ["exit", rest @ ..] => end(rest, Self::Exit),
            ["mode", name, rest @ ..] => end(rest, Self::Mode((*name).to_owned())),
            ["mode"] => Err("needs a mode name".into()),
            ["wifi-panel", rest @ ..] => end(rest, Self::Ui(UiAction::WifiPanel)),
            ["sound-panel", rest @ ..] => end(rest, Self::Ui(UiAction::SoundPanel)),
            ["volume", "up", rest @ ..] => end(rest, Self::Ui(UiAction::VolumeUp)),
            ["volume", "down", rest @ ..] => end(rest, Self::Ui(UiAction::VolumeDown)),
            ["volume", "mute", "toggle", rest @ ..] => {
                end(rest, Self::Ui(UiAction::VolumeMuteToggle))
            }
            ["volume", ..] => Err("needs up, down or mute toggle".into()),
            ["mic", "mute", "toggle", rest @ ..] => end(rest, Self::Ui(UiAction::MicMuteToggle)),
            ["mic", ..] => Err("needs mute toggle".into()),
            ["runner", rest @ ..] => end(rest, Self::Runner),
            ["lock", rest @ ..] => end(rest, Self::Lock),
            ["command-panel", rest @ ..] => end(rest, Self::Ui(UiAction::CommandPanel)),
            [name, ..] => Err(format!("unknown command `{name}`")),
        }
    }

    /// Whether the command opens or closes a surface that takes the
    /// keyboard: a panel or the runner.
    pub fn opens_panel(&self) -> bool {
        matches!(
            self,
            Self::Runner
                | Self::Ui(UiAction::WifiPanel | UiAction::SoundPanel | UiAction::CommandPanel)
        )
    }

    /// Runs the command on the tree. Returns what the compositor must do
    /// besides.
    pub fn execute(&self, tree: &mut Tree) -> Result<Vec<Effect>, TreeError> {
        match self {
            Self::Focus(d) => tree.focus_direction(*d),
            Self::FocusParent => tree.focus_parent(),
            Self::FocusChild => tree.focus_child(),
            Self::FocusModeToggle => tree.focus_mode_toggle(),
            Self::Move(d) => tree.move_direction(*d)?,
            Self::MoveToWorkspace { target, follow } => tree.move_to_workspace(*target, *follow)?,
            Self::MoveWorkspaceToOutput(d) => tree.move_workspace_to_output(*d),
            Self::Workspace(t) => tree.switch_workspace(*t),
            Self::Layout(l) => tree.set_layout(*l),
            Self::LayoutToggleSplit => tree.toggle_split(),
            Self::Split(l) => tree.split(*l)?,
            Self::Floating(e) => tree.set_floating(*e)?,
            Self::FullscreenToggle => tree.fullscreen_toggle()?,
            Self::Kill => {
                let focused = tree.focused();
                let mut windows: Vec<WindowId> = tree
                    .windows()
                    .filter(|&(_, n)| tree.is_within(n, focused))
                    .map(|(w, _)| w)
                    .collect();
                if windows.is_empty() {
                    return Err(TreeError::NothingFocused);
                }
                windows.sort();
                return Ok(windows.into_iter().map(Effect::Close).collect());
            }
            Self::Exec(p) => return Ok(vec![Effect::Spawn(p.clone())]),
            Self::Reload => return Ok(vec![Effect::Reload]),
            Self::Exit => return Ok(vec![Effect::Exit]),
            Self::Mode(m) => return Ok(vec![Effect::Mode(m.clone())]),
            Self::Ui(a) => return Ok(vec![Effect::Ui(*a)]),
            Self::Runner => return Ok(vec![Effect::Runner]),
            Self::Lock => return Ok(vec![Effect::Lock]),
        }
        Ok(Vec::new())
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ws = |t: &WorkspaceTarget| match t {
            WorkspaceTarget::Number(n) => n.to_string(),
            WorkspaceTarget::Next => "next".into(),
            WorkspaceTarget::Prev => "prev".into(),
            WorkspaceTarget::BackAndForth => "back-and-forth".into(),
        };
        let layout = |l: &Layout| match l {
            Layout::SplitH => "splith",
            Layout::SplitV => "splitv",
            Layout::Tabbed => "tabbed",
            Layout::Stacked => "stacked",
        };
        match self {
            Self::Focus(d) => write!(f, "focus {d}"),
            Self::FocusParent => f.write_str("focus parent"),
            Self::FocusChild => f.write_str("focus child"),
            Self::FocusModeToggle => f.write_str("focus mode toggle"),
            Self::Move(d) => write!(f, "move {d}"),
            Self::MoveToWorkspace { target, follow } => {
                write!(f, "move container to workspace {}", ws(target))?;
                if *follow {
                    f.write_str(" follow")?;
                }
                Ok(())
            }
            Self::MoveWorkspaceToOutput(d) => write!(f, "move workspace to output {d}"),
            Self::Workspace(t) => write!(f, "workspace {}", ws(t)),
            Self::Layout(l) => write!(f, "layout {}", layout(l)),
            Self::LayoutToggleSplit => f.write_str("layout toggle split"),
            Self::Split(Layout::SplitV) => f.write_str("split vertical"),
            Self::Split(_) => f.write_str("split horizontal"),
            Self::Floating(Some(true)) => f.write_str("floating enable"),
            Self::Floating(Some(false)) => f.write_str("floating disable"),
            Self::Floating(None) => f.write_str("floating toggle"),
            Self::FullscreenToggle => f.write_str("fullscreen toggle"),
            Self::Kill => f.write_str("kill"),
            Self::Exec(p) => write!(f, "exec {p}"),
            Self::Reload => f.write_str("reload"),
            Self::Exit => f.write_str("exit"),
            Self::Mode(m) => write!(f, "mode {m}"),
            Self::Ui(a) => f.write_str(a.name()),
            Self::Runner => f.write_str("runner"),
            Self::Lock => f.write_str("lock"),
        }
    }
}

/// Parses and runs a command line. On any error the tree is unchanged.
pub fn run(tree: &mut Tree, text: &str) -> Result<Vec<Effect>, CommandError> {
    let commands = parse(text)?;
    run_parsed(tree, &commands)
}

/// Runs parsed commands as one unit. On any error the tree is unchanged.
pub fn run_parsed(tree: &mut Tree, commands: &[Command]) -> Result<Vec<Effect>, CommandError> {
    let before = tree.clone();
    let mut effects = Vec::new();
    for c in commands {
        match c.execute(tree) {
            Ok(e) => effects.extend(e),
            Err(e) => {
                *tree = before;
                return Err(CommandError {
                    command: c.to_string(),
                    message: e.to_string(),
                });
            }
        }
    }
    Ok(effects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;
    use crate::tree::{TreeOptions, WindowInfo};

    fn tree_with(n: u64) -> Tree {
        let mut t = Tree::new(TreeOptions::default());
        t.add_output("DP-1", Rect::new(0, 0, 1920, 1080));
        for i in 1..=n {
            t.add_window(WindowId(i), WindowInfo::default());
        }
        t
    }

    fn err(text: &str) -> String {
        parse(text).unwrap_err().to_string()
    }

    #[test]
    fn every_command_round_trips_through_display() {
        for text in [
            "focus left",
            "focus parent",
            "focus child",
            "focus mode toggle",
            "move down",
            "move container to workspace 3",
            "move container to workspace next follow",
            "move workspace to output right",
            "workspace 10",
            "workspace back-and-forth",
            "layout tabbed",
            "layout toggle split",
            "split vertical",
            "floating toggle",
            "fullscreen toggle",
            "kill",
            "exec foot -e htop",
            "reload",
            "exit",
            "mode resize",
            "wifi-panel",
            "sound-panel",
            "volume up",
            "volume down",
            "volume mute toggle",
            "mic mute toggle",
            "runner",
            "lock",
            "command-panel",
        ] {
            let cmds = parse(text).unwrap();
            assert_eq!(cmds.len(), 1, "{text}");
            assert_eq!(cmds[0].to_string(), text);
        }
    }

    #[test]
    fn registry_covers_every_command_name() {
        for text in [
            "focus left",
            "kill",
            "mode x",
            "exec x",
            "wifi-panel",
            "volume up",
            "mic mute toggle",
            "runner",
        ] {
            let first = text.split(' ').next().unwrap();
            assert!(COMMANDS.iter().any(|c| c.name.starts_with(first)), "{text}");
        }
    }

    /// Every line the command panel can build parses, as one command.
    #[test]
    fn every_choice_in_the_registry_parses() {
        let modes = vec!["default".to_owned(), "resize".to_owned()];
        let mut count = 0;
        for info in COMMANDS {
            let mut lines = vec![info.name.to_owned()];
            for arg in info.args {
                let choices = match arg {
                    Arg::Text(_) => vec!["foot -e htop".to_owned()],
                    a => a.choices(&modes),
                };
                assert!(!choices.is_empty(), "{}", info.name);
                lines = lines
                    .iter()
                    .flat_map(|l| {
                        choices.iter().map(move |c| {
                            if c.is_empty() {
                                l.clone()
                            } else {
                                format!("{l} {c}")
                            }
                        })
                    })
                    .collect();
            }
            for line in lines {
                let cmds = parse(&line).unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(cmds.len(), 1, "{line}");
                count += 1;
            }
        }
        assert!(count > 60, "{count}");
    }

    #[test]
    fn panels_and_the_runner_open_surfaces() {
        let opens = |t: &str| parse(t).unwrap()[0].opens_panel();
        assert!(opens("runner"));
        assert!(opens("wifi-panel"));
        assert!(opens("command-panel"));
        assert!(!opens("volume up"));
        assert!(!opens("kill"));
    }

    #[test]
    fn chains_split_at_semicolons_outside_quotes() {
        let cmds = parse("workspace 2; exec \"echo a; echo b\" ; kill").unwrap();
        assert_eq!(
            cmds,
            [
                Command::Workspace(WorkspaceTarget::Number(2)),
                Command::Exec("echo a; echo b".into()),
                Command::Kill,
            ]
        );
    }

    #[test]
    fn chains_read_quotes_and_backslashes_like_sh() {
        let line = r#"exec 'a;b' 'say "hi"; x' 'it'\''s;' \; "q\";" ; kill"#;
        let cmds = parse(line).unwrap();
        assert_eq!(cmds.len(), 2, "{cmds:?}");
        assert_eq!(
            cmds[0],
            Command::Exec(r#"'a;b' 'say "hi"; x' 'it'\''s;' \; "q\";""#.into())
        );
        assert_eq!(cmds[1], Command::Kill);
    }

    #[test]
    fn errors_name_the_command_and_the_problem() {
        assert_eq!(err("jump 3"), "`jump 3`: unknown command `jump`");
        assert_eq!(
            err("workspace 11"),
            "`workspace 11`: workspace must be a number from 1 to 10, got `11`"
        );
        assert_eq!(
            err("focus sideways"),
            "`focus sideways`: needs a direction: left, right, up or down"
        );
        assert_eq!(err("kill now"), "`kill now`: unexpected `now`");
        assert_eq!(err("exec"), "`exec`: needs a program to start");
        assert_eq!(err("  ;  "), "`;`: empty command");
        assert_eq!(
            err("volume loud"),
            "`volume loud`: needs up, down or mute toggle"
        );
        assert_eq!(err("wifi-panel now"), "`wifi-panel now`: unexpected `now`");
    }

    #[test]
    fn effects_for_exec_kill_and_mode() {
        let mut t = tree_with(2);
        assert_eq!(
            run(&mut t, "exec foot; mode resize").unwrap(),
            [Effect::Spawn("foot".into()), Effect::Mode("resize".into())]
        );
        assert_eq!(run(&mut t, "kill").unwrap(), [Effect::Close(WindowId(2))]);
        run(&mut t, "focus parent").unwrap();
        assert_eq!(
            run(&mut t, "kill").unwrap(),
            [Effect::Close(WindowId(1)), Effect::Close(WindowId(2))]
        );
    }

    #[test]
    fn ui_commands_are_effects_with_their_names() {
        let mut t = tree_with(1);
        assert_eq!(
            run(&mut t, "volume up; sound-panel").unwrap(),
            [
                Effect::Ui(UiAction::VolumeUp),
                Effect::Ui(UiAction::SoundPanel)
            ]
        );
        for a in UiAction::ALL {
            assert_eq!(UiAction::from_name(a.name()), Some(a));
            assert_eq!(parse(a.name()).unwrap(), [Command::Ui(a)]);
        }
        assert_eq!(UiAction::from_name("volume"), None);
    }

    #[test]
    fn a_failing_chain_changes_nothing() {
        let mut t = tree_with(2);
        let before = t.keyboard_focus();
        let e = run(&mut t, "workspace 3; fullscreen toggle").unwrap_err();
        assert_eq!(e.command, "fullscreen toggle");
        assert_eq!(t.keyboard_focus(), before);
        assert_eq!(t.workspace_num(t.focused_workspace()), 1);
    }

    #[test]
    fn commands_change_the_tree() {
        let mut t = tree_with(3);
        run(&mut t, "focus left; focus left").unwrap();
        assert_eq!(t.keyboard_focus(), Some(WindowId(1)));
        run(&mut t, "move container to workspace 2 follow").unwrap();
        assert_eq!(t.workspace_num(t.focused_workspace()), 2);
        assert_eq!(t.keyboard_focus(), Some(WindowId(1)));
    }
}
