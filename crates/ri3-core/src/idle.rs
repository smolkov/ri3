//! The idle timer: when to lock and to turn the screens off after a time
//! without input (`spec/lock-screen.md`). Time is passed in, so it is
//! tested without waiting.

use std::time::{Duration, Instant};

use crate::config::Idle;

/// What the compositor does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleAction {
    Lock,
    ScreensOff,
    ScreensOn,
}

#[derive(Clone, Debug)]
pub struct IdleTimer {
    config: Idle,
    last_input: Instant,
    locked: bool,
    screens_off: bool,
    inhibited: bool,
}

impl IdleTimer {
    pub fn new(config: Idle, now: Instant) -> Self {
        Self {
            config,
            last_input: now,
            locked: false,
            screens_off: false,
            inhibited: false,
        }
    }

    /// A changed `[idle]`: the times count again from `now`.
    pub fn set_config(&mut self, config: Idle, now: Instant) {
        self.config = config;
        self.last_input = now;
        self.locked = false;
    }

    /// A key, pointer or touch event. Turns the screens on if they were
    /// off; the caller then drops the event.
    pub fn input(&mut self, now: Instant) -> Option<IdleAction> {
        self.last_input = now;
        self.locked = false;
        if self.screens_off {
            self.screens_off = false;
            return Some(IdleAction::ScreensOn);
        }
        None
    }

    /// Whether a visible surface holds an idle inhibitor. While one does,
    /// the times do not run; they start again when it lets go.
    pub fn set_inhibited(&mut self, inhibited: bool, now: Instant) {
        if self.inhibited && !inhibited {
            self.last_input = now;
        }
        self.inhibited = inhibited;
    }

    pub fn screens_off(&self) -> bool {
        self.screens_off
    }

    /// What is due at `now`, each action once per idle period.
    pub fn tick(&mut self, now: Instant) -> Vec<IdleAction> {
        if self.inhibited {
            self.last_input = now;
            return Vec::new();
        }
        let idle = now.saturating_duration_since(self.last_input);
        let due = |after: Option<Duration>| after.is_some_and(|a| idle >= a);
        let mut out = Vec::new();
        if !self.locked && due(self.config.lock) {
            self.locked = true;
            out.push(IdleAction::Lock);
        }
        if !self.screens_off && due(self.config.screens_off) {
            self.screens_off = true;
            out.push(IdleAction::ScreensOff);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(lock: u64, off: u64) -> Idle {
        let secs = |s| (s > 0).then(|| Duration::from_secs(s));
        Idle {
            lock: secs(lock),
            screens_off: secs(off),
        }
    }

    fn at(start: Instant, s: u64) -> Instant {
        start + Duration::from_secs(s)
    }

    #[test]
    fn locks_then_turns_the_screens_off_once() {
        let t0 = Instant::now();
        let mut idle = IdleTimer::new(config(300, 600), t0);
        assert!(idle.tick(at(t0, 299)).is_empty());
        assert_eq!(idle.tick(at(t0, 300)), [IdleAction::Lock]);
        assert!(idle.tick(at(t0, 400)).is_empty());
        assert_eq!(idle.tick(at(t0, 600)), [IdleAction::ScreensOff]);
        assert!(idle.screens_off());
        assert!(idle.tick(at(t0, 900)).is_empty());
    }

    #[test]
    fn input_restarts_and_turns_the_screens_on() {
        let t0 = Instant::now();
        let mut idle = IdleTimer::new(config(10, 20), t0);
        assert_eq!(idle.input(at(t0, 5)), None);
        assert!(idle.tick(at(t0, 14)).is_empty());
        assert_eq!(idle.tick(at(t0, 15)), [IdleAction::Lock]);
        assert_eq!(idle.tick(at(t0, 25)), [IdleAction::ScreensOff]);
        assert_eq!(idle.input(at(t0, 30)), Some(IdleAction::ScreensOn));
        assert!(!idle.screens_off());
        // A new idle period locks again (ri3 ignores it while locked).
        assert_eq!(idle.tick(at(t0, 40)), [IdleAction::Lock]);
    }

    #[test]
    fn both_at_once_when_the_times_are_equal() {
        let t0 = Instant::now();
        let mut idle = IdleTimer::new(config(60, 60), t0);
        assert_eq!(
            idle.tick(at(t0, 60)),
            [IdleAction::Lock, IdleAction::ScreensOff]
        );
    }

    #[test]
    fn zero_means_never() {
        let t0 = Instant::now();
        let mut idle = IdleTimer::new(config(0, 0), t0);
        assert!(idle.tick(at(t0, 100_000)).is_empty());
    }

    #[test]
    fn an_inhibitor_stops_the_times() {
        let t0 = Instant::now();
        let mut idle = IdleTimer::new(config(10, 0), t0);
        idle.set_inhibited(true, at(t0, 5));
        assert!(idle.tick(at(t0, 50)).is_empty());
        idle.set_inhibited(false, at(t0, 60));
        assert!(idle.tick(at(t0, 69)).is_empty());
        assert_eq!(idle.tick(at(t0, 70)), [IdleAction::Lock]);
    }

    #[test]
    fn a_new_config_counts_from_now() {
        let t0 = Instant::now();
        let mut idle = IdleTimer::new(config(10, 0), t0);
        idle.set_config(config(20, 0), at(t0, 9));
        assert!(idle.tick(at(t0, 28)).is_empty());
        assert_eq!(idle.tick(at(t0, 29)), [IdleAction::Lock]);
    }
}
