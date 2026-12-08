//! The runner window: a layer surface on the focused output with the
//! query field and the filtered list (`spec/panels.md`).

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use iced::{Element, Task};
use iced_layershell::reexport::{
    Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use ri3_core::ipc::{Request, RunnerConfig};
use ri3_core::theme::Theme;
use ri3_ui::Key;
use ri3_ui::list::{Action, Candidate, List};
use ri3_ui::list_view::{self, Content, Look, Row, View};
use tracing::{info, warn};

use crate::apps::{self, App};
use crate::ipc::Client;
use crate::start;

/// The layer surface's namespace.
const NAMESPACE: &str = "ri3-runner";

/// When the process started, for the time to the first frame.
static STARTED: OnceLock<Instant> = OnceLock::new();

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Key(Key),
    /// The runner lost the keyboard: a click outside.
    KeyboardLost,
    /// The wheel over the list, in rows down.
    Scroll(i32),
    /// A click on shown row `i`.
    Click(usize),
    /// `ri3` applied a theme.
    Theme(ri3_core::theme::Resolved),
}

/// The focused output: its name, width and height.
struct Output {
    name: String,
    width: u32,
    height: u32,
}

struct Runner {
    client: Client,
    config: RunnerConfig,
    apps: Vec<App>,
    list: List,
    /// Why the last start failed, under the query.
    error: Option<String>,
    theme: Theme,
    font: iced::Font,
    size: f32,
    width: u32,
    id: IcedId,
    height: u32,
    drawn: std::cell::Cell<bool>,
}

pub fn run() -> Result<(), String> {
    STARTED.get_or_init(Instant::now);
    let mut client = Client::connect()?;
    let config = client.runner_config()?;
    let output = focused_output(&mut client)?;
    crate::ipc::on_close(|| {
        info!("ri3 closed the connection");
        std::process::exit(0);
    })?;
    let apps = apps::load(&apps::dirs(), &apps::Env::current());
    let recent = ri3_ui::history::path(start::HISTORY)
        .map(|p| ri3_ui::history::read(&p))
        .unwrap_or_default();
    // The boot function must be `Fn`; it runs once.
    let boot = Mutex::new(Some((client, config, output, apps, recent)));
    iced_layershell::daemon(
        move || {
            let (client, config, output, apps, recent) = boot
                .lock()
                .ok()
                .and_then(|mut b| b.take())
                .expect("the runner boots once");
            Runner::new(client, config, &output, apps, &recent)
        },
        NAMESPACE,
        Runner::update,
        Runner::root,
    )
    .theme(|r: &Runner, _| ri3_ui::iced_theme(&r.theme))
    .style(|r: &Runner, _: &iced::Theme| iced::theme::Style {
        background_color: ri3_ui::color(r.theme.background),
        text_color: ri3_ui::color(r.theme.text),
    })
    .subscription(|_: &Runner| {
        iced::Subscription::batch([
            iced::event::listen_with(input_event),
            iced::Subscription::run(ri3_ui::theme::stream).map(Message::Theme),
        ])
    })
    .settings(Settings {
        layer_settings: LayerShellSettings {
            start_mode: StartMode::Background,
            ..LayerShellSettings::default()
        },
        ..Settings::default()
    })
    .run()
    .map_err(|e| e.to_string())
}

fn input_event(event: iced::Event, _: iced::event::Status, _: IcedId) -> Option<Message> {
    use iced::keyboard::Event as K;
    use iced::window::Event as W;
    match event {
        iced::Event::Keyboard(K::KeyPressed {
            key,
            modifiers,
            text,
            ..
        }) => Key::from_iced(&key, modifiers, text.as_deref()).map(Message::Key),
        iced::Event::Window(W::Unfocused) => Some(Message::KeyboardLost),
        _ => None,
    }
}

fn focused_output(client: &mut Client) -> Result<Output, String> {
    let outputs = client.request(&Request::GetOutputs)?;
    let list = outputs.as_array().cloned().unwrap_or_default();
    let o = list
        .iter()
        .find(|o| o["focused"] == true)
        .or(list.first())
        .ok_or("ri3 has no outputs")?;
    let dim = |k: &str| u32::try_from(o["rect"][k].as_i64().unwrap_or(0)).unwrap_or(0);
    Ok(Output {
        name: o["name"].as_str().unwrap_or_default().to_owned(),
        width: dim("width"),
        height: dim("height"),
    })
}

/// The list's candidates: name (counts double), generic name, keywords
/// and the program's file name.
fn candidates(apps: &[App], recent: &[String]) -> Vec<Candidate> {
    apps.iter()
        .map(|a| {
            let mut fields = vec![(a.name.clone(), 2)];
            fields.extend(a.generic_name.clone().map(|g| (g, 1)));
            fields.extend(a.keywords.iter().map(|k| (k.clone(), 1)));
            fields.push((a.program_name().to_owned(), 1));
            Candidate {
                fields,
                name: a.name.clone(),
                recent: recent.iter().position(|r| *r == a.id),
            }
        })
        .collect()
}

impl Runner {
    fn new(
        client: Client,
        config: RunnerConfig,
        output: &Output,
        apps: Vec<App>,
        recent: &[String],
    ) -> (Self, Task<Message>) {
        let font = font(&config.font.family);
        let size = config.font.pixels();
        let list = List::new(candidates(&apps, recent), list_view::ROWS);
        let mut runner = Self {
            client,
            apps,
            list,
            error: None,
            theme: ri3_ui::theme::current().panels,
            font,
            size,
            width: list_view::width(output.width),
            id: IcedId::unique(),
            height: 0,
            drawn: std::cell::Cell::new(false),
            config,
        };
        runner.height = runner.content_height();
        let settings = NewLayerShellSettings {
            size: Some((runner.width, runner.height)),
            layer: Layer::Overlay,
            anchor: Anchor::Top,
            exclusive_zone: Some(0),
            margin: Some((i32::try_from(output.height / 5).unwrap_or(0), 0, 0, 0)),
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            output_option: OutputOption::OutputName(output.name.clone()),
            events_transparent: false,
            namespace: Some(NAMESPACE.into()),
        };
        let id = runner.id;
        (runner, Task::done(Message::NewLayerShell { settings, id }))
    }

    /// Rows below the query: the matches, `Run "<query>"`, or `No match`.
    fn rows(&self) -> usize {
        self.list.shown().max(1)
    }

    fn look(&self) -> Look<'_> {
        Look {
            theme: &self.theme,
            font: self.font,
            size: self.size,
            width: self.width,
        }
    }

    fn content_height(&self) -> u32 {
        self.look().height(self.rows(), self.error.is_some())
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Theme(t) => self.theme = t.panels,
            Message::Key(key) => {
                let action = self.list.key(&key);
                if !matches!(key, Key::Enter) {
                    self.error = None;
                }
                self.act(action);
            }
            Message::Click(row) => {
                let action = if self.list.matches().is_empty() {
                    // The `Run "<query>"` row.
                    Action::Activate(None)
                } else {
                    self.list.click(row)
                };
                self.act(action);
            }
            Message::Scroll(rows) => self.list.scroll(rows),
            Message::KeyboardLost => {
                info!("keyboard lost; closing");
                std::process::exit(0);
            }
            _ => {}
        }
        let height = self.content_height();
        if height == self.height {
            return Task::none();
        }
        self.height = height;
        Task::done(Message::SizeChange {
            id: self.id,
            size: (self.width, height),
        })
    }

    fn act(&mut self, action: Action) {
        let result = match action {
            Action::None => return,
            Action::Close => std::process::exit(0),
            Action::Activate(Some(i)) => start::app(
                &mut self.client,
                &self.apps[i],
                &self.apps,
                &self.config.terminal,
            ),
            Action::Activate(None) if !self.list.query().trim().is_empty() => {
                start::query(&mut self.client, self.list.query())
            }
            Action::Activate(None) => return,
        };
        match result {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                warn!("{e}");
                self.error = Some(e);
            }
        }
    }

    /// The view on the theme's background ([`ri3_ui::backdrop`]).
    fn root(&self, id: IcedId) -> Element<'_, Message> {
        ri3_ui::backdrop(self.view(id), self.theme.background)
    }

    fn view(&self, _: IcedId) -> Element<'_, Message> {
        if !self.drawn.replace(true)
            && let Some(start) = STARTED.get()
        {
            info!("first frame after {} ms", start.elapsed().as_millis());
        }
        let rows = if self.list.matches().is_empty() {
            let query = self.list.query().trim();
            let (text, selected) = if query.is_empty() {
                ("No match".to_owned(), false)
            } else {
                (format!("Run \"{query}\""), true)
            };
            vec![Row {
                content: Content::Message(text),
                selected,
                on_click: selected.then_some(Message::Click(0)),
            }]
        } else {
            self.list
                .visible()
                .enumerate()
                .map(|(i, (app, selected))| {
                    let app = &self.apps[app];
                    Row {
                        content: Content::Item {
                            name: app.name.clone(),
                            description: app.description().map(str::to_owned),
                            key: None,
                        },
                        selected,
                        on_click: Some(Message::Click(i)),
                    }
                })
                .collect()
        };
        let view = View {
            prefix: None,
            query: self.list.query().to_owned(),
            error: self.error.clone(),
            rows,
        };
        self.look().view(view, Message::Scroll)
    }
}

/// The font; `sans` with a warning when the family is not installed.
fn font(family: &str) -> iced::Font {
    let font = ri3_ui::font(family);
    if ri3_ui::text::installed(font) {
        font
    } else {
        warn!("font `{family}` is not installed; using sans");
        ri3_ui::font("sans")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_match_name_generic_name_keywords_and_program() {
        let app = App {
            id: "org.example.Files".into(),
            name: "Files".into(),
            generic_name: Some("File Manager".into()),
            comment: Some("Not matched".into()),
            keywords: vec!["folder".into(), "explorer".into()],
            argv: vec!["/usr/bin/nautilus".into(), "--new-window".into()],
            terminal: false,
            dir: None,
        };
        let c = candidates(&[app], &["other".into(), "org.example.Files".into()]);
        let fields: Vec<(&str, u32)> = c[0].fields.iter().map(|(t, w)| (t.as_str(), *w)).collect();
        assert_eq!(
            fields,
            [
                ("Files", 2),
                ("File Manager", 1),
                ("folder", 1),
                ("explorer", 1),
                ("nautilus", 1)
            ]
        );
        assert_eq!(c[0].recent, Some(1));
    }
}
