//! Checking the password through PAM.
//!
//! The service is `ri3-lock` when `/etc/pam.d/ri3-lock` exists (shipped
//! as `auth include login`), else `login`. Only `pam_authenticate` and
//! `pam_acct_mgmt` run; PAM itself waits after a wrong password.

use std::ffi::{CStr, CString};
use std::path::Path;

use pam_client::{ConversationHandler, ErrorCode, Flag};
use tracing::{info, warn};
use zeroize::Zeroizing;

const SERVICE: &str = "ri3-lock";
const FALLBACK: &str = "login";

/// The PAM service to use.
pub fn service() -> &'static str {
    if Path::new("/etc/pam.d").join(SERVICE).exists() {
        SERVICE
    } else {
        FALLBACK
    }
}

/// The user running the lock screen.
pub fn user() -> Result<String, String> {
    ["USER", "LOGNAME"]
        .into_iter()
        .find_map(|v| std::env::var(v).ok().filter(|u| !u.is_empty()))
        .ok_or_else(|| "cannot tell the user: USER and LOGNAME are unset".into())
}

/// Answers PAM's prompts with the user and the password.
struct Answers {
    user: String,
    password: Zeroizing<String>,
}

impl ConversationHandler for Answers {
    fn prompt_echo_on(&mut self, _prompt: &CStr) -> Result<CString, ErrorCode> {
        CString::new(self.user.as_str()).map_err(|_| ErrorCode::CONV_ERR)
    }

    fn prompt_echo_off(&mut self, _prompt: &CStr) -> Result<CString, ErrorCode> {
        CString::new(self.password.as_str()).map_err(|_| ErrorCode::CONV_ERR)
    }

    fn text_info(&mut self, msg: &CStr) {
        info!("PAM: {}", msg.to_string_lossy());
    }

    fn error_msg(&mut self, msg: &CStr) {
        warn!("PAM: {}", msg.to_string_lossy());
    }
}

/// Whether `password` is right for `user`; the error says why not.
pub fn check(user: &str, password: Zeroizing<String>) -> Result<(), String> {
    let answers = Answers {
        user: user.to_owned(),
        password,
    };
    let mut context = pam_client::Context::new(service(), Some(user), answers)
        .map_err(|e| format!("PAM: {e}"))?;
    context
        .authenticate(Flag::NONE)
        .map_err(|e| format!("PAM: {e}"))?;
    context
        .acct_mgmt(Flag::NONE)
        .map_err(|e| format!("PAM account: {e}"))
}
