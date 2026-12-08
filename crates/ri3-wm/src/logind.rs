//! logind (RFC 0006): lock before sleep, and on `loginctl lock-session`.
//! And (RFC 0013) `suspend`, `reboot` and `poweroff`, and which of them
//! the session dialog offers.
//!
//! A `delay` inhibitor makes logind wait before sleeping. On
//! `PrepareForSleep(true)` ri3 locks and lets the inhibitor go once the
//! lock screen is up (logind waits at most its `InhibitDelayMaxSec`).
//! After resume a new inhibitor is taken. The D-Bus calls run on threads
//! and reach the event loop as messages.

use std::os::fd::OwnedFd;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ri3_core::command::PowerAction;
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::channel::{self, Sender};
use tracing::{info, warn};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::OwnedObjectPath;

use crate::state::Ri3;

const LOGIND: &str = "org.freedesktop.login1";
const MANAGER_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";
/// Let the inhibitor go after this long even if the lock screen is not
/// up yet, so sleep is not held back for logind's whole delay.
const SLEEP_WAIT: Duration = Duration::from_secs(3);

pub enum Msg {
    /// A new `delay` inhibitor for sleep.
    Inhibitor(OwnedFd),
    /// The system goes to sleep (`true`) or woke up (`false`).
    PrepareForSleep(bool),
    /// `loginctl lock-session`.
    Lock,
    /// The power actions logind allows, for the session dialog on the
    /// output.
    Can(String, Vec<PowerAction>),
    /// logind refused a power action.
    PowerFailed(PowerAction, String),
}

/// What the power thread does.
enum Job {
    /// Ask which power actions are allowed, for the dialog on the output.
    Can(String),
    Power(PowerAction),
}

#[derive(Default)]
pub struct Logind {
    inhibitor: Option<OwnedFd>,
    /// Going to sleep: let the inhibitor go once locked, or by then.
    release_by: Option<Instant>,
    /// The power thread; `None` without logind (nested, headless).
    jobs: Option<mpsc::Sender<Job>>,
}

impl Logind {
    /// Asks logind which power actions the session dialog on `output`
    /// offers; the answer comes as [`Msg::Can`]. Gives `output` back
    /// without logind.
    pub fn ask_power(&self, output: String) -> Result<(), String> {
        match &self.jobs {
            Some(jobs) => jobs.send(Job::Can(output)).map_err(|e| match e.0 {
                Job::Can(o) => o,
                Job::Power(_) => String::new(),
            }),
            None => Err(output),
        }
    }

    /// Asks logind for `action`; a refusal comes as [`Msg::PowerFailed`].
    pub fn power(&self, action: PowerAction) -> Result<(), ()> {
        let jobs = self.jobs.as_ref().ok_or(())?;
        jobs.send(Job::Power(action)).map_err(|_| ())
    }
}

pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (tx, rx) = channel::channel();
    let (jobs, job_rx) = mpsc::channel();
    state.logind.jobs = Some(jobs);
    handle
        .insert_source(rx, |event, (), state| {
            if let channel::Event::Msg(msg) = event {
                state.on_logind(msg);
            }
        })
        .map_err(|e| format!("logind channel: {e}"))?;
    std::thread::spawn(move || {
        let conn = match Connection::system() {
            Ok(c) => c,
            Err(e) => {
                warn!("logind: no system bus ({e}); no lock before sleep");
                return;
            }
        };
        take_inhibitor(&conn, &tx);
        let power = conn.clone();
        let power_tx = tx.clone();
        std::thread::spawn(move || serve_power(&power, &job_rx, &power_tx));
        let session = conn.clone();
        let session_tx = tx.clone();
        std::thread::spawn(move || follow_session(&session, &session_tx));
        follow_sleep(&conn, &tx);
    });
    Ok(())
}

/// Runs power jobs until `ri3` ends.
fn serve_power(conn: &Connection, jobs: &mpsc::Receiver<Job>, tx: &Sender<Msg>) {
    for job in jobs {
        let msg = match job {
            Job::Can(output) => {
                let allowed = PowerAction::ALL
                    .into_iter()
                    .filter(|a| can(conn, *a))
                    .collect();
                Msg::Can(output, allowed)
            }
            Job::Power(action) => {
                // `true`: logind may ask for a password (polkit).
                match conn.call_method(
                    Some(LOGIND),
                    MANAGER_PATH,
                    Some(MANAGER),
                    action.method(),
                    &(true,),
                ) {
                    Ok(_) => continue,
                    Err(e) => Msg::PowerFailed(action, e.to_string()),
                }
            }
        };
        if tx.send(msg).is_err() {
            return;
        }
    }
}

/// Whether logind answers `yes` to `CanSuspend` and the like.
fn can(conn: &Connection, action: PowerAction) -> bool {
    let reply = conn.call_method(
        Some(LOGIND),
        MANAGER_PATH,
        Some(MANAGER),
        action.can_method(),
        &(),
    );
    match reply.and_then(|r| r.body().deserialize::<String>()) {
        Ok(answer) => allowed(&answer),
        Err(e) => {
            warn!("logind {}: {e}", action.can_method());
            false
        }
    }
}

/// logind's answer to `Can…`: only `yes` shows the action; `no`, `na`
/// and `challenge` (needs a password) do not.
fn allowed(answer: &str) -> bool {
    answer == "yes"
}

fn take_inhibitor(conn: &Connection, tx: &Sender<Msg>) {
    let reply = conn.call_method(
        Some(LOGIND),
        MANAGER_PATH,
        Some(MANAGER),
        "Inhibit",
        &("sleep", "ri3", "Lock the screen before sleep", "delay"),
    );
    match reply.and_then(|r| r.body().deserialize::<zbus::zvariant::OwnedFd>()) {
        Ok(fd) => {
            let _ = tx.send(Msg::Inhibitor(fd.into()));
        }
        Err(e) => warn!("logind: cannot delay sleep ({e}); sleep may come before the lock"),
    }
}

fn signals(
    conn: &Connection,
    interface: &str,
    member: &str,
    path: Option<&str>,
) -> Option<MessageIterator> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(LOGIND)
        .and_then(|b| b.interface(interface))
        .and_then(|b| b.member(member))
        .and_then(|b| match path {
            Some(p) => b.path(p),
            None => Ok(b),
        })
        .map(zbus::match_rule::Builder::build);
    match rule.and_then(|r| MessageIterator::for_match_rule(r, conn, Some(16))) {
        Ok(i) => Some(i),
        Err(e) => {
            warn!("logind: cannot follow {member}: {e}");
            None
        }
    }
}

fn follow_sleep(conn: &Connection, tx: &Sender<Msg>) {
    let Some(iter) = signals(conn, MANAGER, "PrepareForSleep", None) else {
        return;
    };
    for msg in iter.flatten() {
        let Ok(going) = msg.body().deserialize::<bool>() else {
            continue;
        };
        if tx.send(Msg::PrepareForSleep(going)).is_err() {
            return;
        }
        if !going {
            take_inhibitor(conn, tx);
        }
    }
}

fn follow_session(conn: &Connection, tx: &Sender<Msg>) {
    let reply = conn.call_method(
        Some(LOGIND),
        MANAGER_PATH,
        Some(MANAGER),
        "GetSessionByPID",
        &(std::process::id(),),
    );
    let path = match reply.and_then(|r| r.body().deserialize::<OwnedObjectPath>()) {
        Ok(p) => p,
        Err(e) => {
            warn!("logind: no session for ri3 ({e}); `loginctl lock-session` does nothing");
            return;
        }
    };
    let Some(iter) = signals(conn, SESSION, "Lock", Some(path.as_str())) else {
        return;
    };
    for _ in iter.flatten() {
        if tx.send(Msg::Lock).is_err() {
            return;
        }
    }
}

impl Ri3 {
    fn on_logind(&mut self, msg: Msg) {
        match msg {
            Msg::Inhibitor(fd) => self.logind.inhibitor = Some(fd),
            Msg::PrepareForSleep(true) => {
                if !self.config.lock.before_sleep {
                    self.logind.inhibitor = None;
                    return;
                }
                info!("going to sleep: locking");
                if let Err(e) = self.lock_session() {
                    warn!("{e}");
                    self.logind.inhibitor = None;
                    return;
                }
                if self.lock_is_up() {
                    self.logind.inhibitor = None;
                } else {
                    self.logind.release_by = Some(Instant::now() + SLEEP_WAIT);
                }
            }
            Msg::PrepareForSleep(false) => {
                info!("woke up");
                self.logind.release_by = None;
                // Input may not come at once; show the lock screen.
                self.idle_input();
                self.backend.set_screens(true);
            }
            Msg::Lock => {
                info!("logind asks to lock");
                if let Err(e) = self.lock_session() {
                    warn!("{e}");
                }
            }
            Msg::Can(output, actions) => self.open_session_dialog(output, &actions),
            Msg::PowerFailed(action, e) => {
                warn!("logind {}: {e}", action.method());
                self.power_failed(action, &e);
            }
        }
    }

    /// The lock screen is up: sleep may go on.
    pub fn on_locked(&mut self) {
        if self.logind.release_by.take().is_some() {
            self.logind.inhibitor = None;
        }
    }

    /// Lets the inhibitor go when the lock took too long.
    pub fn logind_tick(&mut self, now: Instant) {
        if self.logind.release_by.is_some_and(|t| now >= t) {
            warn!("going to sleep before the lock screen was up");
            self.logind.release_by = None;
            self.logind.inhibitor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_yes_allows_an_action() {
        assert!(super::allowed("yes"));
        for no in ["no", "na", "challenge", ""] {
            assert!(!super::allowed(no), "{no}");
        }
    }
}
