//! The command panel's list (`spec/panels.md#command-panel`): every
//! command from the registry, recent lines first, and the steps that ask
//! for a command's arguments. No window and no I/O here: keys go in,
//! rows and the line to run come out.

use ri3_core::command::{self, Arg, COMMANDS, CommandInfo};
use ri3_core::ipc::Bindings;
use ri3_ui::Key;
use ri3_ui::list::{Action, Candidate, List};
use ri3_ui::list_view::{Content, ROWS};

/// The history file, of command lines.
pub const HISTORY: &str = "command-history";

/// What a key or click asks of the panel's owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Close,
    /// Send this line to `ri3`.
    Run(String),
}

/// A row of the command list.
enum Item {
    /// A line run before.
    Recent(String),
    Command(&'static CommandInfo),
}

/// Asking for a command's arguments.
struct Steps {
    info: &'static CommandInfo,
    /// The words chosen so far, one per step taken; empty for an
    /// `Optional` word left out.
    chosen: Vec<String>,
    /// The current step's choices.
    choices: Vec<String>,
    /// The command list's query, given back when `Backspace` leaves.
    top_query: String,
}

impl Steps {
    fn arg(&self) -> Arg {
        self.info.args[self.chosen.len()]
    }

    /// The command and the words chosen so far.
    fn line(&self) -> String {
        join(self.info.name, &self.chosen)
    }
}

pub struct Commands {
    /// Bound keys by the line they run, as `Command` shows it.
    keys: Vec<(String, String)>,
    modes: Vec<String>,
    items: Vec<Item>,
    steps: Option<Steps>,
    list: List,
    /// Why the last line failed, shown under the query.
    pub error: Option<String>,
}

/// `name` followed by the words that are not empty.
fn join(name: &str, words: &[String]) -> String {
    std::iter::once(name)
        .chain(words.iter().map(String::as_str).filter(|w| !w.is_empty()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A single command as `Command` shows it, so spacing and aliases do not
/// matter; `None` for a chain or a line that does not parse.
pub fn normalize(line: &str) -> Option<String> {
    match command::parse(line).ok()?.as_slice() {
        [c] => Some(c.to_string()),
        _ => None,
    }
}

/// Whether running `line` opens a surface that takes the keyboard.
pub fn opens_panel(line: &str) -> bool {
    command::parse(line).is_ok_and(|cs| cs.iter().any(command::Command::opens_panel))
}

/// `Super+Shift+p` as `Super+Shift+P`, `Super+return` as `Super+Return`.
fn pretty_keys(keys: &str) -> String {
    match keys.rsplit_once('+') {
        Some((mods, key)) => format!("{mods}+{}", capitalize(key)),
        None => capitalize(keys),
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The registry entry a line belongs to: the longest name it starts
/// with, word for word.
fn info_of(line: &str) -> Option<&'static CommandInfo> {
    COMMANDS
        .iter()
        .filter(|c| line == c.name || line.starts_with(&format!("{} ", c.name)))
        .max_by_key(|c| c.name.len())
}

/// Candidates kept in the order given when scores tie.
fn in_order(i: usize) -> String {
    format!("{i:04}")
}

impl Commands {
    /// The panel as it opens: `recent` lines (from the history; those
    /// that no longer parse are left out), then every command.
    pub fn new(bindings: &Bindings, recent: &[String]) -> Self {
        let mut keys: Vec<(String, String)> = Vec::new();
        for b in &bindings.bindings {
            if let Some(line) = normalize(&b.command)
                && !keys.iter().any(|(l, _)| *l == line)
            {
                keys.push((line, pretty_keys(&b.keys)));
            }
        }
        let mut items: Vec<Item> = recent
            .iter()
            .filter(|l| command::parse(l).is_ok())
            .map(|l| Item::Recent(l.clone()))
            .collect();
        items.extend(COMMANDS.iter().map(Item::Command));
        let mut panel = Self {
            keys,
            modes: bindings.modes.clone(),
            items,
            steps: None,
            list: List::new(Vec::new(), ROWS),
            error: None,
        };
        panel.list = panel.top_list();
        panel
    }

    fn top_list(&self) -> List {
        let candidates = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| match item {
                Item::Recent(line) => {
                    let mut fields = vec![(line.clone(), 2)];
                    fields.extend(info_of(line).map(|c| (c.description.to_owned(), 1)));
                    Candidate {
                        fields,
                        name: in_order(i),
                        recent: Some(i),
                    }
                }
                Item::Command(c) => Candidate {
                    fields: vec![(c.name.to_owned(), 2), (c.description.to_owned(), 1)],
                    name: in_order(i),
                    recent: None,
                },
            })
            .collect();
        List::new(candidates, ROWS)
    }

    /// Starts the current step: its choices, with an empty query.
    fn start_step(&mut self) {
        let Some(steps) = &mut self.steps else {
            return;
        };
        steps.choices = steps.arg().choices(&self.modes);
        let candidates = steps
            .choices
            .iter()
            .enumerate()
            .map(|(i, c)| Candidate {
                fields: vec![(choice_label(steps.arg(), c), 1)],
                name: in_order(i),
                recent: None,
            })
            .collect();
        self.list = List::new(candidates, ROWS);
    }

    pub fn query(&self) -> &str {
        self.list.query()
    }

    /// What stands before the query while asking for arguments.
    pub fn prefix(&self) -> Option<String> {
        self.steps.as_ref().map(Steps::line)
    }

    pub fn key(&mut self, key: &Key) -> Outcome {
        if *key != Key::Enter {
            self.error = None;
        }
        if *key == Key::Backspace && self.list.query().is_empty() && self.steps.is_some() {
            self.back();
            return Outcome::None;
        }
        match self.list.key(key) {
            Action::None => Outcome::None,
            Action::Close => Outcome::Close,
            Action::Activate(i) => self.activate(i),
        }
    }

    /// A click on shown row `row`.
    pub fn click(&mut self, row: usize) -> Outcome {
        self.error = None;
        if self.list.matches().is_empty() {
            return self.activate(None);
        }
        match self.list.click(row) {
            Action::Activate(i) => self.activate(i),
            _ => Outcome::None,
        }
    }

    pub fn scroll(&mut self, lines: i32) {
        self.list.scroll(lines);
    }

    /// `Backspace` with an empty query: one step back, or out of the
    /// steps to the command list with the query it had.
    fn back(&mut self) {
        let Some(steps) = &mut self.steps else {
            return;
        };
        if steps.chosen.pop().is_some() {
            self.start_step();
            return;
        }
        let query = std::mem::take(&mut steps.top_query);
        self.steps = None;
        self.list = self.top_list();
        self.list.set_query(&query);
    }

    fn activate(&mut self, i: Option<usize>) -> Outcome {
        let query = self.list.query().trim().to_owned();
        let Some(steps) = &mut self.steps else {
            return match i.map(|i| &self.items[i]) {
                Some(Item::Recent(line)) => Outcome::Run(line.clone()),
                Some(Item::Command(info)) if info.args.is_empty() => {
                    Outcome::Run(info.name.to_owned())
                }
                Some(Item::Command(info)) => {
                    self.steps = Some(Steps {
                        info,
                        chosen: Vec::new(),
                        choices: Vec::new(),
                        top_query: self.list.query().to_owned(),
                    });
                    self.start_step();
                    Outcome::None
                }
                // Nothing matches: the query as a raw command line.
                None if !query.is_empty() => Outcome::Run(query),
                None => Outcome::None,
            };
        };
        let word = match (steps.arg(), i) {
            (Arg::Text(_), _) | (_, None) if query.is_empty() => return Outcome::None,
            (Arg::Text(_), _) | (_, None) => query,
            (_, Some(i)) => steps.choices[i].clone(),
        };
        steps.chosen.push(word);
        if steps.chosen.len() < steps.info.args.len() {
            self.start_step();
            return Outcome::None;
        }
        Outcome::Run(steps.line())
    }

    /// The key bound to `line`, if any.
    fn key_for(&self, line: &str) -> Option<String> {
        let line = normalize(line)?;
        self.keys
            .iter()
            .find(|(l, _)| *l == line)
            .map(|(_, k)| k.clone())
    }

    /// The line `info` with `chosen` runs when the steps left need no
    /// choice: one word, or an `Optional` one left out.
    fn completed(info: &CommandInfo, chosen: &[String]) -> Option<String> {
        let mut words = chosen.to_vec();
        for arg in &info.args[chosen.len()..] {
            match arg {
                Arg::Words([one]) => words.push((*one).to_owned()),
                Arg::Optional(_) => {}
                _ => return None,
            }
        }
        Some(join(info.name, &words))
    }

    /// The rows shown: what each shows, and whether it is selected.
    pub fn rows(&self) -> Vec<(Content, bool)> {
        if self.list.matches().is_empty() {
            let query = self.list.query().trim();
            let message = match &self.steps {
                Some(s) if query.is_empty() => match s.arg() {
                    Arg::Text(what) => format!("Type the {what}"),
                    _ => "No match".to_owned(),
                },
                None if query.is_empty() => "No match".to_owned(),
                Some(s) => format!("Run \"{} {query}\"", s.line()),
                None => format!("Run \"{query}\""),
            };
            return vec![(Content::Message(message), !query.is_empty())];
        }
        self.list
            .visible()
            .map(|(i, selected)| (self.row(i), selected))
            .collect()
    }

    fn row(&self, i: usize) -> Content {
        if let Some(s) = &self.steps {
            let choice = &s.choices[i];
            let mut chosen = s.chosen.clone();
            chosen.push(choice.clone());
            return Content::Item {
                name: choice_label(s.arg(), choice),
                description: None,
                key: Self::completed(s.info, &chosen).and_then(|l| self.key_for(&l)),
            };
        }
        match &self.items[i] {
            Item::Recent(line) => Content::Item {
                name: line.clone(),
                description: info_of(line).map(|c| c.description.to_owned()),
                key: self.key_for(line),
            },
            Item::Command(c) => Content::Item {
                name: c.name.to_owned(),
                description: Some(c.description.to_owned()),
                key: Self::completed(c, &[]).and_then(|l| self.key_for(&l)),
            },
        }
    }
}

/// How a choice is shown: an `Optional` word left out as `(no <word>)`.
fn choice_label(arg: Arg, choice: &str) -> String {
    match arg {
        Arg::Optional(word) if choice.is_empty() => {
            format!("(no {word})")
        }
        _ => choice.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ri3_core::config::{Config, DEFAULT_MODE};

    fn panel(recent: &[&str]) -> Commands {
        let config = Config::parse(
            "[keys.bindings]\n\"Mod+Shift+f\" = \"floating   enable\"\n\
             \"Mod+x\" = \"kill; kill\"\n[keys.modes.resize]\n\"Escape\" = \"mode default\"\n",
        )
        .unwrap();
        let recent: Vec<String> = recent.iter().map(|s| (*s).to_owned()).collect();
        Commands::new(&Bindings::new(&config, DEFAULT_MODE), &recent)
    }

    fn type_(p: &mut Commands, text: &str) {
        for c in text.chars() {
            p.key(&Key::Text(c.to_string()));
        }
    }

    fn names(p: &Commands) -> Vec<String> {
        p.rows()
            .into_iter()
            .map(|(c, _)| match c {
                Content::Item { name, .. }
                | Content::Message(name)
                | Content::Swatches { name, .. } => name,
            })
            .collect()
    }

    fn key_of(p: &Commands, name: &str) -> Option<String> {
        p.rows().into_iter().find_map(|(c, _)| match c {
            Content::Item { name: n, key, .. } if n == name => key,
            _ => None,
        })
    }

    #[test]
    fn recent_lines_first_then_the_registry_in_order() {
        let p = panel(&["workspace 2", "no such command", "kill"]);
        let n = names(&p);
        assert_eq!(&n[..4], ["workspace 2", "kill", "focus", "move"]);
    }

    #[test]
    fn the_theme_panel_is_found_by_its_words() {
        for q in ["theme-panel", "theme panel", "themes"] {
            let mut p = panel(&[]);
            type_(&mut p, q);
            assert_eq!(
                p.key(&Key::Enter),
                Outcome::Run("theme-panel".into()),
                "{q}"
            );
        }
    }

    #[test]
    fn a_command_without_arguments_runs_at_once() {
        let mut p = panel(&[]);
        type_(&mut p, "wifi");
        assert_eq!(names(&p)[0], "wifi-panel");
        assert_eq!(p.key(&Key::Enter), Outcome::Run("wifi-panel".into()));
        assert_eq!(p.key(&Key::Escape), Outcome::Close);
    }

    #[test]
    fn arguments_are_asked_for_in_steps() {
        let mut p = panel(&[]);
        type_(&mut p, "move container");
        assert_eq!(names(&p)[0], "move container to workspace");
        assert_eq!(p.key(&Key::Enter), Outcome::None);
        assert_eq!(p.prefix().as_deref(), Some("move container to workspace"));
        assert_eq!(p.query(), "");
        assert_eq!(&names(&p)[..3], ["1", "2", "3"]);
        type_(&mut p, "3");
        assert_eq!(p.key(&Key::Enter), Outcome::None);
        assert_eq!(p.prefix().as_deref(), Some("move container to workspace 3"));
        assert_eq!(names(&p), ["(no follow)", "follow"]);
        assert_eq!(
            p.key(&Key::Enter),
            Outcome::Run("move container to workspace 3".into())
        );
    }

    #[test]
    fn backspace_on_an_empty_query_goes_back() {
        let mut p = panel(&[]);
        type_(&mut p, "move cont");
        p.key(&Key::Enter);
        type_(&mut p, "3");
        p.key(&Key::Enter);
        p.key(&Key::Backspace);
        assert_eq!(p.prefix().as_deref(), Some("move container to workspace"));
        p.key(&Key::Backspace);
        assert_eq!(p.prefix(), None);
        assert_eq!(p.query(), "move cont");
        // Backspace with a query only edits it.
        p.key(&Key::Backspace);
        assert_eq!(p.query(), "move con");
    }

    #[test]
    fn text_and_mode_steps() {
        let mut p = panel(&[]);
        type_(&mut p, "exec");
        p.key(&Key::Enter);
        assert_eq!(names(&p), ["Type the program"]);
        assert_eq!(p.key(&Key::Enter), Outcome::None);
        type_(&mut p, "foot -e htop");
        assert_eq!(names(&p), ["Run \"exec foot -e htop\""]);
        assert_eq!(p.key(&Key::Enter), Outcome::Run("exec foot -e htop".into()));

        let mut p = panel(&[]);
        type_(&mut p, "mode");
        p.key(&Key::Enter);
        assert_eq!(names(&p), ["default", "resize"]);
        p.key(&Key::Down);
        assert_eq!(p.key(&Key::Enter), Outcome::Run("mode resize".into()));
    }

    #[test]
    fn a_choice_that_is_not_offered_is_run_as_typed() {
        let mut p = panel(&[]);
        type_(&mut p, "workspace");
        p.key(&Key::Enter);
        type_(&mut p, "11");
        assert_eq!(names(&p), ["Run \"workspace 11\""]);
        assert_eq!(p.key(&Key::Enter), Outcome::Run("workspace 11".into()));
    }

    #[test]
    fn no_match_runs_the_query_as_a_command_line() {
        let mut p = panel(&[]);
        type_(&mut p, "zzz");
        assert_eq!(names(&p), ["Run \"zzz\""]);
        assert_eq!(p.click(0), Outcome::Run("zzz".into()));
    }

    #[test]
    fn rows_show_their_keys() {
        let mut p = panel(&["workspace 2"]);
        assert_eq!(key_of(&p, "workspace 2").as_deref(), Some("Super+2"));
        type_(&mut p, "panel");
        assert_eq!(
            key_of(&p, "command-panel").as_deref(),
            Some("Super+Shift+P")
        );
        p.key(&Key::Clear);
        type_(&mut p, "runner");
        assert_eq!(key_of(&p, "runner").as_deref(), Some("Super+D"));
        p.key(&Key::Clear);
        // `kill` is bound only in a chain.
        assert_eq!(key_of(&p, "kill"), None);
        assert_eq!(key_of(&p, "workspace"), None);
        type_(&mut p, "move container");
        p.key(&Key::Enter);
        // With the `Optional` step left out.
        assert_eq!(key_of(&p, "3").as_deref(), Some("Super+Shift+3"));
        type_(&mut p, "3");
        p.key(&Key::Enter);
        assert_eq!(key_of(&p, "(no follow)").as_deref(), Some("Super+Shift+3"));
        assert_eq!(key_of(&p, "follow").as_deref(), Some("Super+Ctrl+3"));
        // A binding written with other spacing.
        let mut p = panel(&[]);
        type_(&mut p, "floating");
        p.key(&Key::Enter);
        assert_eq!(key_of(&p, "enable").as_deref(), Some("Super+Shift+F"));
        assert_eq!(key_of(&p, "toggle").as_deref(), Some("Super+Shift+Space"));
    }

    #[test]
    fn panel_lines_are_known() {
        assert!(opens_panel("wifi-panel"));
        assert!(opens_panel("kill; runner"));
        assert!(!opens_panel("workspace 2"));
        assert!(!opens_panel("nonsense"));
        assert_eq!(
            normalize("move window to workspace  3").as_deref(),
            Some("move container to workspace 3")
        );
        assert_eq!(normalize("kill; kill"), None);
    }
}
