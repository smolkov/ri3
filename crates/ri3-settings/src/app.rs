//! The settings window: the page list on the left, the page on the right
//! (`spec/settings.md`, RFC 0008).

use std::sync::Mutex;

use iced::widget::{button, column, container, row, rule, scrollable, text};
use iced::{Alignment, Element, Length, Subscription, Task};
use ri3_core::command::SettingsPage;
use ri3_core::config::Config;
use ri3_core::theme::Resolved;
use ri3_services::{bluetooth, sound, wifi};
use tracing::{info, warn};

use crate::config_file::{ConfigFile, Edit};
use crate::ipc::{self, Client, Incoming};
use crate::pages::{self, Change, Page};

/// The window's app id, for window rules and `get_tree`.
const APP_ID: &str = "ri3-settings";

#[derive(Debug, Clone)]
pub enum Message {
    Show(Page),
    /// `ri3` applied a theme.
    Theme(Resolved),
    Appearance(pages::appearance::Message),
    Event(Incoming),
    Power(pages::power::Message),
    Input(pages::input::Message),
    Display(pages::display::Message),
    Keys(pages::keys::Message),
    Wifi(pages::wifi::Message),
    WifiService(wifi::Update),
    Sound(pages::sound::Message),
    SoundService(sound::Update),
    Bluetooth(pages::bluetooth::Message),
    BluetoothService(bluetooth::Update),
    /// A second passed: countdowns, scans and other timers.
    Tick,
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
    wifi: pages::wifi::Wifi,
    wifi_state: wifi::State,
    wifi_control: Option<wifi::Control>,
    sound: pages::sound::Sound,
    sound_state: sound::State,
    sound_control: Option<sound::Control>,
    bluetooth: pages::bluetooth::Bluetooth,
    bluetooth_state: bluetooth::State,
    bluetooth_control: Option<bluetooth::Control>,
    /// Why the last change was not made.
    error: Option<String>,
    /// The theme in use; the window draws with its panels' colours.
    theme: Resolved,
    appearance: pages::appearance::Appearance,
}

pub fn run(page: Option<SettingsPage>) -> Result<(), String> {
    let mut client = Client::connect()?;
    let path = client.config_path()?;
    // The host file `ri3` reads, so both agree on the host name.
    let host = client.host_path()?;
    let file = ConfigFile { path, host };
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
    let mut appearance = pages::appearance::Appearance::default();
    match client.themes() {
        Ok(t) => appearance.set_themes(t),
        Err(e) => warn!("themes: {e}"),
    }
    let mut display = pages::display::Display::default();
    match client.outputs() {
        Ok(o) => display.set_outputs(o),
        Err(e) => warn!("displays: {e}"),
    }
    // The boot function must be `Fn`; it runs once.
    let boot = Mutex::new(Some((
        client, file, config, page, input, display, appearance,
    )));
    iced::application(
        move || {
            let (client, file, config, page, input, display, appearance) = boot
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
                wifi: pages::wifi::Wifi::default(),
                wifi_state: wifi::State::default(),
                wifi_control: None,
                sound: pages::sound::Sound::default(),
                sound_state: sound::State::default(),
                sound_control: None,
                bluetooth: pages::bluetooth::Bluetooth::default(),
                bluetooth_state: bluetooth::State::default(),
                bluetooth_control: None,
                error: None,
                theme: ri3_ui::theme::current(),
                appearance,
            }
        },
        Settings::update,
        Settings::root,
    )
    .title("ri3 settings")
    .theme(|s: &Settings| ri3_ui::iced_theme(&s.theme.panels))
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
            Message::Theme(t) => {
                self.theme = t;
                self.refresh_themes();
            }
            Message::Appearance(m) => {
                let Ok(config) = &self.config else {
                    return Task::none();
                };
                let dir = ri3_core::theme::dir(&self.file.path);
                let change = self
                    .appearance
                    .update(m, config, &self.theme, dir.as_deref());
                // The list changes only through a theme command or a
                // reload, whose events refresh it; asking `ri3` here would
                // block on every slider step.
                self.apply(change);
            }
            Message::CloseRequested => {
                let change = self.display.closing();
                self.apply(change);
                let r = self.bluetooth.left();
                self.bluetooth_requests(r);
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
                    self.refresh_themes();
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
            Message::Wifi(m) => {
                let requests = self.wifi.update(m, &self.wifi_state);
                self.wifi_requests(requests);
            }
            Message::WifiService(wifi::Update::Ready(c)) => {
                self.wifi_control = Some(c);
                if self.page == Page::Wifi {
                    let requests = self.wifi.shown();
                    self.wifi_requests(requests);
                }
            }
            Message::WifiService(wifi::Update::State(s)) => self.wifi_state = *s,
            Message::Sound(m) => {
                let config = self.config.clone().unwrap_or_default();
                let out = self.sound.update(m, &self.sound_state, &config);
                self.sound_requests(out.requests);
                self.apply(out.change);
                if out.restart {
                    return blocking(sound::restart, |r| {
                        Message::Sound(pages::sound::Message::Restarted(r))
                    });
                }
            }
            Message::SoundService(sound::Update::Ready(c)) => {
                if self.page == Page::Sound {
                    c.send(sound::Request::Meter(true));
                }
                self.sound_control = Some(c);
            }
            Message::SoundService(sound::Update::State(s)) => {
                self.sound.changed(&self.sound_state, &s);
                self.sound_state = s;
                let follow = self.bluetooth.follow_sound(&self.sound_state);
                self.sound_requests(follow);
            }
            Message::Bluetooth(m) => {
                let out = self
                    .bluetooth
                    .update(m, &self.bluetooth_state, &self.sound_state);
                self.bluetooth_out(out);
            }
            Message::BluetoothService(bluetooth::Update::Ready(c)) => {
                self.bluetooth_control = Some(c);
            }
            Message::BluetoothService(bluetooth::Update::State(s)) => {
                self.bluetooth_state = *s;
                let follow = self
                    .bluetooth
                    .changed(&self.bluetooth_state, &self.sound_state);
                self.sound_requests(follow);
            }
            Message::SoundService(sound::Update::Level(l)) => self.sound.level = l,
            Message::Tick => {
                if self.display.is_pending() {
                    let change = self.display.update(
                        pages::display::Message::Tick,
                        self.config.as_ref().unwrap_or(&Config::default()),
                    );
                    self.apply(change);
                }
                if self.page == Page::Wifi {
                    let requests = self
                        .wifi
                        .update(pages::wifi::Message::Tick, &self.wifi_state);
                    self.wifi_requests(requests);
                }
                if self.page == Page::Bluetooth {
                    let out = self.bluetooth.update(
                        pages::bluetooth::Message::Tick,
                        &self.bluetooth_state,
                        &self.sound_state,
                    );
                    self.bluetooth_out(out);
                }
                if self.page == Page::Sound {
                    let config = Config::default();
                    self.sound
                        .update(pages::sound::Message::Tick, &self.sound_state, &config);
                }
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
            Subscription::run(ri3_ui::theme::stream).map(Message::Theme),
            iced::window::close_requests().map(|_| Message::CloseRequested),
            Subscription::run(wifi::stream).map(Message::WifiService),
            Subscription::run(sound::stream).map(Message::SoundService),
            Subscription::run(bluetooth::stream).map(Message::BluetoothService),
        ];
        if self.display.is_pending()
            || matches!(self.page, Page::Wifi | Page::Bluetooth | Page::Sound)
        {
            subs.push(Subscription::run(ticks).map(|()| Message::Tick));
        }
        Subscription::batch(subs)
    }

    fn show(&mut self, page: Page) {
        if (self.page == Page::Sound) != (page == Page::Sound) {
            // The level meter runs only while the page is shown.
            self.sound_requests(vec![sound::Request::Meter(page == Page::Sound)]);
        }
        if self.page == Page::Bluetooth && page != Page::Bluetooth {
            let r = self.bluetooth.left();
            self.bluetooth_requests(r);
        }
        if page != Page::Sound {
            self.sound.focus_card = None;
        }
        self.page = page;
        match page {
            Page::Input => self.refresh_devices(),
            Page::Display => self.refresh_outputs(),
            Page::Wifi => {
                let requests = self.wifi.shown();
                self.wifi_requests(requests);
            }
            Page::Appearance => self.refresh_themes(),
            Page::Power | Page::Keys | Page::Sound | Page::Bluetooth => {}
        }
        if page != Page::Keys && self.keys.is_recording() {
            let change =
                self.keys
                    .update(pages::keys::Message::StopRecording, &Config::default(), "");
            self.apply(change);
        }
    }

    fn wifi_requests(&mut self, requests: Vec<wifi::Request>) {
        if let Some(c) = &self.wifi_control {
            for r in requests {
                c.send(r);
            }
        }
    }

    fn bluetooth_requests(&mut self, requests: Vec<bluetooth::Request>) {
        if let Some(c) = &self.bluetooth_control {
            for r in requests {
                c.send(r);
            }
        }
    }

    fn bluetooth_out(&mut self, out: pages::bluetooth::Out) {
        self.bluetooth_requests(out.bluetooth);
        self.sound_requests(out.sound);
        if let Some(card) = out.sound_page {
            self.show(Page::Sound);
            self.sound.focus_card = card;
        }
    }

    fn sound_requests(&mut self, requests: Vec<sound::Request>) {
        if let Some(c) = &self.sound_control {
            for r in requests {
                c.send(r);
            }
        }
    }

    fn refresh_themes(&mut self) {
        match self.client.themes() {
            Ok(t) => self.appearance.set_themes(t),
            Err(e) => warn!("themes: {e}"),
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

    /// The view on the theme's background ([`ri3_ui::backdrop`]).
    fn root(&self) -> Element<'_, Message> {
        ri3_ui::backdrop(self.view(), self.theme.panels.background)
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
                Page::Appearance => self
                    .appearance
                    .view(config, &self.theme)
                    .map(Message::Appearance),
                Page::Power => self.power.view(config).map(Message::Power),
                Page::Input => self.input.view(config).map(Message::Input),
                Page::Display => self.display.view().map(Message::Display),
                Page::Wifi => self.wifi.view(&self.wifi_state).map(Message::Wifi),
                Page::Bluetooth => self
                    .bluetooth
                    .view(&self.bluetooth_state, &self.sound_state)
                    .map(Message::Bluetooth),
                Page::Sound => self
                    .sound
                    .view(&self.sound_state, config)
                    .map(Message::Sound),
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

/// Runs `f` on a thread of its own and delivers its result as a message,
/// so a slow call never freezes the window.
fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
    msg: impl Fn(T) -> Message + Send + 'static,
) -> Task<Message> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    Task::perform(rx, move |r| r.ok().map(&msg)).and_then(Task::done)
}
