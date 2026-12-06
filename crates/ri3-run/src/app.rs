//! The runner window: a layer surface on the focused output with the
//! query field and the filtered list (`spec/panels.md`).

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use iced::alignment::Vertical;
use iced::mouse::ScrollDelta;
use iced::widget::{Column, Space, container, mouse_area, row, text};
use iced::{Background, Border, Element, Length, Task};
use iced_layershell::reexport::{
    Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use ri3_core::ipc::{Request, RunnerConfig};
use ri3_core::theme::{Rgba, Theme};
use ri3_ui::Key;
use ri3_ui::list::{Action, Candidate, List};
use tracing::{info, warn};

use crate::apps::{self, App};
use crate::ipc::Client;
use crate::{history, start};

/// The layer surface's namespace.
const NAMESPACE: &str = "ri3-runner";
/// Width, unless the output is narrower.
const WIDTH: u32 = 600;
/// Rows shown at most.
const ROWS: usize = 10;
/// Space around the content.
const PAD: f32 = 8.0;
/// Space around the separator line under the query.
const SEPARATOR: f32 = 9.0;
/// Space inside a row, left and right.
const ROW_PAD: f32 = 6.0;
/// Space between a row's name and its description.
const GAP: f32 = 16.0;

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
    /// One row's height.
    row: f32,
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
    let recent = history::path()
        .map(|p| history::read(&p))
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
        Runner::view,
    )
    .theme(|r: &Runner, _| ri3_ui::iced_theme(&r.theme))
    .style(|r: &Runner, _: &iced::Theme| iced::theme::Style {
        background_color: ri3_ui::color(r.theme.background),
        text_color: ri3_ui::color(r.theme.text),
    })
    .subscription(|_: &Runner| iced::event::listen_with(input_event))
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

/// The runner's width on an output `output` pixels wide.
fn width(output: u32) -> u32 {
    WIDTH.min(output.saturating_sub(32)).max(1)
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
        let list = List::new(candidates(&apps, recent), ROWS);
        let mut runner = Self {
            client,
            apps,
            list,
            error: None,
            theme: Theme::default(),
            font,
            size,
            row: (size * 1.3 + 10.0).ceil(),
            width: width(output.width),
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

    fn content_height(&self) -> u32 {
        let error = if self.error.is_some() { self.row } else { 0.0 };
        let rows = self.rows() as f32 * self.row;
        (2.0 * PAD + self.row + error + SEPARATOR + rows).ceil() as u32
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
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

    fn label<'a>(&self, content: impl text::IntoFragment<'a>, c: Rgba) -> text::Text<'a> {
        text(content)
            .font(self.font)
            .size(self.size)
            .color(ri3_ui::color(c))
            .wrapping(text::Wrapping::None)
    }

    /// A row of `self.row` pixels, its content centred vertically.
    fn line<'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
    ) -> container::Container<'a, Message> {
        container(content)
            .height(Length::Fixed(self.row))
            .width(Length::Fill)
            .align_y(Vertical::Center)
    }

    fn view(&self, _: IcedId) -> Element<'_, Message> {
        if !self.drawn.replace(true)
            && let Some(start) = STARTED.get()
        {
            info!("first frame after {} ms", start.elapsed().as_millis());
        }
        let t = &self.theme;
        let mut content = Column::new().push(self.query_field());
        if let Some(e) = &self.error {
            content = content.push(self.line(self.label(e.clone(), t.urgent)));
        }
        content = content.push(separator(t));
        content = content.push(mouse_area(self.rows_view()).on_scroll(|d| {
            Message::Scroll(match d {
                ScrollDelta::Lines { y, .. } => -y.signum() as i32,
                ScrollDelta::Pixels { y, .. } => -(y / 20.0) as i32,
            })
        }));
        let (bg, edge) = (ri3_ui::color(t.background), ri3_ui::color(t.surface));
        container(content)
            .padding(PAD)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg)),
                border: Border {
                    color: edge,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..container::Style::default()
            })
            .into()
    }

    /// The query, drawn by the runner, with the cursor at its end.
    fn query_field(&self) -> Element<'_, Message> {
        let t = &self.theme;
        let field = row![
            self.label(self.list.query(), t.text),
            self.label("▏", t.accent)
        ];
        let (bg, edge) = (ri3_ui::color(t.surface), ri3_ui::color(t.accent));
        self.line(
            container(field)
                .padding([2, 6])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg)),
                    border: Border {
                        color: edge,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..container::Style::default()
                }),
        )
        .into()
    }

    fn rows_view(&self) -> Element<'_, Message> {
        let t = &self.theme;
        if self.list.matches().is_empty() {
            let query = self.list.query().trim();
            let shown = if query.is_empty() {
                self.label("No match", t.text_muted)
            } else {
                let room = self.text_width();
                let run = format!("Run \"{query}\"");
                self.label(
                    ri3_ui::text::ellipsize(&run, self.font, self.size, room).into_owned(),
                    t.background,
                )
            };
            let selected = !query.is_empty();
            return self.row_frame(shown, selected, 0);
        }
        let rows = self
            .list
            .visible()
            .enumerate()
            .map(|(i, (app, selected))| self.app_row(&self.apps[app], selected, i));
        Column::with_children(rows).into()
    }

    /// The room for text in a row.
    fn text_width(&self) -> f32 {
        self.width as f32 - 2.0 * PAD - 2.0 * ROW_PAD - 2.0
    }

    /// `Name`, then `GenericName` (or `Comment`) muted, each cut with "…".
    fn app_row(&self, app: &App, selected: bool, i: usize) -> Element<'_, Message> {
        let t = &self.theme;
        let room = self.text_width();
        let (font, size) = (self.font, self.size);
        let (name_color, desc_color) = if selected {
            (t.background, t.background)
        } else {
            (t.text, t.text_muted)
        };
        let content: Element<'_, Message> = match app.description() {
            None => self
                .label(
                    ri3_ui::text::ellipsize(&app.name, font, size, room).into_owned(),
                    name_color,
                )
                .into(),
            Some(desc) => {
                let name = ri3_ui::text::ellipsize(&app.name, font, size, room / 2.0).into_owned();
                let used = ri3_ui::text::width(&name, font, size).max(room * 0.4);
                let rest = (room - used - GAP).max(0.0);
                let desc = ri3_ui::text::ellipsize(desc, font, size, rest).into_owned();
                row![
                    container(self.label(name, name_color)).width(Length::Fixed(used + GAP)),
                    self.label(desc, desc_color),
                ]
                .into()
            }
        };
        self.row_frame(content, selected, i)
    }

    /// A row: `accent` when selected; a click starts it.
    fn row_frame<'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        selected: bool,
        i: usize,
    ) -> Element<'a, Message> {
        let bg = ri3_ui::color(self.theme.accent);
        let frame = container(content)
            .height(Length::Fixed(self.row))
            .width(Length::Fill)
            .align_y(Vertical::Center)
            .padding([0.0, ROW_PAD])
            .style(move |_| container::Style {
                background: selected.then_some(Background::Color(bg)),
                border: Border::default().rounded(4),
                ..container::Style::default()
            });
        mouse_area(frame).on_press(Message::Click(i)).into()
    }
}

fn separator<'a>(theme: &Theme) -> Element<'a, Message> {
    let line = ri3_ui::color(theme.surface);
    container(
        container(Space::new())
            .height(Length::Fixed(1.0))
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(line)),
                ..container::Style::default()
            }),
    )
    .height(Length::Fixed(SEPARATOR))
    .align_y(Vertical::Center)
    .into()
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
    fn width_fits_the_output() {
        assert_eq!(width(1920), 600);
        assert_eq!(width(632), 600);
        assert_eq!(width(500), 468);
        assert_eq!(width(0), 1);
    }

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
