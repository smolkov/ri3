//! `login`: store a GitHub or GitLab token in the keyring and check it.

use std::io::Read;

use ri3_core::config::backup::TokenSource;

use super::backup_settings;
use crate::cli::{ForgeKind, LoginArgs};
use crate::ctx::Ctx;
use crate::error::{Result, ToolError};
use crate::forge;

/// What the token needs, named in the prompt.
pub fn scopes(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::Github => {
            "a classic token with the `repo` scope, or a fine-grained token with \
             Administration and Contents write (https://github.com/settings/tokens)"
        }
        ForgeKind::Gitlab => {
            "a personal access token with the `api` scope \
             (User settings, Access tokens)"
        }
    }
}

pub fn run(ctx: &Ctx, args: &LoginArgs) -> Result<u8> {
    let kind = args.forge;
    let settings = backup_settings(ctx)?;
    let source = match kind {
        ForgeKind::Github => settings.github.as_ref(),
        ForgeKind::Gitlab => settings.gitlab.as_ref(),
    }
    .map_or(TokenSource::Keyring, |f| f.token.clone());
    ctx.ui
        .say(format!("{} needs {}.", kind.title(), scopes(kind)));
    let token = if ctx.ui.interactive {
        ctx.ui.read_secret(&format!("{} token: ", kind.title()))?
    } else {
        let mut t = String::new();
        std::io::stdin()
            .read_to_string(&mut t)
            .map_err(|e| ToolError::new(format!("cannot read the token: {e}")))?;
        t.trim().to_owned()
    };
    if token.is_empty() {
        return Err(ToolError::new("no token given"));
    }
    let client = forge::client(&settings, kind, token.clone(), forge::TIMEOUT);
    let user = client.user()?;
    ctx.ui.say(format!("The token works for {user}."));
    match source {
        TokenSource::Keyring => {
            if ctx.ui.dry_run {
                ctx.ui.say("Would store it in the keyring.");
            } else {
                crate::keyring::set(kind.name(), &token)?;
                ctx.ui.say("Stored it in the keyring.");
            }
        }
        TokenSource::Env(var) => ctx.ui.say(format!(
            "The config takes the token from ${var}; it was not stored."
        )),
        TokenSource::File(path) => ctx.ui.say(format!(
            "The config takes the token from {path}; it was not stored. \
             Keep that file readable only by you (chmod 600)."
        )),
    }
    Ok(0)
}
