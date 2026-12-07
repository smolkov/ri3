//! The Power page, its first part (RFC 0008): the lock and idle times of
//! `[lock]` and `[idle]` (`spec/settings.md`, `spec/lock-screen.md`).

use std::fmt;
use std::time::Duration;

use iced::widget::{button, column, pick_list, row, text_input, toggler};
use iced::{Element, Length};
use ri3_core::config::{Config, Idle, LOCK_PROGRAM, Lock};

use super::{Change, heading, setting};
use crate::config_file::Edit;

/// A time on the page: seconds, `None` for never.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Time {
    After(u64),
    Never,
    /// "Other…": a field to type minutes in.
    Other,
}

const CHOICES: [Time; 9] = [
    Time::After(60),
    Time::After(120),
    Time::After(300),
    Time::After(600),
    Time::After(900),
    Time::After(1800),
    Time::After(3600),
    Time::Never,
    Time::Other,
];

impl Time {
    fn of(d: Option<Duration>) -> Self {
        d.map_or(Self::Never, |d| Self::After(d.as_secs()))
    }

    /// The value in the config: seconds, `0` for never.
    fn seconds(self) -> Option<i64> {
        match self {
            Self::After(s) => i64::try_from(s).ok(),
            Self::Never => Some(0),
            Self::Other => None,
        }
    }

    /// The choices, with `current` among them when it is not one.
    fn choices(current: Self) -> Vec<Self> {
        let mut out = CHOICES.to_vec();
        if !out.contains(&current) {
            out.insert(out.len() - 2, current);
        }
        out
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Never => f.write_str("Never"),
            Self::Other => f.write_str("Other…"),
            Self::After(3600) => f.write_str("1 hour"),
            Self::After(s) if s % 3600 == 0 => write!(f, "{} hours", s / 3600),
            Self::After(60) => f.write_str("1 minute"),
            Self::After(s) if s % 60 == 0 => write!(f, "{} minutes", s / 60),
            Self::After(s) => write!(f, "{s} seconds"),
        }
    }
}

/// Which time a message is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Lock,
    ScreensOff,
}

impl Which {
    const fn key(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::ScreensOff => "screens-off",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Pick(Which, Time),
    /// Minutes typed into the "Other…" field.
    Minutes(Which, String),
    MinutesDone(Which),
    BeforeSleep(bool),
    Program(String),
    ProgramDone,
    LockNow,
}

/// What the page shows beside the config: fields being typed in.
#[derive(Debug, Default)]
pub struct Power {
    /// The "Other…" field of each time, while it is open.
    lock_minutes: Option<String>,
    screens_off_minutes: Option<String>,
    /// The lock program as typed, until Enter.
    program: Option<String>,
    /// Why typed input is not used.
    error: Option<String>,
}

impl Power {
    fn minutes_mut(&mut self, which: Which) -> &mut Option<String> {
        match which {
            Which::Lock => &mut self.lock_minutes,
            Which::ScreensOff => &mut self.screens_off_minutes,
        }
    }

    pub fn update(&mut self, message: Message, config: &Config) -> Change {
        self.error = None;
        match message {
            Message::Pick(which, Time::Other) => {
                let current = time(&config.idle, which);
                *self.minutes_mut(which) = Some(match current {
                    Time::After(s) => (s / 60).max(1).to_string(),
                    _ => String::new(),
                });
                Change::None
            }
            Message::Pick(which, t) => {
                *self.minutes_mut(which) = None;
                idle_edit(which, t)
            }
            Message::Minutes(which, s) => {
                *self.minutes_mut(which) = Some(s);
                Change::None
            }
            Message::MinutesDone(which) => {
                let typed = self.minutes_mut(which).clone().unwrap_or_default();
                match parse_minutes(&typed) {
                    Ok(t) => {
                        *self.minutes_mut(which) = None;
                        idle_edit(which, t)
                    }
                    Err(e) => {
                        self.error = Some(e);
                        Change::None
                    }
                }
            }
            Message::BeforeSleep(on) => Change::Edits(vec![Edit::set_or_default(
                &["lock", "before-sleep"],
                on,
                Lock::default().before_sleep,
            )]),
            Message::Program(s) => {
                self.program = Some(s);
                Change::None
            }
            Message::ProgramDone => {
                let Some(typed) = self.program.take() else {
                    return Change::None;
                };
                let typed = typed.trim().to_owned();
                if typed.is_empty() {
                    self.error = Some("The lock screen program must not be empty.".into());
                    self.program = Some(typed);
                    return Change::None;
                }
                Change::Edits(vec![Edit::set_or_default(
                    &["lock", "command"],
                    typed,
                    LOCK_PROGRAM.to_owned(),
                )])
            }
            Message::LockNow => Change::Command("lock".into()),
        }
    }

    pub fn view<'a>(&'a self, config: &Config) -> Element<'a, Message> {
        let time_row = |label: &'a str, which: Which, minutes: &'a Option<String>| {
            let current = time(&config.idle, which);
            let picker = pick_list(Time::choices(current), Some(current), move |t| {
                Message::Pick(which, t)
            })
            .width(160);
            let control: Element<'a, Message> = match minutes {
                Some(m) => row![
                    text_input("minutes", m)
                        .on_input(move |s| Message::Minutes(which, s))
                        .on_submit(Message::MinutesDone(which))
                        .width(80),
                    picker
                ]
                .spacing(8)
                .into(),
                None => picker.into(),
            };
            setting(label, None, control)
        };
        let program = self.program.as_deref().unwrap_or(&config.lock.command);
        let mut page = column![
            heading("Idle and lock"),
            time_row("Lock after", Which::Lock, &self.lock_minutes),
            time_row(
                "Turn screens off after",
                Which::ScreensOff,
                &self.screens_off_minutes
            ),
            setting(
                "Lock before sleep",
                Some("Lock the session before the computer suspends or hibernates.".into()),
                toggler(config.lock.before_sleep).on_toggle(Message::BeforeSleep),
            ),
            setting(
                "Lock screen program",
                Some(format!(
                    "`{LOCK_PROGRAM}`, or a locker such as `swaylock -f`. Enter saves it."
                )),
                row![
                    text_input(LOCK_PROGRAM, program)
                        .on_input(Message::Program)
                        .on_submit(Message::ProgramDone)
                        .width(200),
                    button("Lock now").on_press(Message::LockNow)
                ]
                .spacing(8),
            ),
        ]
        .spacing(16)
        .width(Length::Fill);
        if let Some(e) = &self.error {
            page = page.push(super::warning(e.clone()));
        }
        page.into()
    }
}

fn time(idle: &Idle, which: Which) -> Time {
    Time::of(match which {
        Which::Lock => idle.lock,
        Which::ScreensOff => idle.screens_off,
    })
}

fn idle_edit(which: Which, t: Time) -> Change {
    let default = Time::of(match which {
        Which::Lock => Idle::default().lock,
        Which::ScreensOff => Idle::default().screens_off,
    });
    match (t.seconds(), default.seconds()) {
        (Some(v), Some(d)) => {
            Change::Edits(vec![Edit::set_or_default(&["idle", which.key()], v, d)])
        }
        _ => Change::None,
    }
}

/// Minutes typed in: a whole number from 1 to 1440 (a day, the most
/// `[idle]` takes).
fn parse_minutes(s: &str) -> Result<Time, String> {
    match s.trim().parse::<u64>() {
        Ok(m) if (1..=1440).contains(&m) => Ok(Time::After(m * 60)),
        _ => Err(format!(
            "`{}` is not a number of minutes from 1 to 1440.",
            s.trim()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edits(c: Change) -> Vec<Edit> {
        match c {
            Change::Edits(e) => e,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn times_read_well() {
        assert_eq!(Time::After(60).to_string(), "1 minute");
        assert_eq!(Time::After(300).to_string(), "5 minutes");
        assert_eq!(Time::After(7200).to_string(), "2 hours");
        assert_eq!(Time::After(90).to_string(), "90 seconds");
        assert_eq!(Time::Never.to_string(), "Never");
        // A time from the config that is not a choice is offered too.
        assert!(Time::choices(Time::After(90)).contains(&Time::After(90)));
        assert_eq!(Time::choices(Time::After(300)).len(), CHOICES.len());
    }

    #[test]
    fn picking_writes_seconds_and_never_is_zero() {
        let c = Config::default();
        let mut p = Power::default();
        assert_eq!(
            edits(p.update(Message::Pick(Which::Lock, Time::After(60)), &c)),
            vec![Edit::set(&["idle", "lock"], 60)]
        );
        assert_eq!(
            edits(p.update(Message::Pick(Which::ScreensOff, Time::Never), &c)),
            vec![Edit::set(&["idle", "screens-off"], 0)]
        );
        // The default is removed, not written.
        assert_eq!(
            edits(p.update(Message::Pick(Which::Lock, Time::After(300)), &c)),
            vec![Edit::remove(&["idle", "lock"])]
        );
    }

    #[test]
    fn other_takes_minutes() {
        let c = Config::default();
        let mut p = Power::default();
        assert!(matches!(
            p.update(Message::Pick(Which::Lock, Time::Other), &c),
            Change::None
        ));
        assert_eq!(p.lock_minutes.as_deref(), Some("5"));
        p.update(Message::Minutes(Which::Lock, "45".into()), &c);
        assert_eq!(
            edits(p.update(Message::MinutesDone(Which::Lock), &c)),
            vec![Edit::set(&["idle", "lock"], 2700)]
        );
        assert_eq!(p.lock_minutes, None);
        p.update(Message::Pick(Which::Lock, Time::Other), &c);
        p.update(Message::Minutes(Which::Lock, "0".into()), &c);
        assert!(matches!(
            p.update(Message::MinutesDone(Which::Lock), &c),
            Change::None
        ));
        assert!(p.error.is_some());
    }

    #[test]
    fn lock_settings() {
        let c = Config::default();
        let mut p = Power::default();
        assert_eq!(
            edits(p.update(Message::BeforeSleep(false), &c)),
            vec![Edit::set(&["lock", "before-sleep"], false)]
        );
        p.update(Message::Program(" swaylock -f ".into()), &c);
        assert_eq!(
            edits(p.update(Message::ProgramDone, &c)),
            vec![Edit::set(&["lock", "command"], "swaylock -f")]
        );
        p.update(Message::Program("ri3-lock".into()), &c);
        assert_eq!(
            edits(p.update(Message::ProgramDone, &c)),
            vec![Edit::remove(&["lock", "command"])]
        );
        p.update(Message::Program("  ".into()), &c);
        assert!(matches!(p.update(Message::ProgramDone, &c), Change::None));
        assert!(matches!(p.update(Message::LockNow, &c), Change::Command(l) if l == "lock"));
    }
}
