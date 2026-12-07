//! Starting an application through `ri3`, and keeping the history.

use ri3_ui::history;
use tracing::{info, warn};

use crate::apps::{App, exec};
use crate::ipc::Client;

/// The runner's history file, of desktop ids.
pub const HISTORY: &str = "runner-history";

/// Starts `app` with an `exec` command, so `ri3` starts it with the
/// session's environment and it outlives the runner. Then writes the
/// history; a history that cannot be written only gives a warning.
pub fn app(client: &mut Client, app: &App, apps: &[App], terminal: &str) -> Result<(), String> {
    if let Some(missing) = app.missing(terminal) {
        return Err(missing);
    }
    let line = app.command_line(terminal);
    info!("starting {}: {line}", app.id);
    client.command(&format!("exec {line}"))?;
    let Some(path) = history::path(HISTORY) else {
        warn!("history: neither XDG_STATE_HOME nor HOME is set");
        return Ok(());
    };
    let known = |id: &str| apps.iter().any(|a| a.id == id);
    let new = history::pushed(&history::read(&path), &app.id, known);
    if let Err(e) = history::write(&path, &new) {
        warn!("history {}: {e}", path.display());
    }
    Ok(())
}

/// Runs what was typed as a shell command, like `dmenu_run`. Not added
/// to the history.
pub fn query(client: &mut Client, query: &str) -> Result<(), String> {
    info!("running `{query}`");
    client.command(&query_command(query))
}

/// The `exec` command for a query. Quoted, so a `;` in it is `sh`'s and
/// does not end the `exec` for `ri3`.
fn query_command(query: &str) -> String {
    format!("exec sh -c {}", exec::quote(query.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ri3_core::command::{Command, parse};

    #[test]
    fn a_query_is_one_exec() {
        let c = query_command(" echo 'a'; exit ");
        assert_eq!(c, r"exec sh -c 'echo '\''a'\''; exit'");
        assert_eq!(
            parse(&c).unwrap(),
            [Command::Exec(r"sh -c 'echo '\''a'\''; exit'".into())]
        );
    }
}
