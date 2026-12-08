//! GitHub (REST v3) and GitLab (REST v4): check a token, create a
//! private repository, list the user's repositories. Pushing and pulling
//! is plain git. See `spec/tool.md`, "remote and login".

use std::sync::Arc;
use std::time::Duration;

use ri3_core::config::Backup;
use ri3_core::config::backup::TokenSource;
use serde_json::Value;

use crate::cli::ForgeKind;
use crate::ctx::Env;
use crate::error::{Result, ToolError};

/// The API calls `ri3-tool` makes.
pub trait Forge {
    /// The user the token belongs to.
    fn user(&self) -> Result<String>;
    /// Creates a repository under the user; its git URLs.
    fn create_repo(&self, name: &str, private: bool) -> Result<Created>;
    /// `owner/name` of the user's repositories.
    fn list_repos(&self) -> Result<Vec<String>>;
}

/// A repository just created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Created {
    pub full_name: String,
    pub ssh_url: String,
    pub https_url: String,
}

/// The default time limit of an API call.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// The token of `kind` from where `[backup.<kind>] token` says.
pub fn token(env: &Env, settings: &Backup, kind: ForgeKind) -> Result<Option<String>> {
    let source = match kind {
        ForgeKind::Github => settings.github.as_ref(),
        ForgeKind::Gitlab => settings.gitlab.as_ref(),
    }
    .map_or(TokenSource::Keyring, |f| f.token.clone());
    match source {
        TokenSource::Keyring => crate::keyring::get(kind.name()),
        TokenSource::Env(var) => Ok(std::env::var(&var).ok().filter(|t| !t.trim().is_empty())),
        TokenSource::File(path) => {
            let p = env.expand(&path);
            match std::fs::read_to_string(&p) {
                Ok(t) => Ok(Some(t.trim().to_owned()).filter(|t| !t.is_empty())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(ToolError::io("read the token file", &p, &e)),
            }
        }
    }
}

/// The GitLab server: `[backup.gitlab] url`, else gitlab.com.
pub fn gitlab_url(settings: &Backup) -> String {
    settings
        .gitlab
        .as_ref()
        .and_then(|g| g.url.clone())
        .unwrap_or_else(|| "https://gitlab.com".into())
        .trim_end_matches('/')
        .to_owned()
}

/// A client for `kind` with `token`.
pub fn client(
    settings: &Backup,
    kind: ForgeKind,
    token: String,
    timeout: Duration,
) -> Box<dyn Forge> {
    match kind {
        ForgeKind::Github => Box::new(GitHub {
            api: "https://api.github.com".into(),
            http: Http::new(token, timeout),
        }),
        ForgeKind::Gitlab => Box::new(GitLab {
            api: format!("{}/api/v4", gitlab_url(settings)),
            http: Http::new(token, timeout),
        }),
    }
}

/// A client when a token is stored; quietly `None` otherwise.
pub fn stored(
    env: &Env,
    settings: &Backup,
    kind: ForgeKind,
    timeout: Duration,
) -> Option<Box<dyn Forge>> {
    let t = token(env, settings, kind).ok().flatten()?;
    Some(client(settings, kind, t, timeout))
}

struct Http {
    agent: ureq::Agent,
    token: String,
}

impl Http {
    fn new(token: String, timeout: Duration) -> Self {
        // ring, not aws-lc-rs: no C library to build. Its provider lacks
        // post-quantum key exchange, which a token check can do without.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::WebPki)
            .unversioned_rustls_crypto_provider(Arc::new(provider))
            .build();
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .user_agent(concat!("ri3-tool/", env!("CARGO_PKG_VERSION")))
            .tls_config(tls)
            .build()
            .new_agent();
        Self { agent, token }
    }

    fn send(&self, method: &str, url: &str, body: Option<&Value>, site: &str) -> Result<Value> {
        let auth = format!("Bearer {}", self.token);
        let result = match (method, body) {
            ("POST", Some(b)) => self
                .agent
                .post(url)
                .header("Authorization", &auth)
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .send(b.to_string().as_bytes()),
            _ => self
                .agent
                .get(url)
                .header("Authorization", &auth)
                .header("Accept", "application/json")
                .call(),
        };
        let mut resp = result.map_err(|e| {
            ToolError::new(format!("cannot reach {site}: {e}"))
                .hint("check the network, then run the command again")
        })?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        let json: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        match status {
            200..=299 => Ok(json),
            401 => Err(
                ToolError::new(format!("{site} refused the token")).hint(format!(
                    "it is wrong or expired: `ri3-tool login {}`",
                    site.to_lowercase()
                )),
            ),
            403 | 429 if text.contains("rate limit") => {
                Err(ToolError::new(format!("{site}'s rate limit is reached"))
                    .hint("wait a while, then run the command again"))
            }
            403 => Err(
                ToolError::new(format!("{site} does not allow this with the token"))
                    .hint("the token needs more rights; see `ri3-tool login --help`"),
            ),
            _ => Err(ToolError::new(format!(
                "{site} answered {status}: {}",
                api_message(&json).unwrap_or_else(|| text.chars().take(200).collect())
            ))),
        }
    }
}

fn api_message(v: &Value) -> Option<String> {
    let m = v.get("message")?;
    Some(match m {
        Value::String(s) => {
            let errors: Vec<String> = v
                .get("errors")
                .and_then(|e| e.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|e| {
                            e.get("message").and_then(|m| m.as_str()).map(str::to_owned)
                        })
                        .collect()
                })
                .unwrap_or_default();
            if errors.is_empty() {
                s.clone()
            } else {
                format!("{s}: {}", errors.join("; "))
            }
        }
        other => other.to_string(),
    })
}

fn field(v: &Value, key: &str) -> Result<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(str::to_owned)
        .ok_or_else(|| ToolError::new(format!("the API reply has no `{key}`")))
}

struct GitHub {
    api: String,
    http: Http,
}

impl Forge for GitHub {
    fn user(&self) -> Result<String> {
        let v = self
            .http
            .send("GET", &format!("{}/user", self.api), None, "GitHub")?;
        field(&v, "login")
    }

    fn create_repo(&self, name: &str, private: bool) -> Result<Created> {
        let body = serde_json::json!({
            "name": name,
            "private": private,
            "auto_init": false,
            "description": "Desktop config, backed up by ri3-tool",
        });
        let v = self
            .http
            .send("POST", &format!("{}/user/repos", self.api), Some(&body), "GitHub")
            .map_err(|e| {
                if e.message.contains("422") {
                    ToolError::new(format!("GitHub: a repository named `{name}` exists"))
                        .hint(format!(
                            "pick another name, or use it: `ri3-tool remote set git@github.com:<you>/{name}.git`"
                        ))
                } else {
                    e
                }
            })?;
        Ok(Created {
            full_name: field(&v, "full_name")?,
            ssh_url: field(&v, "ssh_url")?,
            https_url: field(&v, "clone_url")?,
        })
    }

    fn list_repos(&self) -> Result<Vec<String>> {
        let v = self.http.send(
            "GET",
            &format!("{}/user/repos?per_page=100&sort=updated", self.api),
            None,
            "GitHub",
        )?;
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| {
                        r.get("full_name")
                            .and_then(|n| n.as_str())
                            .map(str::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default())
    }
}

struct GitLab {
    api: String,
    http: Http,
}

impl Forge for GitLab {
    fn user(&self) -> Result<String> {
        let v = self
            .http
            .send("GET", &format!("{}/user", self.api), None, "GitLab")?;
        field(&v, "username")
    }

    fn create_repo(&self, name: &str, private: bool) -> Result<Created> {
        let body = serde_json::json!({
            "name": name,
            "path": name,
            "visibility": if private { "private" } else { "public" },
            "initialize_with_readme": false,
            "description": "Desktop config, backed up by ri3-tool",
        });
        let v = self
            .http
            .send(
                "POST",
                &format!("{}/projects", self.api),
                Some(&body),
                "GitLab",
            )
            .map_err(|e| {
                if e.message.contains("has already been taken") {
                    ToolError::new(format!("GitLab: a project named `{name}` exists"))
                        .hint("pick another name, or use it with `ri3-tool remote set <url>`")
                } else {
                    e
                }
            })?;
        Ok(Created {
            full_name: field(&v, "path_with_namespace")?,
            ssh_url: field(&v, "ssh_url_to_repo")?,
            https_url: field(&v, "http_url_to_repo")?,
        })
    }

    fn list_repos(&self) -> Result<Vec<String>> {
        let v = self.http.send(
            "GET",
            &format!(
                "{}/projects?membership=true&per_page=100&order_by=last_activity_at",
                self.api
            ),
            None,
            "GitLab",
        )?;
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| {
                        r.get("path_with_namespace")
                            .and_then(|n| n.as_str())
                            .map(str::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default())
    }
}

/// Whether the user has an SSH key: one loaded in the agent, or a
/// private key in `~/.ssh/`.
pub fn has_ssh_key(env: &Env) -> bool {
    if std::env::var_os("SSH_AUTH_SOCK").is_some() {
        let mut c = std::process::Command::new("ssh-add");
        c.arg("-l");
        if crate::proc::run(&mut c, None, Duration::from_secs(3)).is_ok_and(|o| o.ok()) {
            return true;
        }
    }
    [
        "id_ed25519",
        "id_ecdsa",
        "id_rsa",
        "id_ed25519_sk",
        "id_ecdsa_sk",
    ]
    .iter()
    .any(|k| env.home.join(".ssh").join(k).exists())
}

/// The git URL of `github:<user>/<repo>` and `gitlab:<user>/<repo>`;
/// other text is a URL already.
pub fn expand_remote(env: &Env, settings: &Backup, remote: &str) -> String {
    let ssh = has_ssh_key(env);
    let expand = |host: &str, https_base: &str, path: &str| {
        let path = path.trim_end_matches(".git");
        if ssh {
            format!("git@{host}:{path}.git")
        } else {
            format!("{https_base}/{path}.git")
        }
    };
    if let Some(path) = remote.strip_prefix("github:") {
        expand("github.com", "https://github.com", path)
    } else if let Some(path) = remote.strip_prefix("gitlab:") {
        let base = gitlab_url(settings);
        let host = base
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .to_owned();
        expand(&host, &base, path)
    } else {
        remote.to_owned()
    }
}

#[cfg(test)]
pub mod fake {
    //! A forge in memory, for tests.
    use std::cell::RefCell;

    use super::{Created, Forge};
    use crate::error::{Result, ToolError};

    #[derive(Default)]
    pub struct Fake {
        pub user: String,
        pub repos: RefCell<Vec<String>>,
        pub bad_token: bool,
    }

    impl Forge for Fake {
        fn user(&self) -> Result<String> {
            if self.bad_token {
                return Err(ToolError::new("GitHub refused the token"));
            }
            Ok(self.user.clone())
        }

        fn create_repo(&self, name: &str, _private: bool) -> Result<Created> {
            let full = format!("{}/{name}", self.user);
            if self.repos.borrow().contains(&full) {
                return Err(ToolError::new(format!(
                    "a repository named `{name}` exists"
                )));
            }
            self.repos.borrow_mut().push(full.clone());
            Ok(Created {
                ssh_url: format!("git@example.org:{full}.git"),
                https_url: format!("https://example.org/{full}.git"),
                full_name: full,
            })
        }

        fn list_repos(&self) -> Result<Vec<String>> {
            Ok(self.repos.borrow().clone())
        }
    }
}
