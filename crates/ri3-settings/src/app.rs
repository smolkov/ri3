//! The settings window: the page list on the left, the page on the right
//! (`spec/settings.md`, RFC 0008).

use std::sync::Mutex;

use iced::widget::{button, column, container, row, rule, scrollable, text};
use iced::{Alignment, Element, Length, Subscription, Task};
use ri3_core::command::SettingsPage;
use ri3_core::config::Config;
use ri3_core::theme::Theme;
use tracing::{info, warn};

use crate::config_file::{ConfigFile, Edit};
use crate::ipc::{self, Client, Incoming};
use crate::pages::{self, Change, Page};

/// The window's app id, for window rules and `get_tree`.
const APP_ID: &str = "ri3-settings";

#[derive(Debug, Clone)]
pub enum Message {
    Show(Page),
    Event(Incoming),
    Power(pages::power::Message),
    Input(pages::input::Message),
    Display(pages::display::Message),
    Keys(pages::keys::Message),
    /// The window manager asked the window to close.
    CloseRequested,
    /// Close the error banner.
    Dismiss,
}

struct Settings {
    client: Client,
    file: ConfigFile,
    /// The file as `ri3` parses it; an error makes the pages read-only.
    config: Result<Config, String>,
    page: Page,
    power: pages::power::Power,
    input: pages::input::Input,
    display: pages::display::Display,
    keys: pages::keys::Keys,
    /// Why the last change was not made.
    error: Option<String>,
    theme: Theme,
}

pub fn run(page: Option<SettingsPage>) -> Result<(), String> {
    let mut client = Client::connect()?;
    let path = client.config_path()?;
    let file = ConfigFile { path };
    let config = file.load();
    if let Err(e) = &config {
        warn!("{e}");
    }
    let group = page.and_then(pages::input_group);
    let page = page.and_then(Page::from_settings).unwrap_or(Page::BUILT[0]);
    let mut input = pages::input::Input::new(group);
    match client.inputs() {
        Ok(d) => input.set_devices(d),
        Err(e) => warn!("input devices: {e}"),
    }
    let mut display = pages::display::Display::default();
    match client.outputs() {
        Ok(o) => display.set_outputs(o),
        Err(e) => warn!("displays: {e}"),
    }
    // The boot function must be `Fn`; it runs once.
    let boot = Mutex::new(Some((client, file, config, page, input, display)));
    iced::application(
        move || {
            let (client, file, config, page, input, display) = boot
                .lock()
                .ok()
                .and_then(|mut b| b.take())
                .unwrap_or_else(|| {
                    // Not reached: iced boots once. Exit rather than panic.
                    std::process::exit(1)
                });
            Settings {
                client,
                file,
                config,
                page,
                power: pages::power::Power::default(),
                input,
                display,
                keys: pages::keys::Keys::default(),
                error: None,
                theme: Theme::default(),
            }
        },
        Settings::update,
        Settings::view,
    )
    .title("ri3 settings")
    .theme(|s: &Settings| ri3_ui::iced_theme(&s.theme))
    .subscription(Settings::subscription)
    .exit_on_close_request(false)
    .window(iced::window::Settings {
        size: iced::Size::new(820.0, 560.0),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .run()
    .map_err(|e| e.to_string())
}

impl Settings {
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Show(page) => self.show(page),
            Message::CloseRequested => {
                let change = self.display.closing();
                self.apply(change);
                return iced::exit();
            }
            Message::Dismiss => self.error = None,
            Message::Event(Incoming::Lost(why)) => {
                info!("{why}; closing");
                return iced::exit();
            }
            Message::Event(Incoming::Event(e)) => match e["event"].as_str() {
                Some("settings") => {
                    let named = e["page"].as_str().and_then(SettingsPage::from_name);
                    if let Some(p) = named.and_then(Page::from_settings) {
                        self.show(p);
                    }
                    if let Some(g) = named.and_then(pages::input_group) {
                        self.input.select_group(g);
                    }
                }
                // A hand edit or another tool: show the file as it is now.
                Some("reload") => {
                    self.config = self.file.load();
                    self.refresh_devices();
                    self.refresh_outputs();
                }
                Some("output") => self.refresh_outputs(),
                Some("keys") => {
                    let keys = e["keys"].as_str().map(str::to_owned);
                    let Ok(config) = &self.config else {
                        return Task::none();
                    };
                    let text = self.file.read().unwrap_or_default();
                    let change =
                        self.keys
                            .update(pages::keys::Message::Recorded(keys), config, &text);
                    self.apply(change);
                }
                Some("input") => {
                    if let Some(name) = e["name"].as_str() {
                        if !self.input.knows(name) {
                            self.refresh_devices();
                        }
                        self.input.used(name);
                    }
                }
                _ => {}
            },
            Message::Power(m) => {
                let Ok(config) = &self.config else {
                    return Task::none();
                };
                let change = self.power.update(m, config);
                self.apply(change);
            }
            Message::Keys(m) => {
                let Ok(config) = &self.config else {
                    return Task::none();
                };
                let text = self.file.read().unwrap_or_default();
                let change = self.keys.update(m, config, &text);
                self.apply(change);
            }
            Message::Display(m) => {
                let Ok(config) = &self.config else {
                    return Task::none();
                };
                let change = self.display.update(m, config);
                self.apply(change);
                // Commands change the displays; show them as they are now.
                self.refresh_outputs();
            }
            Message::Input(m) => {
                let Ok(config) = &self.config else {
                    return Task::none();
                };
                let change = self.input.update(m, config);
                self.apply(change);
            }
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(ipc::events).map(Message::Event),
            iced::window::close_requests().map(|_| Message::CloseRequested),
        ];
        if self.display.is_pending() {
            subs.push(
                Subscription::run(ticks).map(|()| Message::Display(pages::display::Message::Tick)),
            );
        }
        Subscription::batch(subs)
    }

    fn show(&mut self, page: Page) {
        self.page = page;
        match page {
            Page::Input => self.refresh_devices(),
            Page::Display => self.refresh_outputs(),
            Page::Power | Page::Keys => {}
        }
        if page != Page::Keys && self.keys.is_recording() {
            let change =
                self.keys
                    .update(pages::keys::Message::StopRecording, &Config::default(), "");
            self.apply(change);
        }
    }

    fn refresh_outputs(&mut self) {
        match self.client.outputs() {
            Ok(o) => self.display.set_outputs(o),
            Err(e) => warn!("displays: {e}"),
        }
    }

    fn refresh_devices(&mut self) {
        match self.client.inputs() {
            Ok(d) => self.input.set_devices(d),
            Err(e) => warn!("input devices: {e}"),
        }
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::None => {}
            Change::Edits(edits) => self.write(&edits),
            Change::Command(c) => {
                if let Err(e) = self.client.command(&c) {
                    self.error = Some(e);
                }
            }
            Change::RecordKeys(on) => {
                if let Err(e) = self.client.record_keys(on) {
                    self.error = Some(e);
                }
            }
            Change::Commands(cs) => {
                for c in cs {
                    if let Err(e) = self.client.command(&c) {
                        self.error = Some(e);
                        break;
                    }
                }
            }
        }
    }

    /// Writes `edits` and reloads; the window then shows what `ri3` uses.
    fn write(&mut self, edits: &[Edit]) {
        let client = &mut self.client;
        match self.file.change(edits, || client.command("reload")) {
            Ok(config) => {
                self.config = Ok(config);
                self.error = None;
            }
            Err(e) => {
                warn!("config change: {e}");
                self.error = Some(e);
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let list = Page::BUILT.iter().fold(column![].spacing(2), |col, &p| {
            let style = if p == self.page {
                button::primary
            } else {
                button::text
            };
            col.push(
                button(text(p.title()).size(pages::LABEL))
                    .style(style)
                    .width(Length::Fill)
                    .on_press(Message::Show(p)),
            )
        });
        let list = container(list).width(150).padding(8).height(Length::Fill);

        let mut body = column![].spacing(16);
        if let Some(e) = &self.error {
            body = body.push(
                row![
                    text(e.clone())
                        .size(pages::LABEL)
                        .style(text::danger)
                        .width(Length::Fill),
                    button(text("Dismiss").size(pages::NOTE))
                        .style(button::text)
                        .on_press(Message::Dismiss)
                ]
                .align_y(Alignment::Center),
            );
        }
        let content: Element<'_, Message> = match &self.config {
            Err(e) => column![
                text("The config file has an error, so settings cannot be changed here.")
                    .size(pages::LABEL),
                text(e.clone()).size(pages::NOTE).style(text::danger),
                text(format!(
                    "Fix it in {}; ri3 keeps using the last good config.",
                    self.file.path.display()
                ))
                .size(pages::NOTE),
            ]
            .spacing(8)
            .into(),
            Ok(config) => match self.page {
                Page::Power => self.power.view(config).map(Message::Power),
                Page::Input => self.input.view(config).map(Message::Input),
                Page::Display => self.display.view().map(Message::Display),
                Page::Keys => self
                    .keys
                    .view(config, &self.file.read().unwrap_or_default())
                    .map(Message::Keys),
            },
        };
        body = body.push(content);
        row![
            list,
            rule::vertical(1),
            scrollable(container(body).padding(24).width(Length::Fill)).height(Length::Fill)
        ]
        .into()
    }
}

/// One tick a second, for the *Keep* countdown. A thread sleeps; the
/// stream ends when the subscription is dropped.
fn ticks() -> impl iced::futures::Stream<Item = ()> {
    use iced::futures::{SinkExt, StreamExt};
    iced::stream::channel(1, async |mut out| {
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if tx.unbounded_send(()).is_err() {
                    break;
                }
            }
        });
        while rx.next().await.is_some() {
            if out.send(()).await.is_err() {
                break;
            }
        }
    })
}
