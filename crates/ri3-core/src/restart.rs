//! When to start a program again after it exits: the bar now, and
//! `[[startup]] restart = true` later (RFC 0002). Waits 1, 2, 4 … up to
//! 60 seconds between tries, and gives up after 5 exits in a minute.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const FIRST_DELAY: Duration = Duration::from_secs(1);
pub const MAX_DELAY: Duration = Duration::from_secs(60);
/// Exits within [`WINDOW`] that make it give up.
pub const MAX_EXITS: usize = 5;
pub const WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub struct Restarts {
    exits: VecDeque<Instant>,
    delay: Duration,
    started: Option<Instant>,
}

impl Default for Restarts {
    fn default() -> Self {
        Self {
            exits: VecDeque::new(),
            delay: FIRST_DELAY,
            started: None,
        }
    }
}

impl Restarts {
    /// The program started at `now`.
    pub fn started(&mut self, now: Instant) {
        self.started = Some(now);
    }

    /// The program exited at `now`: how long to wait before starting it
    /// again, or `None` to give up. A run that lasted a minute or more
    /// starts the waiting over at one second.
    pub fn exited(&mut self, now: Instant) -> Option<Duration> {
        while self
            .exits
            .front()
            .is_some_and(|&t| now.duration_since(t) >= WINDOW)
        {
            self.exits.pop_front();
        }
        self.exits.push_back(now);
        if self.exits.len() >= MAX_EXITS {
            return None;
        }
        if self
            .started
            .is_some_and(|s| now.duration_since(s) >= WINDOW)
        {
            self.delay = FIRST_DELAY;
        }
        let wait = self.delay;
        self.delay = (self.delay * 2).min(MAX_DELAY);
        Some(wait)
    }

    /// Forgets the history, for a start the user asked for (`reload`).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn waits_double_and_it_gives_up_after_five_quick_exits() {
        let t0 = Instant::now();
        let mut r = Restarts::default();
        r.started(t0);
        assert_eq!(r.exited(t0 + secs(1)), Some(secs(1)));
        assert_eq!(r.exited(t0 + secs(3)), Some(secs(2)));
        assert_eq!(r.exited(t0 + secs(7)), Some(secs(4)));
        assert_eq!(r.exited(t0 + secs(12)), Some(secs(8)));
        assert_eq!(r.exited(t0 + secs(21)), None);
    }

    #[test]
    fn waits_stop_at_a_minute_and_old_exits_are_forgotten() {
        let t0 = Instant::now();
        let mut r = Restarts::default();
        let mut t = t0;
        let mut waits = Vec::new();
        for _ in 0..8 {
            r.started(t);
            t += secs(30);
            let w = r.exited(t).expect("exits are 30 s apart or more");
            waits.push(w.as_secs());
            t += w;
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
    }

    #[test]
    fn a_long_run_starts_over_and_reset_forgets() {
        let t0 = Instant::now();
        let mut r = Restarts::default();
        r.started(t0);
        assert_eq!(r.exited(t0 + secs(1)), Some(secs(1)));
        assert_eq!(r.exited(t0 + secs(2)), Some(secs(2)));
        r.started(t0 + secs(4));
        assert_eq!(r.exited(t0 + secs(400)), Some(secs(1)));
        r.reset();
        for i in 0..4 {
            assert!(r.exited(t0 + secs(500 + i)).is_some());
        }
        assert!(r.exited(t0 + secs(505)).is_none());
    }
}
