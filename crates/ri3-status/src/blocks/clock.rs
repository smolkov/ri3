//! `clock`: local time in a strftime format.

use std::time::Duration;

use chrono::format::StrftimeItems;
use chrono::{Local, Timelike};
use tracing::warn;

use super::{Level, Output};

/// Specifiers that show seconds; with one, the clock updates every second.
const SECONDS: [&str; 6] = ["%S", "%T", "%X", "%s", "%c", "%r"];

pub fn show(format: &str) -> (Option<Output>, Duration) {
    let now = Local::now();
    let seconds = SECONDS.iter().any(|s| format.contains(s));
    let wait = until_next(now.second(), now.nanosecond(), seconds);
    let Ok(items) = StrftimeItems::new(format).parse() else {
        warn!("clock: bad format `{format}`");
        let error = Output {
            text: "bad clock format".into(),
            level: Level::Critical,
        };
        return (Some(error), Duration::from_secs(3600));
    };
    let text = now.format_with_items(items.iter()).to_string();
    (Some(Output::normal(text)), wait)
}

/// The time until the next second or the next minute starts.
fn until_next(second: u32, nanosecond: u32, every_second: bool) -> Duration {
    let into_second = Duration::from_nanos(u64::from(nanosecond.min(999_999_999)));
    let to_second = Duration::from_secs(1).saturating_sub(into_second);
    if every_second {
        to_second
    } else {
        Duration::from_secs(u64::from(59u32.saturating_sub(second.min(59)))) + to_second
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_at_the_start_of_each_minute_or_second() {
        assert_eq!(until_next(0, 0, false), Duration::from_secs(60));
        assert_eq!(
            until_next(59, 500_000_000, false),
            Duration::from_millis(500)
        );
        assert_eq!(
            until_next(30, 250_000_000, true),
            Duration::from_millis(750)
        );
        // A leap second shows as nanosecond ≥ 1e9.
        assert!(until_next(59, 1_500_000_000, false) <= Duration::from_secs(1));
    }

    #[test]
    fn formats_and_bad_formats() {
        let (out, wait) = show("%H:%M");
        assert_eq!(out.unwrap().text.len(), 5);
        assert!(wait <= Duration::from_secs(60));
        let (_, wait) = show("%H:%M:%S");
        assert!(wait <= Duration::from_secs(1));
        let (out, _) = show("%Q");
        assert_eq!(out.unwrap().level, Level::Critical);
    }
}
