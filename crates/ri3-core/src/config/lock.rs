//! `[lock]` and `[idle]`: the lock screen and what happens without
//! input (`spec/lock-screen.md`).

use std::ops::Range;
use std::time::Duration;

use serde::Deserialize;
use toml::Spanned;

use super::ConfigError;

/// `[lock]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    /// Run through `sh -c` to lock; it must use `ext-session-lock`.
    pub command: String,
    /// Lock before the computer sleeps.
    pub before_sleep: bool,
}

/// The program `ri3` finds next to itself when `command` is this.
pub const LOCK_PROGRAM: &str = "ri3-lock";

impl Default for Lock {
    fn default() -> Self {
        Self {
            command: LOCK_PROGRAM.into(),
            before_sleep: true,
        }
    }
}

/// `[idle]`: times without input; `None` never.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Idle {
    pub lock: Option<Duration>,
    pub screens_off: Option<Duration>,
}

impl Default for Idle {
    fn default() -> Self {
        Self {
            lock: Some(Duration::from_secs(300)),
            screens_off: Some(Duration::from_secs(600)),
        }
    }
}

/// The most seconds an idle time can be: a day.
pub const IDLE_MAX: i64 = 86_400;

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct RawLock {
    command: Option<Spanned<String>>,
    before_sleep: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct RawIdle {
    lock: Option<Spanned<i64>>,
    screens_off: Option<Spanned<i64>>,
}

impl RawLock {
    pub(super) fn build(
        self,
        at: impl Fn(Range<usize>, String) -> ConfigError,
    ) -> Result<Lock, ConfigError> {
        let defaults = Lock::default();
        let command = match self.command {
            None => defaults.command,
            Some(c) if c.get_ref().trim().is_empty() => {
                return Err(at(
                    c.span(),
                    "lock command must not be empty; use a locker such as \"ri3-lock\"".into(),
                ));
            }
            Some(c) => c.get_ref().trim().to_owned(),
        };
        Ok(Lock {
            command,
            before_sleep: self.before_sleep.unwrap_or(defaults.before_sleep),
        })
    }
}

impl RawIdle {
    pub(super) fn build(
        self,
        at: impl Fn(Range<usize>, String) -> ConfigError,
    ) -> Result<Idle, ConfigError> {
        let defaults = Idle::default();
        let time = |value: Option<Spanned<i64>>, name: &str, default: Option<Duration>| {
            let Some(v) = value else {
                return Ok(default);
            };
            let secs = *v.get_ref();
            if !(0..=IDLE_MAX).contains(&secs) {
                return Err(at(
                    v.span(),
                    format!("idle {name} must be from 0 to {IDLE_MAX} seconds, got {secs}"),
                ));
            }
            Ok((secs > 0).then(|| Duration::from_secs(secs.unsigned_abs())))
        };
        Ok(Idle {
            lock: time(self.lock, "lock", defaults.lock)?,
            screens_off: time(self.screens_off, "screens-off", defaults.screens_off)?,
        })
    }
}
