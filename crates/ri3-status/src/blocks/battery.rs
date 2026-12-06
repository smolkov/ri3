//! `battery`: charge from `/sys/class/power_supply`.

use std::path::Path;
use std::time::Duration;

use super::{Level, Output};

const EVERY: Duration = Duration::from_secs(30);
const POWER_SUPPLY: &str = "/sys/class/power_supply";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Charging,
    Discharging,
    /// Full, not charging, or unknown.
    Idle,
}

pub fn show() -> (Option<Output>, Duration) {
    (text(&read(Path::new(POWER_SUPPLY))), EVERY)
}

/// Every battery's capacity (percent) and status.
fn read(dir: &Path) -> Vec<(u8, Status)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let file = |name: &str| {
            std::fs::read_to_string(p.join(name))
                .map(|s| s.trim().to_owned())
                .unwrap_or_default()
        };
        if file("type") != "Battery" {
            continue;
        }
        let Ok(capacity) = file("capacity").parse::<u8>() else {
            continue;
        };
        let status = match file("status").as_str() {
            "Charging" => Status::Charging,
            "Discharging" => Status::Discharging,
            _ => Status::Idle,
        };
        out.push((capacity.min(100), status));
    }
    out
}

/// `BAT 87%`, with `+` while charging. Warning at 20 % or less and
/// critical at 10 % or less, only while discharging. Hidden without a
/// battery.
pub fn text(batteries: &[(u8, Status)]) -> Option<Output> {
    if batteries.is_empty() {
        return None;
    }
    let count = u32::try_from(batteries.len()).unwrap_or(1);
    let sum: u32 = batteries.iter().map(|&(c, _)| u32::from(c)).sum();
    let percent = (sum + count / 2) / count;
    let charging = batteries.iter().any(|&(_, s)| s == Status::Charging);
    let discharging = !charging && batteries.iter().any(|&(_, s)| s == Status::Discharging);
    let level = match percent {
        _ if !discharging => Level::Normal,
        0..=10 => Level::Critical,
        11..=20 => Level::Warning,
        _ => Level::Normal,
    };
    let plus = if charging { "+" } else { "" };
    Some(Output {
        text: format!("BAT {percent}%{plus}"),
        level,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_levels() {
        assert_eq!(text(&[]), None);
        let one = |c, s| text(&[(c, s)]).unwrap();
        assert_eq!(one(87, Status::Discharging), Output::normal("BAT 87%"));
        assert_eq!(one(50, Status::Charging).text, "BAT 50%+");
        assert_eq!(one(20, Status::Discharging).level, Level::Warning);
        assert_eq!(one(10, Status::Discharging).level, Level::Critical);
        assert_eq!(one(5, Status::Charging).level, Level::Normal);
        assert_eq!(one(5, Status::Idle).level, Level::Normal);
        // Two batteries are averaged.
        let two = text(&[(80, Status::Discharging), (41, Status::Idle)]).unwrap();
        assert_eq!(two.text, "BAT 61%");
    }

    #[test]
    fn reads_sysfs_batteries_only() {
        let dir = std::env::temp_dir().join(format!("ri3-battery-{}", std::process::id()));
        let write = |name: &str, files: &[(&str, &str)]| {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            for (f, v) in files {
                std::fs::write(d.join(f), format!("{v}\n")).unwrap();
            }
        };
        write("AC", &[("type", "Mains"), ("online", "1")]);
        write(
            "BAT0",
            &[
                ("type", "Battery"),
                ("capacity", "42"),
                ("status", "Charging"),
            ],
        );
        assert_eq!(read(&dir), [(42, Status::Charging)]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(read(&dir).is_empty());
    }
}
