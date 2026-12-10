//! The iced program: one layer-shell bar per output, and the quick panel
//! surface while a panel is open.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use iced::alignment::Vertical;
use iced::mouse::ScrollDelta;
use iced::widget::{Row, button, container, mouse_area, responsive, row, text};
use iced::{Background, Border, Element, Length, Subscription, Task};
use iced_layershell::reexport::{
    Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use ri3_core::command::UiAction;
use ri3_core::config::{Bar as BarConfig, Block, Position, Sound as SoundConfig};
use ri3_core::ipc::{Bindings, Request};
use ri3_core::theme::{Resolved, Theme};
use serde_json::Value;
use tracing::{debug, info, warn};

use crate::blocks::{self, Level};
use crate::dialog::{self, Dialog};
use crate::ipc::{Client, Incoming};
use crate::model::{Model, Refresh, click_command, scroll_command};
use crate::notices::{self, Notices};
use crate::panels::commands::{self, Commands, Outcome};
use crate::panels::themes::{self, Themes};
use crate::panels::{self, Change, Kind, Metrics, Open, Panels, Place};
use ri3_core::command::PowerAction;
use ri3_core::notice::Level as NoticeLevel;
use ri3_services::{sound, wifi};

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Ipc(Incoming),
    Workspace(u8),
    Scroll(f32),
    Block(blocks::Update),
    /// A left click on block `i` on an output's bar.
    BlockPress(usize, String),
    BlockMiddle(usize),
    BlockScroll(usize, f32),
    /// The pointer moved onto block `i` on an output's bar.
    BlockEnter(usize, String),
    Sound(sound::Update),
    Wifi(wifi::Update),
    SoundPanel(panels::sound::Msg),
    WifiPanel(panels::wifi::Msg),
    Key(panels::Key),
    /// A surface of this program lost the keyboard.
    KeyboardLost(IcedId),
    /// A click on shown row `i` of the command panel.
    CommandClick(usize),
    /// The wheel over the command panel's rows, in rows down.
    CommandScroll(i32),
    /// Send a line from the command panel, after its surface is gone.
    RunLine(String),
    /// The sound restart command ended.
    SoundRestarted(Result<(), String>),
    /// `ri3` applied a theme.
    Theme(Resolved),
    /// The time the sound has to come back after a restart is up.
    SoundRestartWaited,
    /// Time passed while a notice's timer runs.
    NoticeTick,
    /// A click on a notice.
    NoticeClose(u64),
    /// The pointer moved onto (`true`) or off a notice.
    NoticeHover(u64, bool),
    /// A click on the session dialog's button `i`.
    DialogPress(usize),
    /// Run a command of the session dialog, after its surface is gone.
    DialogRun(&'static str),
}

/// How often notice timers are counted down.
const NOTICE_TICK: Duration = Duration::from_millis(200);

/// A tick every [`NOTICE_TICK`], while subscribed.
fn notice_ticks() -> impl iced::futures::Stream<Item = ()> {
    use iced::futures::{SinkExt, StreamExt};
    iced::stream::channel(1, async |mut out| {
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(NOTICE_TICK);
                if tx.unbounded_send(()).is_err() {
                    return;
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

/// A notice's surface.
#[derive(Clone, Copy, Debug)]
struct NoticeSurface {
    id: IcedId,
    height: u32,
    /// The distance from the corner.
    offset: u32,
}

/// The session dialog and its surface.
#[derive(Clone, Debug)]
struct DialogSurface {
    dialog: Dialog,
    id: IcedId,
}

/// How long the sound has to come back after the restart command ends:
/// the backend connects again after 2 s, then lists the devices.
const RESTART_WAIT: Duration = Duration::from_secs(8);

/// A task that runs `f` on a thread of its own and gives its result.
fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
    msg: impl Fn(T) -> Message + Send + 'static,
) -> Task<Message> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    Task::perform(rx, move |r| match r {
        Ok(v) => Some(msg(v)),
        Err(_) => None,
    })
    .and_then(Task::done)
}

/// The open panel's surface.
#[derive(Clone, Debug)]
struct PanelSurface {
    id: IcedId,
    output: String,
    /// A list panel's surface (command or theme panel), or the quick
    /// panels'.
    commands: bool,
    width: u32,
    height: u32,
    /// When the surface was made; see [`HANDOVER`].
    created: std::time::Instant,
}

/// How long after a panel's surface is made a keyboard leave still
/// belongs to the surface it replaced. layershellev reports the leave of
/// a removed surface as one of the surface made last, and ri3 gives the
/// new one the keyboard only once it is drawn: asked in between, ri3
/// says no panel has it, and the new panel would close at once, as the
/// theme panel did when picked in the command panel.
const HANDOVER: std::time::Duration = std::time::Duration::from_millis(500);

/// An output's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Size {
    width: i32,
    height: i32,
}

pub struct Bar {
    client: Client,
    config: BarConfig,
    sound_config: SoundConfig,
    /// The bar's colours, `[theme.bar]`.
    theme: Theme,
    /// The panels' colours, `[theme.panels]`.
    panel_theme: Theme,
    /// The font from `[bar] font`, or `sans` when it is not installed.
    font: iced::Font,
    model: Model,
    /// What each threaded block in `[bar] blocks` shows; `None` hides it.
    blocks: Vec<Option<blocks::Output>>,
    /// Every output's size, by name.
    outputs: BTreeMap<String, Size>,
    /// The bar on each output, by output name, while `[bar]` is enabled.
    surfaces: BTreeMap<String, IcedId>,
    sound: sound::State,
    sound_control: Option<sound::Control>,
    wifi: wifi::State,
    wifi_control: Option<wifi::Control>,
    panels: Panels,
    panel: Option<PanelSurface>,
    sound_panel: panels::sound::Panel,
    wifi_panel: panels::wifi::Panel,
    /// The command panel's list, while it is open.
    commands: Option<Commands>,
    /// The theme panel's list, while it is open.
    themes: Option<Themes>,
    notices: Notices,
    /// Each notice's surface, by notice id.
    notice_surfaces: BTreeMap<u64, NoticeSurface>,
    /// When notice timers were last counted down.
    last_tick: std::time::Instant,
    dialog: Option<DialogSurface>,
}

pub fn run() -> Result<(), String> {
    let mut client = Client::connect()?;
    let config = bar_config(&mut client)?;
    let sound_config = sound_config(&mut client);
    let outputs = outputs(&mut client)?;
    let theme = ri3_ui::theme::current();
    // The boot function must be `Fn`; it runs once.
    let boot = Mutex::new(Some((client, config, sound_config, outputs, theme)));
    iced_layershell::daemon(
        move || {
            let (client, config, sound_config, outputs, theme) = boot
                .lock()
                .ok()
                .and_then(|mut b| b.take())
                .expect("the bar boots once");
            Bar::new(client, config, sound_config, outputs, &theme)
        },
        "ri3-status",
        Bar::update,
        Bar::root,
    )
    .theme(|bar: &Bar, id| ri3_ui::iced_theme(bar.palette_of(id)))
    .style(|_: &Bar, t: &iced::Theme| iced::theme::Style {
        background_color: t.palette().background,
        text_color: t.palette().text,
    })
    .subscription(|bar: &Bar| {
        let ticks = if bar.notices.ticking() {
            Subscription::run(notice_ticks).map(|()| Message::NoticeTick)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            ticks,
            Subscription::run(crate::ipc::events).map(Message::Ipc),
            Subscription::run_with(bar.config.blocks.clone(), blocks::stream).map(Message::Block),
            Subscription::run(sound::stream).map(Message::Sound),
            Subscription::run(wifi::stream).map(Message::Wifi),
            Subscription::run(ri3_ui::theme::stream).map(Message::Theme),
            iced::event::listen_with(input_event),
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

/// Keys and keyboard focus, from any surface. Keys go to the surface the
/// pointer last clicked, not always the panel, so the panel takes them
/// from here.
fn input_event(event: iced::Event, _: iced::event::Status, id: IcedId) -> Option<Message> {
    use iced::keyboard::Event as K;
    use iced::window::Event as W;
    match event {
        iced::Event::Keyboard(K::KeyPressed {
            key,
            modifiers,
            text,
            ..
        }) => panels::Key::from_iced(&key, modifiers, text.as_deref()).map(Message::Key),
        // `Focused` also comes from pointer clicks, and not when a panel
        // gets the keyboard as it maps; only `Unfocused` is a real
        // keyboard leave.
        iced::Event::Window(W::Unfocused) => Some(Message::KeyboardLost(id)),
        _ => None,
    }
}

fn bar_config(client: &mut Client) -> Result<BarConfig, String> {
    let value = client.request(&Request::GetBarConfig)?;
    serde_json::from_value(value).map_err(|e| format!("bad bar config from ri3: {e}"))
}

fn sound_config(client: &mut Client) -> SoundConfig {
    client
        .request(&Request::GetSoundConfig)
        .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
        .unwrap_or_else(|e| {
            warn!("sound config: {e}");
            SoundConfig::default()
        })
}

/// Output names and sizes.
fn outputs(client: &mut Client) -> Result<BTreeMap<String, Size>, String> {
    let value = client.request(&Request::GetOutputs)?;
    Ok(value
        .as_array()
        .map(|list| list.iter().filter_map(output_entry).collect())
        .unwrap_or_default())
}

fn output_entry(o: &Value) -> Option<(String, Size)> {
    let name = o["name"].as_str()?.to_owned();
    let dim = |k: &str| i32::try_from(o["rect"][k].as_i64().unwrap_or(0)).unwrap_or(0);
    Some((
        name,
        Size {
            width: dim("width"),
            height: dim("height"),
        },
    ))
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
        namespace: Some(ri3_core::layer::bar_namespace(output)),
    }
}

fn anchor(position: Position) -> Anchor {
    match position {
        Position::Top => Anchor::Top | Anchor::Left | Anchor::Right,
        Position::Bottom => Anchor::Bottom | Anchor::Left | Anchor::Right,
    }
}

fn panel_anchor(place: Place) -> Anchor {
    if place.bottom {
        Anchor::Bottom | Anchor::Right
    } else {
        Anchor::Top | Anchor::Right
    }
}

/// The layer-shell settings of a panel: on the overlay layer, so it shows
/// over fullscreen windows too; it takes the keyboard when it maps, and
/// on demand after. Its exclusive zone of 0 keeps it off the bar.
fn panel_settings(output: &str, place: Place, height: u32) -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: Some((panels::WIDTH, height)),
        layer: Layer::Overlay,
        anchor: panel_anchor(place),
        exclusive_zone: Some(0),
        margin: Some((0, place.right, 0, 0)),
        keyboard_interactivity: KeyboardInteractivity::OnDemand,
        output_option: OutputOption::OutputName(output.to_owned()),
        events_transparent: false,
        namespace: Some("ri3-panel".into()),
    }
}

/// A notice's layer-shell settings: in the output's top-right corner
/// (bottom-right with the bar at the bottom), under the bar, `offset`
/// pixels in for the newer notices; it never takes the keyboard.
fn notice_settings(
    output: Option<&str>,
    bottom: bool,
    height: u32,
    offset: u32,
) -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: Some((notices::WIDTH, height)),
        layer: Layer::Overlay,
        anchor: notice_anchor(bottom),
        exclusive_zone: Some(0),
        margin: Some(notice_margin(bottom, offset)),
        keyboard_interactivity: KeyboardInteractivity::None,
        output_option: output.map_or(OutputOption::Active, |o| {
            OutputOption::OutputName(o.to_owned())
        }),
        events_transparent: false,
        namespace: Some("ri3-notice".into()),
    }
}

fn notice_anchor(bottom: bool) -> Anchor {
    if bottom {
        Anchor::Bottom | Anchor::Right
    } else {
        Anchor::Top | Anchor::Right
    }
}

fn notice_margin(bottom: bool, offset: u32) -> (i32, i32, i32, i32) {
    let pad = notices::PAD as i32;
    let edge = pad + i32::try_from(offset).unwrap_or(0);
    if bottom {
        (0, pad, edge, 0)
    } else {
        (edge, pad, 0, 0)
    }
}

/// The session dialog's layer-shell settings: in the middle of the
/// output, above everything, with the keyboard until it is answered.
fn dialog_settings(output: &str, width: u32, height: u32) -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: Some((width, height)),
        layer: Layer::Overlay,
        anchor: Anchor::empty(),
        exclusive_zone: Some(0),
        margin: Some((0, 0, 0, 0)),
        keyboard_interactivity: KeyboardInteractivity::Exclusive,
        output_option: OutputOption::OutputName(output.to_owned()),
        events_transparent: false,
        namespace: Some("ri3-dialog".into()),
    }
}

/// The command panel's layer-shell settings: placed like the runner, at
/// the top of the output, a fifth of its height down.
fn commands_settings(output: &str, size: Size, width: u32, height: u32) -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: Some((width, height)),
        layer: Layer::Overlay,
        anchor: Anchor::Top,
        exclusive_zone: Some(0),
        margin: Some((size.height / 5, 0, 0, 0)),
        keyboard_interactivity: KeyboardInteractivity::OnDemand,
        output_option: OutputOption::OutputName(output.to_owned()),
        events_transparent: false,
        namespace: Some("ri3-commands".into()),
    }
}

impl Bar {
    fn new(
        client: Client,
        config: BarConfig,
        sound_config: SoundConfig,
        outputs: BTreeMap<String, Size>,
        theme: &Resolved,
    ) -> (Self, Task<Message>) {
        let mut bar = Self {
            font: font(&config),
            client,
            config,
            sound_config,
            theme: theme.bar,
            panel_theme: theme.panels,
            model: Model::default(),
            blocks: Vec::new(),
            outputs,
            surfaces: BTreeMap::new(),
            sound: sound::State::default(),
            sound_control: None,
            wifi: wifi::State::default(),
            wifi_control: None,
            panels: Panels::default(),
            panel: None,
            sound_panel: panels::sound::Panel::default(),
            wifi_panel: panels::wifi::Panel::default(),
            commands: None,
            themes: None,
            notices: Notices::default(),
            notice_surfaces: BTreeMap::new(),
            last_tick: std::time::Instant::now(),
            dialog: None,
        };
        bar.refresh(Refresh {
            workspaces: true,
            title: true,
            outputs: true,
        });
        let names: Vec<String> = bar.outputs.keys().cloned().collect();
        let tasks: Vec<_> = names.iter().map(|o| bar.open(o)).collect();
        (bar, Task::batch(tasks))
    }

    /// Opens the bar on `output`, if bars are on.
    fn open(&mut self, output: &str) -> Task<Message> {
        if !self.config.enabled || self.surfaces.contains_key(output) {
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
        let task = self.handle(message);
        Task::batch([task, self.fit_panel()])
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Ipc(Incoming::Event(event)) => {
                let refresh = self.model.on_event(&event);
                self.refresh(refresh);
                self.on_event(&event)
            }
            Message::Workspace(num) => {
                self.run(&click_command(num));
                let change = self.panels.close();
                self.apply(change)
            }
            Message::Block((i, output)) => {
                debug!("block {i}: {output:?}");
                if self.blocks.len() != self.config.blocks.len() {
                    self.blocks = vec![None; self.config.blocks.len()];
                }
                if let Some(slot) = self.blocks.get_mut(i) {
                    *slot = output;
                }
                Task::none()
            }
            Message::BlockPress(i, output) => {
                let Some(block) = self.config.blocks.get(i) else {
                    return Task::none();
                };
                let change = match Kind::of(block) {
                    Some(kind) => self.panels.click(kind, &output),
                    None => {
                        blocks::click(block);
                        // A click elsewhere on the bar is outside the panel.
                        self.panels.close()
                    }
                };
                self.apply(change)
            }
            Message::BlockMiddle(i) => {
                if self.config.blocks.get(i) == Some(&Block::Volume) {
                    self.sound_command(sound::Command::MuteToggle);
                }
                Task::none()
            }
            Message::BlockScroll(i, y) => {
                if self.config.blocks.get(i) == Some(&Block::Volume) && y != 0.0 {
                    let c = if y > 0.0 {
                        sound::Command::Up
                    } else {
                        sound::Command::Down
                    };
                    self.sound_command(c);
                }
                Task::none()
            }
            Message::BlockEnter(i, output) => {
                let kind = self.config.blocks.get(i).and_then(Kind::of);
                match kind {
                    Some(kind) => {
                        let change = self.panels.hover(kind, &output);
                        self.apply(change)
                    }
                    None => Task::none(),
                }
            }
            Message::Scroll(y) => {
                if let Some(command) = scroll_command(y) {
                    self.run(command);
                }
                Task::none()
            }
            Message::Sound(update) => {
                match update {
                    sound::Update::Ready(c) => {
                        // A panel open before the backend was ready.
                        if self
                            .panels
                            .open
                            .as_ref()
                            .is_some_and(|o| o.kind == Kind::Sound)
                        {
                            c.send(sound::Request::Meter(true));
                        }
                        self.sound_control = Some(c);
                    }
                    sound::Update::State(s) => {
                        if s.problem().is_none() {
                            self.sound_panel.fix = panels::sound::Fix::Idle;
                        }
                        self.sound = s;
                    }
                    sound::Update::Level(l) => self.sound_panel.level = l,
                }
                Task::none()
            }
            Message::Wifi(update) => {
                match update {
                    wifi::Update::Ready(c) => self.wifi_control = Some(c),
                    wifi::Update::State(s) => self.wifi = *s,
                }
                Task::none()
            }
            Message::SoundPanel(panels::sound::Msg::AllSettings) => {
                self.run("settings sound");
                self.close_panel()
            }
            Message::WifiPanel(panels::wifi::Msg::AllSettings) => {
                self.run("settings wifi");
                self.close_panel()
            }
            Message::SoundPanel(msg) => {
                let out = self
                    .sound_panel
                    .update(msg, &self.sound, self.sound_config.step);
                for r in out.requests {
                    self.sound_request(r);
                }
                self.restart_sound(out.restart)
            }
            Message::SoundRestarted(result) => {
                use panels::sound::Fix;
                match result {
                    Ok(()) => {
                        info!("sound: services restarted");
                        if self.sound_panel.fix == Fix::Running {
                            return blocking(
                                || std::thread::sleep(RESTART_WAIT),
                                |()| Message::SoundRestartWaited,
                            );
                        }
                    }
                    Err(e) => {
                        warn!("sound: restart failed: {e}");
                        if self.sound_panel.fix == Fix::Running {
                            self.sound_panel.fix = Fix::Failed(e);
                        }
                    }
                }
                Task::none()
            }
            Message::SoundRestartWaited => {
                use panels::sound::Fix;
                if self.sound_panel.fix == Fix::Running {
                    self.sound_panel.fix = if self.sound.problem().is_some() {
                        Fix::Done
                    } else {
                        Fix::Idle
                    };
                }
                Task::none()
            }
            Message::WifiPanel(msg) => {
                let requests = self.wifi_panel.update(msg, &self.wifi);
                for r in requests {
                    self.wifi_request(r);
                }
                Task::none()
            }
            Message::Key(key) => self.key(&key),
            Message::NoticeTick => {
                let now = std::time::Instant::now();
                let passed = now.duration_since(self.last_tick);
                self.last_tick = now;
                let gone = self.notices.tick(passed);
                self.notices_gone(&gone)
            }
            Message::NoticeClose(id) => {
                self.notices.close(id);
                self.notices_gone(&[id])
            }
            Message::NoticeHover(id, on) => {
                self.restart_ticks();
                self.notices.hover(id, on);
                Task::none()
            }
            Message::DialogPress(i) => {
                let outcome = match &mut self.dialog {
                    Some(d) => d.dialog.choose(i),
                    None => return Task::none(),
                };
                self.dialog_outcome(outcome)
            }
            Message::DialogRun(command) => {
                info!("session dialog: `{command}`");
                if let Err(e) = self.client.command(command) {
                    warn!("`{command}`: {e}");
                    let output = self.focused_output();
                    return self.show_notice(
                        NoticeLevel::Error,
                        &format!("`{command}` failed\n{e}"),
                        &output,
                        None,
                    );
                }
                Task::none()
            }
            Message::KeyboardLost(id) => {
                debug!("keyboard lost");
                // Only a panel ever has the keyboard: ri3 gives it to the
                // panel when it maps. Losing it is a click outside. A
                // surface already removed, such as the command panel's
                // when a quick panel takes its place, does not count.
                let ours = self.panel.as_ref().is_some_and(|p| p.id == id)
                    || self.surfaces.values().any(|&s| s == id);
                let new = self
                    .panel
                    .as_ref()
                    .is_some_and(|p| p.created.elapsed() < HANDOVER);
                if new {
                    debug!("keyboard leave of the surface the panel replaced");
                }
                if self.panel.is_none() || !ours || new || self.panel_has_keyboard() {
                    return Task::none();
                }
                let change = self.panels.focus_lost(self.panel_busy());
                self.apply(change)
            }
            Message::CommandClick(row) => {
                if let Some(t) = &mut self.themes {
                    let outcome = t.click(row);
                    return self.theme_outcome(outcome);
                }
                match &mut self.commands {
                    Some(c) => {
                        let outcome = c.click(row);
                        self.command_outcome(outcome)
                    }
                    None => Task::none(),
                }
            }
            Message::CommandScroll(rows) => {
                if let Some(c) = &mut self.commands {
                    c.scroll(rows);
                }
                if let Some(t) = &mut self.themes {
                    t.scroll(rows);
                }
                Task::none()
            }
            Message::Theme(t) => {
                self.theme = t.bar;
                self.panel_theme = t.panels;
                Task::none()
            }
            Message::RunLine(line) => {
                info!("command panel: `{line}`");
                match self.client.command(&line) {
                    Ok(()) => remember(&line),
                    Err(e) => warn!("`{line}`: {e}"),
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

    fn key(&mut self, key: &panels::Key) -> Task<Message> {
        if let Some(d) = &mut self.dialog {
            let outcome = d.dialog.key(key);
            return self.dialog_outcome(outcome);
        }
        let Some(open) = &self.panels.open else {
            return Task::none();
        };
        let close = match open.kind {
            Kind::Sound => {
                let out = self
                    .sound_panel
                    .key(key, &self.sound, self.sound_config.step);
                for r in out.requests {
                    self.sound_request(r);
                }
                if out.restart {
                    return self.restart_sound(true);
                }
                out.close
            }
            Kind::Wifi => {
                let out = self.wifi_panel.key(key, &self.wifi);
                for r in out.requests {
                    self.wifi_request(r);
                }
                out.close
            }
            Kind::Commands => {
                let Some(c) = &mut self.commands else {
                    return Task::none();
                };
                let outcome = c.key(key);
                return self.command_outcome(outcome);
            }
            Kind::Themes => {
                let Some(t) = &mut self.themes else {
                    return Task::none();
                };
                let outcome = t.key(key);
                return self.theme_outcome(outcome);
            }
        };
        if close {
            let change = self.panels.close();
            self.apply(change)
        } else {
            Task::none()
        }
    }

    fn panel_busy(&self) -> bool {
        match self.panels.open.as_ref().map(|o| o.kind) {
            Some(Kind::Sound) => self.sound_panel.busy(),
            Some(Kind::Wifi) => self.wifi_panel.busy(&self.wifi),
            Some(Kind::Commands | Kind::Themes) | None => false,
        }
    }

    /// Carries out what a key or click in the theme panel asks.
    fn theme_outcome(&mut self, outcome: themes::Outcome) -> Task<Message> {
        let (line, close) = match outcome {
            themes::Outcome::None => return Task::none(),
            themes::Outcome::Close => return self.close_commands(),
            themes::Outcome::Preview(line) => (line, false),
            themes::Outcome::Done(line) => (line, true),
        };
        debug!("theme panel: `{line}`");
        if let Err(e) = self.client.command(&line) {
            warn!("`{line}`: {e}");
        }
        if close {
            self.close_commands()
        } else {
            Task::none()
        }
    }

    /// The colours of surface `id`: the bar's, or the panels'.
    fn palette_of(&self, id: IcedId) -> &Theme {
        if self.panel.as_ref().is_some_and(|p| p.id == id)
            || self.dialog.as_ref().is_some_and(|d| d.id == id)
            || self.notice_surfaces.values().any(|s| s.id == id)
        {
            &self.panel_theme
        } else {
            &self.theme
        }
    }

    /// Carries out what a key or click in the command panel asks.
    fn command_outcome(&mut self, outcome: Outcome) -> Task<Message> {
        let line = match outcome {
            Outcome::None => return Task::none(),
            Outcome::Close => return self.close_commands(),
            Outcome::Run(line) => line,
        };
        if commands::normalize(&line).as_deref() == Some("command-panel") {
            // From inside the panel, `command-panel` closes it.
            return self.close_commands();
        }
        if commands::opens_panel(&line) {
            // The surface goes first, so the new one gets the keyboard.
            return self
                .close_commands()
                .chain(Task::done(Message::RunLine(line)));
        }
        info!("command panel: `{line}`");
        match self.client.command(&line) {
            Ok(()) => {
                remember(&line);
                self.close_commands()
            }
            Err(e) => {
                // The panel stays open with the error.
                warn!("`{line}`: {e}");
                if let Some(c) = &mut self.commands {
                    c.error = Some(e);
                }
                Task::none()
            }
        }
    }

    /// Whether ri3 says the open panel has the keyboard. layershellev
    /// reports a keyboard leave for the surface it created last, not for
    /// the one that lost the keyboard: when the command panel gives way
    /// to a quick panel, the leave of the command panel arrives as one of
    /// the new panel. So a leave is checked with ri3 before it closes.
    fn panel_has_keyboard(&mut self) -> bool {
        let Some(p) = &self.panel else {
            return false;
        };
        let namespace = if p.commands {
            "ri3-commands"
        } else {
            "ri3-panel"
        };
        match self.client.request(&Request::GetTree) {
            Ok(tree) => tree["layer_focus"] == namespace,
            Err(e) => {
                warn!("cannot ask who has the keyboard: {e}");
                false
            }
        }
    }

    fn close_commands(&mut self) -> Task<Message> {
        let change = self.panels.close();
        self.apply(change)
    }

    fn sound_command(&mut self, c: sound::Command) {
        if let Some(r) = self.sound.command(c, self.sound_config.step) {
            self.sound_request(r);
        }
    }

    /// Runs the sound restart command when `restart`, off the UI loop.
    fn restart_sound(&mut self, restart: bool) -> Task<Message> {
        if !restart {
            return Task::none();
        }
        info!("sound: restarting the services");
        blocking(sound::restart, Message::SoundRestarted)
    }

    fn sound_request(&mut self, r: sound::Request) {
        self.sound.apply(&r);
        if let Some(c) = &self.sound_control {
            c.send(r);
        }
    }

    fn wifi_request(&mut self, r: wifi::Request) {
        if let Some(c) = &self.wifi_control {
            c.send(r);
        }
    }

    /// Carries out a panel change: shows a panel in the open surface or
    /// a new one, or closes it.
    fn apply(&mut self, change: Change) -> Task<Message> {
        match change {
            Change::None => Task::none(),
            Change::Close => self.close_panel(),
            Change::Show(open) => self.show_panel(&open),
        }
    }

    fn close_panel(&mut self) -> Task<Message> {
        self.commands = None;
        // Closed without `Enter`: the theme from before comes back.
        if let Some(themes::Outcome::Done(line)) = self.themes.take().map(|mut t| t.leave())
            && let Err(e) = self.client.command(&line)
        {
            warn!("`{line}`: {e}");
        }
        self.sound_panel = panels::sound::Panel::default();
        self.wifi_panel = panels::wifi::Panel::default();
        if let Some(c) = &self.sound_control {
            c.send(sound::Request::Meter(false));
        }
        match self.panel.take() {
            Some(p) => {
                debug!("panel closed");
                Task::done(Message::RemoveWindow(p.id))
            }
            None => Task::none(),
        }
    }

    fn show_panel(&mut self, open: &Open) -> Task<Message> {
        info!("{:?} panel on {}", open.kind, open.output);
        // A panel starts fresh each time it is shown.
        self.sound_panel = panels::sound::Panel {
            level: self.sound_panel.level,
            fix: self.sound_panel.fix.clone(),
            ..panels::sound::Panel::default()
        };
        self.wifi_panel = panels::wifi::Panel::default();
        if let Some(c) = &self.sound_control {
            c.send(sound::Request::Meter(open.kind == Kind::Sound));
        }
        if open.kind == Kind::Wifi {
            self.wifi_request(wifi::Request::Scan);
        }
        let size = self.outputs.get(&open.output).copied().unwrap_or_default();
        let is_commands = open.kind.is_list();
        self.commands = (open.kind == Kind::Commands).then(|| self.load_commands());
        self.themes = (open.kind == Kind::Themes).then(|| self.load_themes());
        let width = if is_commands {
            ri3_ui::list_view::width(u32::try_from(size.width).unwrap_or(0))
        } else {
            panels::WIDTH
        };
        let place = self.place(open);
        let height = self.panel_height(open.kind, width);
        match &mut self.panel {
            Some(p) if p.output == open.output && !is_commands && !p.commands => {
                p.height = height;
                let id = p.id;
                Task::batch([
                    Task::done(Message::AnchorSizeChange {
                        id,
                        anchor: panel_anchor(place),
                        size: (panels::WIDTH, height),
                    }),
                    Task::done(Message::MarginChange {
                        id,
                        margin: (0, place.right, 0, 0),
                    }),
                ])
            }
            _ => {
                let remove = self
                    .panel
                    .take()
                    .map(|p| Task::done(Message::RemoveWindow(p.id)));
                let id = IcedId::unique();
                self.panel = Some(PanelSurface {
                    id,
                    output: open.output.clone(),
                    commands: is_commands,
                    width,
                    height,
                    created: std::time::Instant::now(),
                });
                let settings = if is_commands {
                    commands_settings(&open.output, size, width, height)
                } else {
                    panel_settings(&open.output, place, height)
                };
                Task::batch([
                    remove.unwrap_or_else(Task::none),
                    Task::done(Message::NewLayerShell { settings, id }),
                ])
            }
        }
    }

    /// Resizes the panel when its content changed.
    fn fit_panel(&mut self) -> Task<Message> {
        let Some(kind) = self.panels.open.as_ref().map(|o| o.kind) else {
            return Task::none();
        };
        let Some(width) = self.panel.as_ref().map(|p| p.width) else {
            return Task::none();
        };
        let height = self.panel_height(kind, width);
        match &mut self.panel {
            Some(p) if p.height != height => {
                p.height = height;
                Task::done(Message::SizeChange {
                    id: p.id,
                    size: (p.width, height),
                })
            }
            _ => Task::none(),
        }
    }

    fn metrics(&self) -> Metrics {
        Metrics::new(self.font, self.size())
    }

    /// The list panels' look on a surface `width` pixels wide.
    fn look(&self, width: u32) -> ri3_ui::list_view::Look<'_> {
        ri3_ui::list_view::Look {
            theme: &self.panel_theme,
            font: self.font,
            size: self.size(),
            width,
        }
    }

    /// The command panel's list, with the bindings and history read now,
    /// so a reloaded config shows at once.
    fn load_commands(&mut self) -> Commands {
        let bindings = self
            .client
            .request(&Request::GetBindings)
            .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
            .unwrap_or_else(|e| {
                warn!("bindings: {e}");
                Bindings::default()
            });
        let recent = ri3_ui::history::path(commands::HISTORY)
            .map(|p| ri3_ui::history::read(&p))
            .unwrap_or_default();
        Commands::new(&bindings, &recent)
    }

    /// The theme panel's list, read now, so a new theme file shows.
    fn load_themes(&mut self) -> Themes {
        let entries = self
            .client
            .request(&Request::GetThemes)
            .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
            .unwrap_or_else(|e| {
                warn!("themes: {e}");
                Vec::new()
            });
        Themes::new(entries)
    }

    fn panel_height(&self, kind: Kind, width: u32) -> u32 {
        let m = self.metrics();
        match kind {
            Kind::Commands => self.commands.as_ref().map_or(0, |c| {
                self.look(width).height(c.rows().len(), c.error.is_some())
            }),
            Kind::Themes => self
                .themes
                .as_ref()
                .map_or(0, |t| self.look(width).height(t.rows().len(), false)),
            Kind::Sound => {
                self.sound_panel
                    .height(&self.sound, &self.panel_theme, &m, self.sound_config.step)
            }
            Kind::Wifi => self.wifi_panel.height(&self.wifi, &self.panel_theme, &m),
        }
    }

    /// Where a panel goes: under its block on the output's bar, or the
    /// output's top-right corner.
    fn place(&self, open: &Open) -> Place {
        let bar = self
            .surfaces
            .contains_key(&open.output)
            .then_some(self.config.position);
        let outputs = self.block_outputs();
        let widths: Vec<Option<f32>> = outputs
            .iter()
            .map(|o| {
                o.as_ref()
                    .map(|o| ri3_ui::text::width(&o.text, self.font, self.size()))
            })
            .collect();
        let edges = panels::block_edges(&widths);
        let block = self
            .config
            .blocks
            .iter()
            .position(|b| Kind::of(b) == Some(open.kind))
            .and_then(|i| Some((edges[i]?, widths[i]? + 2.0 * panels::BLOCK_PAD)));
        let width = self.outputs.get(&open.output).map_or(0, |s| s.width);
        panels::place(bar, block, width)
    }

    /// A `notice` event from ri3.
    fn notice_event(&mut self, event: &Value) -> Task<Message> {
        let level: NoticeLevel = serde_json::from_value(event["level"].clone()).unwrap_or_default();
        let text = event["text"].as_str().unwrap_or_default();
        let output = event["output"].as_str().unwrap_or_default().to_owned();
        let timeout = event["timeout"].as_u64().map(Duration::from_secs);
        self.show_notice(level, text, &output, timeout)
    }

    /// The output for notices of this program: the dialog's, or the
    /// first one.
    fn focused_output(&self) -> String {
        self.dialog
            .as_ref()
            .map(|d| d.dialog.output.clone())
            .or_else(|| self.outputs.keys().next().cloned())
            .unwrap_or_default()
    }

    /// Counting starts again now, when no timer ran before.
    fn restart_ticks(&mut self) {
        if !self.notices.ticking() {
            self.last_tick = std::time::Instant::now();
        }
    }

    /// Shows a notice: a new surface, or the one with the same text.
    fn show_notice(
        &mut self,
        level: NoticeLevel,
        text: &str,
        output: &str,
        timeout: Option<Duration>,
    ) -> Task<Message> {
        self.restart_ticks();
        let mut tasks = Vec::new();
        let mut gone = Vec::new();
        for change in self.notices.push(level, text, output, timeout) {
            match change {
                notices::Change::Added(n) => {
                    let height = self.notice_height(n);
                    let id = IcedId::unique();
                    self.notice_surfaces.insert(
                        n,
                        NoticeSurface {
                            id,
                            height,
                            offset: 0,
                        },
                    );
                    let known = self.outputs.contains_key(output).then_some(output);
                    tasks.push(Task::done(Message::NewLayerShell {
                        settings: notice_settings(known, self.notices_at_bottom(), height, 0),
                        id,
                    }));
                }
                notices::Change::Repeated(_) => {}
                notices::Change::Removed(n) => gone.push(n),
            }
        }
        tasks.push(self.notices_gone(&gone));
        Task::batch(tasks)
    }

    /// Removes the surfaces of notices that went, and moves and resizes
    /// the others to fit.
    fn notices_gone(&mut self, gone: &[u64]) -> Task<Message> {
        let mut tasks = Vec::new();
        for n in gone {
            if let Some(s) = self.notice_surfaces.remove(n) {
                tasks.push(Task::done(Message::RemoveWindow(s.id)));
            }
        }
        let heights: BTreeMap<u64, u32> = self
            .notices
            .list()
            .iter()
            .map(|n| (n.id, self.notice_height(n.id)))
            .collect();
        let bottom = self.notices_at_bottom();
        for n in self.notices.list() {
            let offset = self
                .notices
                .offset(n.id, |m| heights.get(&m.id).copied().unwrap_or(0));
            let height = heights.get(&n.id).copied().unwrap_or(0);
            let Some(s) = self.notice_surfaces.get_mut(&n.id) else {
                continue;
            };
            if s.height != height {
                s.height = height;
                tasks.push(Task::done(Message::SizeChange {
                    id: s.id,
                    size: (notices::WIDTH, height),
                }));
            }
            if s.offset != offset {
                s.offset = offset;
                tasks.push(Task::done(Message::MarginChange {
                    id: s.id,
                    margin: notice_margin(bottom, offset),
                }));
            }
        }
        Task::batch(tasks)
    }

    fn notice_height(&self, n: u64) -> u32 {
        self.notices.get(n).map_or(0, |shown| {
            notices::Layout::new(shown, self.font, self.size()).height(self.size())
        })
    }

    /// Notices go to the bottom corner when the bar is at the bottom.
    fn notices_at_bottom(&self) -> bool {
        self.config.enabled && self.config.position == Position::Bottom
    }

    /// `session-dialog`: opens the dialog on `output`, or closes it.
    fn toggle_dialog(&mut self, output: &str, actions: &[PowerAction]) -> Task<Message> {
        if self.dialog.is_some() {
            return self.close_dialog();
        }
        info!("session dialog on {output}");
        // A panel would lose the keyboard to it anyway.
        let close = self.panels.close();
        let close = self.apply(close);
        let d = Dialog::new(output, actions);
        let (width, height) = dialog::size(&d, self.font, self.size());
        let id = IcedId::unique();
        self.dialog = Some(DialogSurface { dialog: d, id });
        Task::batch([
            close,
            Task::done(Message::NewLayerShell {
                settings: dialog_settings(output, width, height),
                id,
            }),
        ])
    }

    fn close_dialog(&mut self) -> Task<Message> {
        match self.dialog.take() {
            Some(d) => {
                debug!("session dialog closed");
                Task::done(Message::RemoveWindow(d.id))
            }
            None => Task::none(),
        }
    }

    /// Carries out a key or click in the dialog: an action closes it
    /// first, so the keyboard is back before the command runs.
    fn dialog_outcome(&mut self, outcome: dialog::Outcome) -> Task<Message> {
        match outcome {
            dialog::Outcome::None => Task::none(),
            dialog::Outcome::Close => self.close_dialog(),
            dialog::Outcome::Run(command) => self
                .close_dialog()
                .chain(Task::done(Message::DialogRun(command))),
        }
    }

    fn on_event(&mut self, event: &Value) -> Task<Message> {
        match event["event"].as_str() {
            Some("output") => {
                let Some((name, width)) = output_entry(event) else {
                    return Task::none();
                };
                match event["change"].as_str() {
                    Some("added") => {
                        self.outputs.insert(name.clone(), width);
                        self.open(&name)
                    }
                    Some("removed") => {
                        self.outputs.remove(&name);
                        let change = self.panels.output_removed(&name);
                        let gone = self.notices.output_removed(&name);
                        let dialog = if self
                            .dialog
                            .as_ref()
                            .is_some_and(|d| d.dialog.output == name)
                        {
                            self.close_dialog()
                        } else {
                            Task::none()
                        };
                        Task::batch([
                            self.apply(change),
                            self.close(&name),
                            self.notices_gone(&gone),
                            dialog,
                        ])
                    }
                    _ => Task::none(),
                }
            }
            Some("bar") => self.reload(),
            Some("reload") => {
                self.sound_config = sound_config(&mut self.client);
                Task::none()
            }
            Some("ui") => self.ui(event),
            Some("notice") => self.notice_event(event),
            Some("lock") if event["change"] == "locked" => self.close_dialog(),
            _ => Task::none(),
        }
    }

    /// A quick panel or sound command from ri3.
    fn ui(&mut self, event: &Value) -> Task<Message> {
        let Some(action) = event["action"].as_str().and_then(UiAction::from_name) else {
            warn!("unknown ui event {event}");
            return Task::none();
        };
        let output = event["output"].as_str().unwrap_or_default().to_owned();
        let command = match action {
            UiAction::WifiPanel | UiAction::SoundPanel => {
                let kind = if action == UiAction::WifiPanel {
                    Kind::Wifi
                } else {
                    Kind::Sound
                };
                let change = self.panels.command(kind, &output);
                return self.apply(change);
            }
            UiAction::VolumeUp => sound::Command::Up,
            UiAction::VolumeDown => sound::Command::Down,
            UiAction::VolumeMuteToggle => sound::Command::MuteToggle,
            UiAction::MicMuteToggle => sound::Command::MicMuteToggle,
            UiAction::CommandPanel => {
                let change = self.panels.command(Kind::Commands, &output);
                return self.apply(change);
            }
            UiAction::ThemePanel => {
                let change = self.panels.command(Kind::Themes, &output);
                return self.apply(change);
            }
            UiAction::SessionDialog => {
                let actions: Vec<PowerAction> = event["actions"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .filter_map(PowerAction::from_name)
                            .collect()
                    })
                    .unwrap_or_default();
                return self.toggle_dialog(&output, &actions);
            }
        };
        self.sound_command(command);
        Task::none()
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
        // The panel's place may have changed with the bar.
        let close_panel = self.panels.close();
        let mut tasks = vec![self.apply(close_panel)];
        if old.enabled != self.config.enabled {
            let names: Vec<String> = self.outputs.keys().cloned().collect();
            for name in names {
                tasks.push(if self.config.enabled {
                    self.open(&name)
                } else {
                    self.close(&name)
                });
            }
            return Task::batch(tasks);
        }
        if old.position == self.config.position && old.height == self.config.height {
            return Task::batch(tasks);
        }
        let height = self.config.height;
        for &id in self.surfaces.values() {
            tasks.push(Task::done(Message::AnchorSizeChange {
                id,
                anchor: anchor(self.config.position),
                size: (0, height),
            }));
            tasks.push(Task::done(Message::ExclusiveZoneChange {
                id,
                zone_size: i32::try_from(height).unwrap_or(26),
            }));
        }
        Task::batch(tasks)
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
        if refresh.outputs {
            match self.client.request(&Request::GetOutputs) {
                Ok(reply) => self.model.set_outputs(&reply),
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

    /// What every block in `[bar] blocks` shows; `None` hides it.
    fn block_outputs(&self) -> Vec<Option<blocks::Output>> {
        self.config
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| match b {
                Block::Network => blocks::network::text(&self.wifi),
                Block::Volume => blocks::volume::text(&self.sound),
                _ => self.blocks.get(i).cloned().flatten(),
            })
            .collect()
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

    /// The view on the theme's background ([`ri3_ui::backdrop`]).
    fn root(&self, id: IcedId) -> Element<'_, Message> {
        ri3_ui::backdrop(self.view(id), self.palette_of(id).background)
    }

    fn view(&self, id: IcedId) -> Element<'_, Message> {
        if let Some(p) = &self.panel
            && p.id == id
        {
            return self.panel_view();
        }
        if let Some(d) = &self.dialog
            && d.id == id
        {
            return dialog::view(
                &d.dialog,
                &self.panel_theme,
                self.font,
                self.size(),
                Message::DialogPress,
            );
        }
        if let Some((&n, _)) = self.notice_surfaces.iter().find(|(_, s)| s.id == id) {
            return match self.notices.get(n) {
                Some(shown) => notices::view(
                    shown,
                    &self.panel_theme,
                    self.font,
                    self.size(),
                    Message::NoticeClose(n),
                    move |on| Message::NoticeHover(n, on),
                ),
                None => iced::widget::Space::new().into(),
            };
        }
        let output = self
            .surfaces
            .iter()
            .find(|&(_, &i)| i == id)
            .map(|(o, _)| o.as_str())
            .unwrap_or_default();
        let t = &self.theme;

        // Workspaces: `surface` with `text`; the focused one `accent`
        // with `background` text; a persistent one that does not exist
        // `surface` with `text-muted` (`spec/theme.md`).
        let min_width = self.config.workspaces.min_width as f32;
        let shown = self.model.shown_on(output, &self.config.workspaces);
        let workspaces = Row::with_children(shown.into_iter().map(|w| {
            let (bg, fg) = if w.focused {
                (t.accent, t.background)
            } else if w.exists {
                (t.surface, t.text)
            } else {
                (t.surface, t.text_muted)
            };
            // At least `min-width` wide with the label centred; long
            // labels are not cut.
            let width = ri3_ui::text::width(&w.label, self.font, self.size());
            let pad = ((min_width - width) / 2.0).max(8.0);
            button(self.label(w.label))
                .padding([0.0, pad])
                .height(Length::Fill)
                .on_press(Message::Workspace(w.num))
                .style(move |_, _| solid(bg, fg))
                .into()
        }))
        .spacing(2)
        .height(Length::Fill);
        let workspaces = mouse_area(workspaces).on_scroll(|delta| Message::Scroll(scroll_y(delta)));

        let mut bar = row![workspaces]
            .spacing(panels::BAR_SPACING)
            .height(Length::Fill);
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
        // Blocks: `text`, or `warning` / `urgent` / `text-muted` by
        // level; `accent` while their panel is open.
        for (i, shown) in self.block_outputs().into_iter().enumerate() {
            let Some(shown) = shown else {
                continue;
            };
            let block = &self.config.blocks[i];
            let active = Kind::of(block).is_some_and(|k| self.panels.is_open(k, output));
            let c = match shown.level {
                _ if active => t.accent,
                Level::Normal => t.text,
                Level::Warning => t.warning,
                Level::Critical => t.urgent,
                Level::Muted => t.text_muted,
            };
            let label = self.label(shown.text).color(ri3_ui::color(c));
            let area = mouse_area(container(label).padding([0.0, panels::BLOCK_PAD]))
                .on_press(Message::BlockPress(i, output.to_owned()))
                .on_enter(Message::BlockEnter(i, output.to_owned()));
            let area = if *block == Block::Volume {
                area.on_middle_press(Message::BlockMiddle(i))
                    .on_scroll(move |d| Message::BlockScroll(i, scroll_y(d)))
            } else {
                area
            };
            bar = bar.push(area);
        }
        container(bar)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([0.0, panels::BAR_PAD])
            .into()
    }

    fn panel_view(&self) -> Element<'_, Message> {
        if let (Some(c), Some(p)) = (&self.commands, &self.panel) {
            return self.commands_view(c, p.width);
        }
        if let (Some(t), Some(p)) = (&self.themes, &self.panel) {
            return self.themes_view(t, p.width);
        }
        let m = self.metrics();
        let content = match self.panels.open.as_ref().map(|o| o.kind) {
            Some(Kind::Sound) => self
                .sound_panel
                .view(&self.sound, &self.panel_theme, &m, self.sound_config.step)
                .map(Message::SoundPanel),
            Some(Kind::Wifi) => self
                .wifi_panel
                .view(&self.wifi, &self.panel_theme, &m)
                .map(Message::WifiPanel),
            Some(Kind::Commands | Kind::Themes) | None => iced::widget::Space::new().into(),
        };
        panels::frame(&self.panel_theme, content)
    }

    fn themes_view(&self, t: &Themes, width: u32) -> Element<'_, Message> {
        use ri3_ui::list_view::{Row, View};
        let rows = t
            .rows()
            .into_iter()
            .enumerate()
            .map(|(i, (content, selected))| Row {
                content,
                selected,
                on_click: Some(Message::CommandClick(i)),
            })
            .collect();
        let view = View {
            prefix: Some("Theme".into()),
            query: t.query().to_owned(),
            error: None,
            rows,
        };
        self.look(width).view(view, Message::CommandScroll)
    }

    fn commands_view(&self, c: &Commands, width: u32) -> Element<'_, Message> {
        use ri3_ui::list_view::{Content, Row, View};
        let rows = c
            .rows()
            .into_iter()
            .enumerate()
            .map(|(i, (content, selected))| {
                // A message row is clickable only as `Run "…"`.
                let clickable = selected || matches!(content, Content::Item { .. });
                Row {
                    content,
                    selected,
                    on_click: clickable.then_some(Message::CommandClick(i)),
                }
            })
            .collect();
        let view = View {
            prefix: c.prefix(),
            query: c.query().to_owned(),
            error: c.error.clone(),
            rows,
        };
        self.look(width).view(view, Message::CommandScroll)
    }
}

/// Puts `line` at the top of the command panel's history.
fn remember(line: &str) {
    let Some(path) = ri3_ui::history::path(commands::HISTORY) else {
        warn!("history: neither XDG_STATE_HOME nor HOME is set");
        return;
    };
    let keep = |l: &str| ri3_core::command::parse(l).is_ok();
    let new = ri3_ui::history::pushed(&ri3_ui::history::read(&path), line, keep);
    if let Err(e) = ri3_ui::history::write(&path, &new) {
        warn!("history {}: {e}", path.display());
    }
}

fn scroll_y(delta: ScrollDelta) -> f32 {
    match delta {
        ScrollDelta::Lines { y, .. } | ScrollDelta::Pixels { y, .. } => y,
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
