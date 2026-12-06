//! The iced program: one layer-shell surface per output.

use std::collections::BTreeMap;
use std::sync::Mutex;

use iced::alignment::Vertical;
use iced::mouse::ScrollDelta;
use iced::widget::{Row, button, container, mouse_area, responsive, row, text};
use iced::{Background, Border, Element, Length, Subscription, Task};
use iced_layershell::reexport::{
    Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use ri3_core::config::{Bar as BarConfig, Position};
use ri3_core::ipc::Request;
use ri3_core::theme::Theme;
use serde_json::Value;
use tracing::{info, warn};

use crate::blocks::{self, Level};
use crate::ipc::{Client, Incoming};
use crate::model::{Model, Refresh, click_command, scroll_command};

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Ipc(Incoming),
    Workspace(u8),
    Scroll(f32),
    Block(blocks::Update),
    BlockClick(usize),
}

pub struct Bar {
    client: Client,
    config: BarConfig,
    theme: Theme,
    /// The font from `[bar] font`, or `sans` when it is not installed.
    font: iced::Font,
    model: Model,
    /// What each block in `[bar] blocks` shows; `None` hides it.
    blocks: Vec<Option<blocks::Output>>,
    /// The surface on each output, by output name.
    surfaces: BTreeMap<String, IcedId>,
}

pub fn run() -> Result<(), String> {
    let mut client = Client::connect()?;
    let config = bar_config(&mut client)?;
    let outputs = output_names(&mut client)?;
    // The boot function must be `Fn`; it runs once.
    let boot = Mutex::new(Some((client, config, outputs)));
    iced_layershell::daemon(
        move || {
            let (client, config, outputs) = boot
                .lock()
                .ok()
                .and_then(|mut b| b.take())
                .expect("the bar boots once");
            Bar::new(client, config, &outputs)
        },
        "ri3-status",
        Bar::update,
        Bar::view,
    )
    .theme(|bar: &Bar, _| ri3_ui::iced_theme(&bar.theme))
    .style(|bar: &Bar, _: &iced::Theme| iced::theme::Style {
        background_color: ri3_ui::color(bar.theme.background),
        text_color: ri3_ui::color(bar.theme.text),
    })
    .subscription(|bar: &Bar| {
        Subscription::batch([
            Subscription::run(crate::ipc::events).map(Message::Ipc),
            Subscription::run_with(bar.config.blocks.clone(), blocks::stream).map(Message::Block),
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

fn bar_config(client: &mut Client) -> Result<BarConfig, String> {
    let value = client.request(&Request::GetBarConfig)?;
    serde_json::from_value(value).map_err(|e| format!("bad bar config from ri3: {e}"))
}

fn output_names(client: &mut Client) -> Result<Vec<String>, String> {
    let value = client.request(&Request::GetOutputs)?;
    Ok(value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|o| o["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default())
}

/// The layer-shell settings of the bar on `output`.
fn surface_settings(config: &BarConfig, output: &str) -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: Some((0, config.height)),
        layer: Layer::Top,
        anchor: anchor(config.position),
        exclusive_zone: Some(i32::try_from(config.height).unwrap_or(26)),
        margin: Some((0, 0, 0, 0)),
        keyboard_interactivity: KeyboardInteractivity::None,
        output_option: OutputOption::OutputName(output.to_owned()),
        events_transparent: false,
        namespace: Some("ri3-status".into()),
    }
}

fn anchor(position: Position) -> Anchor {
    match position {
        Position::Top => Anchor::Top | Anchor::Left | Anchor::Right,
        Position::Bottom => Anchor::Bottom | Anchor::Left | Anchor::Right,
    }
}

impl Bar {
    fn new(client: Client, config: BarConfig, outputs: &[String]) -> (Self, Task<Message>) {
        let mut bar = Self {
            font: font(&config),
            client,
            config,
            theme: Theme::default(),
            model: Model::default(),
            blocks: Vec::new(),
            surfaces: BTreeMap::new(),
        };
        bar.refresh(Refresh {
            workspaces: true,
            title: true,
        });
        let tasks: Vec<_> = outputs.iter().map(|o| bar.open(o)).collect();
        (bar, Task::batch(tasks))
    }

    /// Opens the bar on `output`.
    fn open(&mut self, output: &str) -> Task<Message> {
        if self.surfaces.contains_key(output) {
            return Task::none();
        }
        info!("bar on {output}");
        let id = IcedId::unique();
        self.surfaces.insert(output.to_owned(), id);
        Task::done(Message::NewLayerShell {
            settings: surface_settings(&self.config, output),
            id,
        })
    }

    fn close(&mut self, output: &str) -> Task<Message> {
        match self.surfaces.remove(output) {
            Some(id) => {
                info!("bar on {output} closed");
                Task::done(Message::RemoveWindow(id))
            }
            None => Task::none(),
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Ipc(Incoming::Event(event)) => {
                let refresh = self.model.on_event(&event);
                self.refresh(refresh);
                self.on_event(&event)
            }
            Message::Workspace(num) => {
                self.run(&click_command(num));
                Task::none()
            }
            Message::Block((i, output)) => {
                tracing::debug!("block {i}: {output:?}");
                if self.blocks.len() != self.config.blocks.len() {
                    self.blocks = vec![None; self.config.blocks.len()];
                }
                if let Some(slot) = self.blocks.get_mut(i) {
                    *slot = output;
                }
                Task::none()
            }
            Message::BlockClick(i) => {
                if let Some(block) = self.config.blocks.get(i) {
                    blocks::click(block);
                }
                Task::none()
            }
            Message::Scroll(y) => {
                if let Some(command) = scroll_command(y) {
                    self.run(command);
                }
                Task::none()
            }
            Message::Ipc(Incoming::Lost(e)) => {
                // ri3 restarts the bar, or the session is over.
                warn!("IPC lost: {e}");
                std::process::exit(1);
            }
            _ => Task::none(),
        }
    }

    fn on_event(&mut self, event: &Value) -> Task<Message> {
        match event["event"].as_str() {
            Some("output") => {
                let name = event["name"].as_str().unwrap_or_default().to_owned();
                match event["change"].as_str() {
                    Some("added") => self.open(&name),
                    Some("removed") => self.close(&name),
                    _ => Task::none(),
                }
            }
            Some("bar") => self.reload(),
            _ => Task::none(),
        }
    }

    /// Applies a changed `[bar]`.
    fn reload(&mut self) -> Task<Message> {
        let config = match bar_config(&mut self.client) {
            Ok(c) => c,
            Err(e) => {
                warn!("{e}");
                return Task::none();
            }
        };
        self.font = font(&config);
        if config.blocks != self.config.blocks {
            self.blocks = vec![None; config.blocks.len()];
        }
        let old = std::mem::replace(&mut self.config, config);
        if old.position == self.config.position && old.height == self.config.height {
            return Task::none();
        }
        let height = self.config.height;
        let tasks = self.surfaces.values().flat_map(|&id| {
            [
                Task::done(Message::AnchorSizeChange {
                    id,
                    anchor: anchor(self.config.position),
                    size: (0, height),
                }),
                Task::done(Message::ExclusiveZoneChange {
                    id,
                    zone_size: i32::try_from(height).unwrap_or(26),
                }),
            ]
        });
        Task::batch(tasks.collect::<Vec<_>>())
    }

    fn run(&mut self, command: &str) {
        if let Err(e) = self.client.command(command) {
            warn!("`{command}`: {e}");
        }
    }

    /// Reads again what an event changed.
    fn refresh(&mut self, refresh: Refresh) {
        if refresh.workspaces {
            match self.client.request(&Request::GetWorkspaces) {
                Ok(reply) => self.model.set_workspaces(&reply),
                Err(e) => warn!("{e}"),
            }
        }
        if refresh.title {
            match self.client.request(&Request::GetTree) {
                Ok(reply) => self.model.set_title_from_tree(&reply),
                Err(e) => warn!("{e}"),
            }
        }
    }

    fn size(&self) -> f32 {
        self.config.font.pixels()
    }

    /// A piece of text in the bar's font, centred vertically.
    fn label<'a>(&self, content: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
        text(content)
            .font(self.font)
            .size(self.size())
            .height(Length::Fill)
            .align_y(Vertical::Center)
            .wrapping(text::Wrapping::None)
    }

    fn view(&self, id: IcedId) -> Element<'_, Message> {
        let output = self
            .surfaces
            .iter()
            .find(|&(_, &i)| i == id)
            .map(|(o, _)| o.as_str())
            .unwrap_or_default();
        let t = &self.theme;

        // Workspaces: `surface` with `text`; the focused one `accent`
        // with `background` text (`spec/theme.md`).
        let workspaces = Row::with_children(self.model.workspaces_on(output).map(|w| {
            let (bg, fg) = if w.focused {
                (t.accent, t.background)
            } else {
                (t.surface, t.text)
            };
            button(self.label(w.num.to_string()))
                .padding([0, 8])
                .height(Length::Fill)
                .on_press(Message::Workspace(w.num))
                .style(move |_, _| solid(bg, fg))
                .into()
        }))
        .spacing(2)
        .height(Length::Fill);
        let workspaces = mouse_area(workspaces).on_scroll(|delta| {
            Message::Scroll(match delta {
                ScrollDelta::Lines { y, .. } | ScrollDelta::Pixels { y, .. } => y,
            })
        });

        let mut bar = row![workspaces].spacing(8).height(Length::Fill);
        if let Some(mode) = self.model.shown_mode() {
            let (bg, fg) = (ri3_ui::color(t.warning), ri3_ui::color(t.background));
            bar = bar.push(
                container(self.label(mode).color(fg))
                    .padding([0, 8])
                    .height(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg)),
                        ..container::Style::default()
                    }),
            );
        }
        let (title, font, size) = (self.model.title.clone(), self.font, self.size());
        let title_color = ri3_ui::color(t.text);
        bar = bar.push(
            responsive(move |space| {
                let shown = ri3_ui::text::ellipsize(&title, font, size, space.width).into_owned();
                text(shown)
                    .font(font)
                    .size(size)
                    .color(title_color)
                    .height(Length::Fill)
                    .align_y(Vertical::Center)
                    .wrapping(text::Wrapping::None)
                    .into()
            })
            .width(Length::Fill),
        );
        // Blocks: `text`, or `warning` / `urgent` by level.
        for (i, output) in self.blocks.iter().enumerate() {
            let Some(output) = output else {
                continue;
            };
            let c = match output.level {
                Level::Normal => t.text,
                Level::Warning => t.warning,
                Level::Critical => t.urgent,
            };
            let label = self.label(output.text.clone()).color(ri3_ui::color(c));
            bar = bar.push(
                mouse_area(container(label).padding([0, 4])).on_press(Message::BlockClick(i)),
            );
        }
        container(bar)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([0, 4])
            .into()
    }
}

/// A flat button in `bg` with `fg` text.
fn solid(bg: ri3_core::theme::Rgba, fg: ri3_core::theme::Rgba) -> button::Style {
    button::Style {
        background: Some(Background::Color(ri3_ui::color(bg))),
        text_color: ri3_ui::color(fg),
        border: Border::default(),
        ..button::Style::default()
    }
}

/// The bar's font; `sans` with a warning when the family is missing.
fn font(config: &BarConfig) -> iced::Font {
    let font = ri3_ui::font(&config.font.family);
    if ri3_ui::text::installed(font) {
        font
    } else {
        warn!("font `{}` is not installed; using sans", config.font.family);
        ri3_ui::font("sans")
    }
}
