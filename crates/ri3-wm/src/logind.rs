//! logind (RFC 0006): lock before sleep, and on `loginctl lock-session`.
//!
//! A `delay` inhibitor makes logind wait before sleeping. On
//! `PrepareForSleep(true)` ri3 locks and lets the inhibitor go once the
//! lock screen is up (logind waits at most its `InhibitDelayMaxSec`).
//! After resume a new inhibitor is taken. The D-Bus calls run on threads
//! and reach the event loop as messages.

use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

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
}

#[derive(Default)]
pub struct Logind {
    inhibitor: Option<OwnedFd>,
    /// Going to sleep: let the inhibitor go once locked, or by then.
    release_by: Option<Instant>,
}

pub fn init(handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (tx, rx) = channel::channel();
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
        let session = conn.clone();
        let session_tx = tx.clone();
        std::thread::spawn(move || follow_session(&session, &session_tx));
        follow_sleep(&conn, &tx);
    });
    Ok(())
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
