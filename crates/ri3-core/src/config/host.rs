//! The host file: `hosts/<hostname>.toml` next to the config, for what
//! belongs to one machine. See `spec/configuration.md`, "Host file".
//!
//! Both files are parsed into tables that keep their byte spans, the
//! host file's shifted behind the config's, as if the two were one text
//! (`config`, a newline, `host`). The tables are merged, and the
//! checks of [`Config::parse`](super::Config::parse) run on the result
//! with that joined text, so a line number past the config's last line
//! is in the host file.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::ConfigError;

/// Directory of the host files, next to the config.
pub const HOSTS_DIR: &str = "hosts";

/// This machine's host name up to the first `.`, from
/// `/proc/sys/kernel/hostname`. `None` when it cannot be read or is not
/// a [valid](valid_host_name) name.
pub fn host_name() -> Option<String> {
    read_host_name().ok().flatten()
}

/// This machine's host name: `Ok(None)` when the system has none to
/// read (not Linux), an error naming it when it is not
/// [valid](valid_host_name), for the log.
pub fn read_host_name() -> Result<Option<String>, String> {
    let Ok(text) = std::fs::read_to_string("/proc/sys/kernel/hostname") else {
        return Ok(None);
    };
    let name = short_host_name(&text);
    if valid_host_name(name) {
        Ok(Some(name.to_owned()))
    } else {
        Err(format!(
            "host name `{name}` has characters other than letters, digits, `-` and `_`; \
             no host file is read"
        ))
    }
}

/// `name` trimmed and cut at the first `.`.
pub fn short_host_name(name: &str) -> &str {
    let name = name.trim();
    name.split('.').next().unwrap_or(name)
}

/// Letters, digits, `-` and `_`, not empty.
pub fn valid_host_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The host file of `host` for the config at `config`.
pub fn host_path(config: &Path, host: &str) -> PathBuf {
    config
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(HOSTS_DIR)
        .join(format!("{host}.toml"))
}

/// The config and host file as one, for [`super::Config::parse`]'s
/// checks.
pub(super) struct Joined {
    /// `config`, a newline, `host`: what spans index into.
    pub text: String,
    /// Bytes of the config part.
    config_len: usize,
    /// Lines of the config part.
    config_lines: usize,
    host: Option<PathBuf>,
}

impl Joined {
    pub fn new(config: &str, host: Option<(&Path, &str)>) -> Self {
        let mut text = config.to_owned();
        if let Some((_, h)) = host {
            text.push('\n');
            text.push_str(h);
        }
        Self {
            text,
            config_len: config.len(),
            config_lines: config.matches('\n').count() + 1,
            host: host.map(|(p, _)| p.to_owned()),
        }
    }

    /// The merged tables, deserialized.
    pub fn raw<T: for<'de> Deserialize<'de>>(&self) -> Result<T, ConfigError> {
        let config_len = self.config_len;
        let config_text = self.text.get(..config_len).unwrap_or_default();
        let mut table = DeTable::parse(config_text).map_err(|e| self.toml_error(&e))?;
        if self.host.is_some() {
            // The host text behind spaces as long as the config and its
            // newline, so its spans land where it is in `text`.
            let host_text = self.text.get(config_len..).unwrap_or_default();
            let padded = format!("{}{host_text}", " ".repeat(config_len));
            let host = DeTable::parse(&padded).map_err(|e| self.toml_error(&e))?;
            let mut host = host.into_inner();
            host.make_owned();
            merge(table.get_mut(), host, true);
            let span = 0..self.text.len();
            return T::deserialize(toml::de::Deserializer::from(Spanned::new(
                span,
                table.into_inner(),
            )))
            .map_err(|e| self.toml_error(&e));
        }
        let span = table.span();
        T::deserialize(toml::de::Deserializer::from(Spanned::new(
            span,
            table.into_inner(),
        )))
        .map_err(|e| self.toml_error(&e))
    }

    fn toml_error(&self, e: &toml::de::Error) -> ConfigError {
        ConfigError {
            line: e.span().map(|s| super::line_of(&self.text, &s)),
            message: e.message().trim().to_owned(),
            ..Default::default()
        }
    }

    /// A line of the joined text in the file it is in.
    pub fn locate_line(&self, line: usize) -> (Option<PathBuf>, usize) {
        match &self.host {
            Some(h) if line > self.config_lines => (Some(h.clone()), line - self.config_lines),
            _ => (None, line),
        }
    }

    /// `e` with its line in the file it is in.
    pub fn locate(&self, mut e: ConfigError) -> ConfigError {
        if let (Some(line), Some(host)) = (e.line, &self.host)
            && line > self.config_lines
        {
            e.line = Some(line - self.config_lines);
            e.file = Some(host.clone());
        }
        e
    }

    /// A warning's leading `line N: ` in the file it is in.
    pub fn locate_warning(&self, w: String) -> String {
        let Some(host) = &self.host else { return w };
        let Some(rest) = w.strip_prefix("line ") else {
            return w;
        };
        let Some((n, tail)) = rest.split_once(": ") else {
            return w;
        };
        match n.parse::<usize>() {
            Ok(line) if line > self.config_lines => format!(
                "{}: line {}: {tail}",
                host.display(),
                line - self.config_lines
            ),
            _ => w,
        }
    }
}

/// Merges `from` into `into`: tables key by key, `[[startup]]` at the
/// top appended, every other value replaced.
fn merge<'i>(into: &mut DeTable<'i>, from: DeTable<'i>, top: bool) {
    for (key, value) in from {
        let Some(old) = into.get_mut(&key) else {
            into.insert(key, value);
            continue;
        };
        let append = top && key.get_ref() == "startup";
        let span = value.span();
        match (old.get_mut(), value.into_inner()) {
            (DeValue::Table(a), DeValue::Table(b)) => merge(a, b, false),
            (DeValue::Array(a), DeValue::Array(b)) if append => {
                for item in b.iter().cloned() {
                    a.push(item);
                }
            }
            (_, v) => *old = Spanned::new(span, v),
        }
    }
}
