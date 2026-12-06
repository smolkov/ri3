//! The iced program: one layer-shell surface per output.

use std::collections::BTreeMap;
use std::sync::Mutex;

use iced::widget::{container, row};
use iced::{Element, Length, Subscription, Task};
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

use crate::ipc::{Client, Incoming};

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Ipc(Incoming),
}

pub struct Bar {
    client: Client,
    config: BarConfig,
    theme: Theme,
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
    .subscription(|_: &Bar| Subscription::run(crate::ipc::events).map(Message::Ipc))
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
            client,
            config,
            theme: Theme::default(),
            surfaces: BTreeMap::new(),
        };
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
            Message::Ipc(Incoming::Event(event)) => self.on_event(&event),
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

    fn view(&self, _id: IcedId) -> Element<'_, Message> {
        container(row![])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}
