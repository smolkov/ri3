//! The lock screen: a surface per output, each with the time, the date
//! and the password field (`spec/lock-screen.md`).

use std::sync::Mutex;
use std::time::Duration;

use chrono::Local;
use iced::alignment::Horizontal;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::widget::{Space, column, container, text};
use iced::{Background, Border, Element, Length, Subscription, Task};
use iced_sessionlock::to_session_message;
use ri3_core::ipc::{Request, socket_path};
use ri3_core::theme::{Rgba, Theme};
use ri3_ui::key::Key;
use tracing::{info, warn};

use crate::auth;
use crate::field::{Field, Outcome, Status};

/// The field's width.
const FIELD_WIDTH: f32 = 320.0;

#[to_session_message]
#[derive(Debug, Clone)]
pub enum Message {
    /// A key, and whether `Shift` was held.
    Key(Key, bool),
    Tick,
    Checked(Result<(), String>),
}

struct Lock {
    field: Field,
    user: String,
    theme: Theme,
    font: iced::Font,
    size: f32,
    /// The time and the date shown.
    now: (String, String),
}

pub fn run() -> Result<(), String> {
    let user = auth::user()?;
    let (font, size) = bar_font();
    info!("locked for {user}; PAM service `{}`", auth::service());
    let boot = Mutex::new(Some(user));
    iced_sessionlock::application(
        move || {
            let user = boot
                .lock()
                .ok()
                .and_then(|mut b| b.take())
                .expect("the lock screen boots once");
            Lock {
                field: Field::default(),
                user,
                theme: Theme::default(),
                font,
                size,
                now: now(),
            }
        },
        Lock::update,
        Lock::view,
    )
    .theme(|l: &Lock| ri3_ui::iced_theme(&l.theme))
    .style(|l: &Lock, _: &iced::Theme| iced::theme::Style {
        background_color: ri3_ui::color(l.theme.background),
        text_color: ri3_ui::color(l.theme.text),
    })
    .subscription(|_: &Lock| {
        Subscription::batch([
            iced::event::listen_with(input_event),
            Subscription::run(ticks).map(|()| Message::Tick),
        ])
    })
    .default_font(font)
    .run()
    .map_err(|e| format!("cannot lock: {e}"))
}

/// The bar's font, until `[theme] font` is built; sans without `ri3`.
fn bar_font() -> (iced::Font, f32) {
    let config = socket_path()
        .and_then(|p| std::os::unix::net::UnixStream::connect(p).ok())
        .and_then(|s| request(s, &Request::GetBarConfig).ok())
        .and_then(|v| serde_json::from_value::<ri3_core::config::Bar>(v).ok())
        .unwrap_or_default();
    let font = ri3_ui::font(&config.font.family);
    if ri3_ui::text::installed(font) {
        (font, config.font.pixels())
    } else {
        warn!("font `{}` is not installed; using sans", config.font.family);
        (ri3_ui::font("sans"), config.font.pixels())
    }
}

fn request(
    stream: std::os::unix::net::UnixStream,
    request: &Request,
) -> Result<serde_json::Value, String> {
    use std::io::{BufRead, BufReader, Write};
    let mut line = serde_json::to_string(request).map_err(|e| e.to_string())?;
    line.push('\n');
    (&stream)
        .write_all(line.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(&stream)
        .read_line(&mut reply)
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&reply).map_err(|e| e.to_string())
}

fn input_event(event: iced::Event, _: iced::event::Status, _: iced::window::Id) -> Option<Message> {
    use iced::keyboard::Event as K;
    match event {
        iced::Event::Keyboard(K::KeyPressed {
            key,
            modifiers,
            text,
            ..
        }) => Key::from_iced(&key, modifiers, text.as_deref())
            .map(|k| Message::Key(k, modifiers.shift())),
        _ => None,
    }
}

/// A tick every second, for the clock.
fn ticks() -> impl Stream<Item = ()> {
    iced::stream::channel(1, async |mut out| {
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            while tx.unbounded_send(()).is_ok() {
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        while let Some(()) = rx.next().await {
            if out.send(()).await.is_err() {
                break;
            }
        }
    })
}

fn now() -> (String, String) {
    let now = Local::now();
    (
        now.format("%H:%M").to_string(),
        now.format("%A, %-d %B").to_string(),
    )
}

impl Lock {
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Key(key, shift) => match self.field.key(&key, shift) {
                Outcome::None => Task::none(),
                Outcome::Check(password) => {
                    let user = self.user.clone();
                    let (tx, rx) = iced::futures::channel::oneshot::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(auth::check(&user, password));
                    });
                    Task::perform(rx, |r| {
                        Message::Checked(r.unwrap_or_else(|_| Err("PAM: no answer".into())))
                    })
                }
            },
            Message::Checked(Ok(())) => {
                info!("unlocked");
                self.field.checked(true);
                Task::done(Message::UnLock)
            }
            Message::Checked(Err(e)) => {
                warn!("{e}");
                self.field.checked(false);
                Task::none()
            }
            Message::Tick => {
                self.now = now();
                Task::none()
            }
            Message::UnLock => Task::none(),
        }
    }

    fn label<'a>(&self, s: impl text::IntoFragment<'a>, size: f32, c: Rgba) -> text::Text<'a> {
        text(s).font(self.font).size(size).color(ri3_ui::color(c))
    }

    fn view(&self, _window: iced::window::Id) -> Element<'_, Message> {
        let t = &self.theme;
        let size = self.size;
        let edge = match self.field.status {
            Status::Typing => t.accent,
            Status::Checking => t.text_muted,
            Status::Wrong => t.urgent,
            Status::Unlocking => t.success,
        };
        let dots = "●".repeat(self.field.len());
        let (bg, edge) = (ri3_ui::color(t.surface), ri3_ui::color(edge));
        let field = container(self.label(dots, size * 1.2, t.text))
            .width(Length::Fixed(FIELD_WIDTH))
            .height(Length::Fixed((size * 1.2 * 1.3 + 16.0).ceil()))
            .padding([6, 12])
            .style(move |_| container::Style {
                background: Some(Background::Color(bg)),
                border: Border {
                    color: edge,
                    width: 2.0,
                    radius: 6.0.into(),
                },
                ..container::Style::default()
            });
        let (note, color) = match self.field.status {
            Status::Checking => ("Checking…", t.text_muted),
            Status::Wrong => ("Wrong password", t.urgent),
            _ if self.field.caps_lock => ("Caps Lock is on", t.warning),
            _ => ("", t.text_muted),
        };
        let content = column![
            self.label(&self.now.0, size * 6.0, t.text),
            self.label(&self.now.1, size * 1.5, t.text_muted),
            Space::new().height(Length::Fixed(size * 3.0)),
            field,
            self.label(note, size, color),
        ]
        .spacing(size * 0.6)
        .align_x(Horizontal::Center);
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    }
}
