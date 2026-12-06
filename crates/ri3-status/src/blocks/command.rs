//! `command`: the first line a shell command prints.

use std::process::{Command, Stdio};

use tracing::warn;

use super::{Level, Output};

/// Exit status meaning "show as a warning".
const WARNING: i32 = 33;
/// Exit status meaning "show as critical".
const CRITICAL: i32 = 34;

pub fn show(command: &str) -> Option<Output> {
    match Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => {
            let stderr = String::from_utf8_lossy(&o.stderr);
            output(
                o.status.code(),
                &String::from_utf8_lossy(&o.stdout),
                &stderr,
                command,
            )
        }
        Err(e) => {
            warn!("block `{command}`: {e}");
            Some(error())
        }
    }
}

fn error() -> Output {
    Output {
        text: "error".into(),
        level: Level::Critical,
    }
}

/// What to show for a finished run: the first line of stdout; empty
/// hides the block. Exit 33 is a warning, 34 critical, any other
/// failure shows `error` and logs stderr.
fn output(code: Option<i32>, stdout: &str, stderr: &str, command: &str) -> Option<Output> {
    let level = match code {
        Some(0) => Level::Normal,
        Some(WARNING) => Level::Warning,
        Some(CRITICAL) => Level::Critical,
        other => {
            let how = other.map_or("a signal".to_owned(), |c| format!("status {c}"));
            warn!("block `{command}` failed with {how}: {}", stderr.trim());
            return Some(error());
        }
    };
    let text = stdout.lines().next().unwrap_or("").trim();
    (!text.is_empty()).then(|| Output {
        text: text.to_owned(),
        level,
    })
}

/// Starts `command` and forgets it; a thread reaps it.
pub fn spawn(command: &str) {
    match Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => warn!("on-click `{command}`: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_status_sets_the_level() {
        assert_eq!(
            output(Some(0), "12°C\nmore\n", "", "x"),
            Some(Output::normal("12°C"))
        );
        assert_eq!(output(Some(0), "\n", "", "x"), None);
        assert_eq!(
            output(Some(33), "low\n", "", "x").unwrap().level,
            Level::Warning
        );
        assert_eq!(
            output(Some(34), "out\n", "", "x").unwrap().level,
            Level::Critical
        );
        assert_eq!(output(Some(1), "partial", "boom", "x"), Some(error()));
        assert_eq!(output(None, "", "", "x"), Some(error()));
    }

    #[test]
    fn runs_through_the_shell() {
        assert_eq!(show("echo $((2 + 3))"), Some(Output::normal("5")));
        assert_eq!(show("echo hot; exit 34").unwrap().level, Level::Critical);
        assert_eq!(show("exit 7"), Some(error()));
    }
}
