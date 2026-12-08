//! `[backup]`: what `ri3-tool` backs up and where. `ri3` checks it but
//! does not use it. See `spec/tool.md`, "Configuration".

use std::ops::Range;

use serde::Deserialize;
use toml::Spanned;

use super::ConfigError;

/// The built-in sets and their paths under `$HOME`. A directory ends in
/// `/`.
pub const SETS: &[(&str, &[&str])] = &[
    ("ri3", &["~/.config/ri3/"]),
    (
        "terminal",
        &[
            "~/.config/foot/",
            "~/.config/alacritty/",
            "~/.config/kitty/",
            "~/.config/wezterm/",
            "~/.wezterm.lua",
        ],
    ),
    ("shell", &["~/.bashrc", "~/.zshrc", "~/.config/fish/"]),
    (
        "gtk",
        &[
            "~/.config/gtk-3.0/settings.ini",
            "~/.config/gtk-4.0/settings.ini",
        ],
    ),
    (
        "wm",
        &[
            "~/.config/i3/",
            "~/.config/sway/",
            "~/.config/hypr/",
            "~/.config/waybar/",
        ],
    ),
    ("autostart", &["~/.config/autostart/"]),
];

/// The default `max-size`: 1 MiB.
pub const DEFAULT_MAX_SIZE: u64 = 1 << 20;

/// `[backup]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    /// The repository; `None` is `$XDG_DATA_HOME/ri3/backup`.
    pub repository: Option<String>,
    pub remote: Option<String>,
    /// Push after every backup when a remote is set.
    pub push: bool,
    /// Sets besides `ri3`, which is always on.
    pub sets: Vec<String>,
    /// More paths under `$HOME`, as written (`~/…`).
    pub paths: Vec<String>,
    /// Paths and `*` patterns.
    pub exclude: Vec<String>,
    /// Bytes; a larger file is skipped.
    pub max_size: u64,
    pub github: Option<Forge>,
    pub gitlab: Option<Forge>,
}

impl Default for Backup {
    fn default() -> Self {
        Self {
            repository: None,
            remote: None,
            push: true,
            sets: Vec::new(),
            paths: Vec::new(),
            exclude: Vec::new(),
            max_size: DEFAULT_MAX_SIZE,
            github: None,
            gitlab: None,
        }
    }
}

/// `[backup.github]` or `[backup.gitlab]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forge {
    pub token: TokenSource,
    /// GitLab only: a self-hosted server.
    pub url: Option<String>,
}

/// Where a forge token is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenSource {
    Keyring,
    Env(String),
    File(String),
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct RawBackup {
    repository: Option<Spanned<String>>,
    remote: Option<Spanned<String>>,
    push: Option<bool>,
    sets: Option<Vec<Spanned<String>>>,
    paths: Option<Vec<Spanned<String>>>,
    exclude: Option<Vec<Spanned<String>>>,
    max_size: Option<Spanned<toml::Value>>,
    github: Option<RawForge>,
    gitlab: Option<RawForge>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct RawForge {
    token: Option<Spanned<String>>,
    url: Option<Spanned<String>>,
}

impl RawBackup {
    pub(super) fn build(
        self,
        at: impl Fn(Range<usize>, String) -> ConfigError,
    ) -> Result<Backup, ConfigError> {
        let d = Backup::default();
        let mut sets = Vec::new();
        for s in self.sets.unwrap_or_default() {
            let name = s.get_ref();
            if !SETS.iter().any(|(n, _)| n == name) {
                let names: Vec<&str> = SETS.iter().map(|(n, _)| *n).collect();
                return Err(at(
                    s.span(),
                    format!("unknown set `{name}`; the sets are {}", names.join(", ")),
                ));
            }
            if name != "ri3" && !sets.contains(name) {
                sets.push(name.clone());
            }
        }
        let mut paths = Vec::new();
        for p in self.paths.unwrap_or_default() {
            check_home_path(p.get_ref()).map_err(|m| at(p.span(), m))?;
            paths.push(p.into_inner());
        }
        let mut exclude = Vec::new();
        for p in self.exclude.unwrap_or_default() {
            if p.get_ref().trim().is_empty() {
                return Err(at(p.span(), "an `exclude` entry must not be empty".into()));
            }
            exclude.push(p.into_inner());
        }
        let max_size = match self.max_size {
            None => d.max_size,
            Some(v) => parse_size(v.get_ref()).map_err(|m| at(v.span(), m))?,
        };
        let nonempty = |v: Option<Spanned<String>>, key: &str| match v {
            Some(s) if s.get_ref().trim().is_empty() => {
                Err(at(s.span(), format!("backup {key} must not be empty")))
            }
            other => Ok(other.map(Spanned::into_inner)),
        };
        Ok(Backup {
            repository: nonempty(self.repository, "repository")?,
            remote: nonempty(self.remote, "remote")?,
            push: self.push.unwrap_or(d.push),
            sets,
            paths,
            exclude,
            max_size,
            github: self.github.map(|f| f.build(&at)).transpose()?,
            gitlab: self.gitlab.map(|f| f.build(&at)).transpose()?,
        })
    }
}

impl RawForge {
    fn build(
        self,
        at: &impl Fn(Range<usize>, String) -> ConfigError,
    ) -> Result<Forge, ConfigError> {
        let token = match self.token {
            None => TokenSource::Keyring,
            Some(t) => parse_token(t.get_ref()).map_err(|m| at(t.span(), m))?,
        };
        let url = match self.url {
            Some(u) if !u.get_ref().starts_with("https://") => {
                return Err(at(
                    u.span(),
                    "the forge `url` must start with https://".into(),
                ));
            }
            u => u.map(Spanned::into_inner),
        };
        Ok(Forge { token, url })
    }
}

fn parse_token(text: &str) -> Result<TokenSource, String> {
    let text = text.trim();
    if text == "keyring" {
        Ok(TokenSource::Keyring)
    } else if let Some(name) = text.strip_prefix("env:") {
        if name.is_empty() {
            Err("`env:` needs a variable name, such as env:GITHUB_TOKEN".into())
        } else {
            Ok(TokenSource::Env(name.to_owned()))
        }
    } else if text.starts_with('/') || text.starts_with("~/") {
        Ok(TokenSource::File(text.to_owned()))
    } else {
        Err(format!(
            "token `{text}`: use \"keyring\", \"env:<VARIABLE>\" or the path of a file; \
             never the token itself"
        ))
    }
}

/// Only the `[backup]` section of a config `text`, so `ri3-tool` can
/// work with a config that has an error elsewhere.
pub fn parse_section(text: &str) -> Result<Backup, ConfigError> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Only {
        backup: RawBackup,
    }
    let at = |span: Range<usize>, message: String| ConfigError {
        line: Some(super::line_of(text, &span)),
        message,
        ..Default::default()
    };
    let only: Only = toml::from_str(text).map_err(|e| ConfigError {
        line: e.span().map(|s| super::line_of(text, &s)),
        message: e.message().trim().to_owned(),
        ..Default::default()
    })?;
    only.backup.build(at)
}

/// A path must be under `$HOME`: `~/…`, or absolute below `$HOME`.
pub fn check_home_path(path: &str) -> Result<(), String> {
    if path.split('/').any(|c| c == "..") {
        return Err(format!("path `{path}` must not contain `..`"));
    }
    if let Some(rest) = path.strip_prefix("~/") {
        if rest.is_empty() {
            return Err("the whole home directory cannot be backed up".into());
        }
        return Ok(());
    }
    let home = std::env::var("HOME").unwrap_or_default();
    if !home.is_empty()
        && let Some(rest) = path.strip_prefix(&home)
        && rest.starts_with('/')
        && rest.len() > 1
    {
        return Ok(());
    }
    Err(format!("path `{path}` must be under $HOME, written as ~/…"))
}

/// `"1MiB"`, `"500KiB"`, `"2MB"`, `"300k"` or a number of bytes.
pub fn parse_size(v: &toml::Value) -> Result<u64, String> {
    let bad = || format!("max-size `{v}`: use a size such as \"1MiB\" or \"500KiB\"");
    if let Some(n) = v.as_integer() {
        return u64::try_from(n).map_err(|_| bad());
    }
    let text = v.as_str().ok_or_else(bad)?.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (num, unit) = text.split_at(split);
    let n: u64 = num.parse().map_err(|_| bad())?;
    let mult: u64 = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" => 1000,
        "kib" => 1 << 10,
        "m" | "mb" => 1_000_000,
        "mib" => 1 << 20,
        "g" | "gb" => 1_000_000_000,
        "gib" => 1 << 30,
        _ => return Err(bad()),
    };
    n.checked_mul(mult).ok_or_else(bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn defaults_and_values() {
        assert_eq!(Config::default().backup, Backup::default());
        let c = Config::parse(
            "[backup]\nremote = \"git@github.com:a/b.git\"\npush = false\n\
             sets = [\"terminal\", \"ri3\"]\npaths = [\"~/.config/nvim/\"]\n\
             exclude = [\"*.log\"]\nmax-size = \"2MiB\"\n\
             [backup.gitlab]\ntoken = \"env:GL\"\nurl = \"https://gl.example.org\"\n",
        )
        .unwrap();
        let b = c.backup;
        assert_eq!(b.remote.as_deref(), Some("git@github.com:a/b.git"));
        assert!(!b.push);
        assert_eq!(b.sets, ["terminal"]);
        assert_eq!(b.paths, ["~/.config/nvim/"]);
        assert_eq!(b.max_size, 2 << 20);
        let gl = b.gitlab.unwrap();
        assert_eq!(gl.token, TokenSource::Env("GL".into()));
        assert!(b.github.is_none());
    }

    #[test]
    fn errors_have_their_line() {
        let err = |t: &str| Config::parse(t).unwrap_err();
        assert_eq!(err("[backup]\nsets = [\"x\"]\n").line, Some(2));
        let e = err("[backup]\n\npaths = [\"/etc/passwd\"]\n");
        assert_eq!(e.line, Some(3));
        assert!(e.message.contains("under $HOME"), "{e}");
        assert!(
            err("[backup]\npaths = [\"~/../x\"]\n")
                .message
                .contains("..")
        );
        assert_eq!(err("[backup]\nmax-size = \"lots\"\n").line, Some(2));
        assert_eq!(err("[backup.github]\ntoken = \"ghp_abc\"\n").line, Some(2));
        assert!(err("[backup]\nfoo = 1\n").message.contains("unknown field"));
    }

    #[test]
    fn the_section_alone() {
        let b = parse_section("[keys]\nmod = \"Nope\"\n[backup]\npush = false\n").unwrap();
        assert!(!b.push);
        assert_eq!(parse_section("").unwrap(), Backup::default());
    }

    #[test]
    fn sizes() {
        let s = |t: &str| parse_size(&toml::Value::String(t.into()));
        assert_eq!(s("1MiB"), Ok(1 << 20));
        assert_eq!(s("500KiB"), Ok(500 << 10));
        assert_eq!(s("3 kb"), Ok(3000));
        assert_eq!(parse_size(&toml::Value::Integer(10)), Ok(10));
        assert!(parse_size(&toml::Value::Integer(-1)).is_err());
        assert!(s("1TiB").is_err());
    }
}
