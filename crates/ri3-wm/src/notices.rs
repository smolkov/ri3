//! Notices and the session dialog (RFC 0013): `ri3` only passes them to
//! `ri3-status`, which draws them. See `spec/status-bar.md`, "Notices",
//! and "Session dialog".

use ri3_core::command::PowerAction;
use ri3_core::ipc::{Event, EventKind};
use ri3_core::notice::{Level, Notice};
use tracing::{info, warn};

use crate::state::Ri3;

/// The most of `ri3`'s own notices held while `ri3-status` is not
/// running yet; older ones are dropped.
const HELD: usize = 3;

/// `ri3`'s own notices waiting for `ri3-status`, such as a startup
/// program that failed before the bar was up.
#[derive(Default)]
pub struct Held {
    notices: Vec<Notice>,
}

impl Ri3 {
    /// The name of the focused output.
    pub fn focused_output_name(&self) -> String {
        self.tree.output_name(self.tree.focused_output()).to_owned()
    }

    fn notice_event(&self, notice: &Notice) -> Event {
        Event::notice(
            notice,
            self.focused_output_name(),
            self.config.notices.timeout,
        )
    }

    /// One of `ri3`'s own notices: always in the log; shown when notices
    /// are on, once `ri3-status` runs.
    pub fn notice(&mut self, notice: &Notice) {
        let text = notice.text.replace('\n', ": ");
        match notice.level {
            Level::Info => info!("notice: {text}"),
            Level::Warning | Level::Error => warn!("notice: {text}"),
        }
        if !self.config.notices.enabled {
            return;
        }
        if self.ipc.has_subscriber(EventKind::Notice) {
            let event = self.notice_event(notice);
            self.emit(&[event]);
        } else {
            let held = &mut self.held_notices.notices;
            held.push(notice.clone());
            let extra = held.len().saturating_sub(HELD);
            held.drain(..extra);
        }
    }

    /// Shows the held notices once someone shows them.
    pub fn flush_notices(&mut self) {
        if self.held_notices.notices.is_empty() || !self.ipc.has_subscriber(EventKind::Notice) {
            return;
        }
        let held = std::mem::take(&mut self.held_notices.notices);
        let events: Vec<Event> = held.iter().map(|n| self.notice_event(n)).collect();
        self.emit(&events);
    }

    /// `notify`: fails without `ri3-status`; with notices off, only logs.
    pub fn notify(&mut self, notice: &Notice) -> Result<(), String> {
        if !self.ipc.has_subscriber(EventKind::Notice) {
            return Err("`notify`: no ri3-status is running".into());
        }
        if !self.config.notices.enabled {
            info!("notify (notices are off): {}", notice.text);
            return Ok(());
        }
        let event = self.notice_event(notice);
        self.emit(&[event]);
        Ok(())
    }

    /// `session-dialog`: asks logind which power actions it allows, then
    /// passes the dialog to `ri3-status`. Without logind, it has none.
    pub fn session_dialog(&mut self) -> Result<(), String> {
        if self.lock.is_locked() {
            return Err("`session-dialog`: session is locked".into());
        }
        let output = self.focused_output_name();
        if let Err(output) = self.logind.ask_power(output) {
            self.open_session_dialog(output, &[]);
        }
        Ok(())
    }

    /// logind answered: open the dialog with the actions it allows.
    pub fn open_session_dialog(&mut self, output: String, actions: &[PowerAction]) {
        if self.lock.is_locked() {
            return;
        }
        self.emit(&[Event::session_dialog(output, actions)]);
    }

    /// `suspend`, `reboot` or `poweroff`.
    pub fn power(&mut self, action: PowerAction) -> Result<(), String> {
        info!("{}", action.name());
        self.logind.power(action).map_err(|()| {
            format!(
                "`{}`: needs logind, which only a ri3 started from a text console uses",
                action.name()
            )
        })
    }

    /// A power action logind refused.
    pub fn power_failed(&mut self, action: PowerAction, error: &str) {
        self.notice(&Notice::new(
            Level::Error,
            format!("Cannot {}\n{error}", action_verb(action)),
        ));
    }
}

fn action_verb(action: PowerAction) -> &'static str {
    match action {
        PowerAction::Suspend => "suspend",
        PowerAction::Reboot => "reboot",
        PowerAction::PowerOff => "power off",
    }
}
