//! Which files a backup holds: the sets, the paths, what is excluded,
//! secrets, and the host files. See `spec/tool.md`, "Configuration",
//! "Secrets" and "Machines".

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ri3_core::config::Backup;
use ri3_core::config::backup::SETS;

use crate::ctx::Env;

/// A live file and its path under `files/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Under `$HOME`: `.config/ri3/config.toml`.
    pub rel: String,
    pub live: PathBuf,
}

/// A file left out, and why.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
    /// `--allow` takes it.
    pub allowable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub files: Vec<Entry>,
    pub skipped: Vec<Skipped>,
}

/// Directories never backed up, under `$HOME`.
const SECRET_DIRS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".password-store",
    ".local/share/keyrings",
    ".config/NetworkManager",
    ".local/share/NetworkManager",
];

/// The paths to back up, as written: the `ri3` set, the sets, then the
/// paths.
pub fn listed(backup: &Backup) -> Vec<String> {
    let mut out = Vec::new();
    let sets = std::iter::once("ri3").chain(backup.sets.iter().map(String::as_str));
    for name in sets {
        if let Some((_, paths)) = SETS.iter().find(|(n, _)| *n == name) {
            out.extend(paths.iter().map(|p| (*p).to_owned()));
        }
    }
    out.extend(backup.paths.iter().cloned());
    out
}

/// `~/.config/…` is `$XDG_CONFIG_HOME/…`.
pub fn live_path(env: &Env, written: &str) -> PathBuf {
    match written.strip_prefix("~/.config/") {
        Some(rest) => env.config_home.join(rest),
        None => env.expand(written),
    }
}

/// The path under `$HOME` of `live`, if it is there.
pub fn rel_of(env: &Env, live: &Path) -> Option<String> {
    let rel = live.strip_prefix(&env.home).ok()?;
    let s = rel.to_str()?;
    (!s.is_empty()).then(|| s.to_owned())
}

/// The live place of a path under `files/`.
pub fn live_of(env: &Env, rel: &str) -> PathBuf {
    env.home.join(rel)
}

/// The rel of the host files' directory: `.config/ri3/hosts/`.
pub fn hosts_rel(env: &Env) -> Option<String> {
    let dir = env
        .config_home
        .join("ri3")
        .join(ri3_core::config::host::HOSTS_DIR);
    rel_of(env, &dir).map(|d| format!("{d}/"))
}

/// A host file of another machine: never copied to its live place,
/// never removed by `backup`.
pub fn is_other_host_file(env: &Env, rel: &str) -> bool {
    let Some(dir) = hosts_rel(env) else {
        return false;
    };
    let Some(name) = rel.strip_prefix(&dir) else {
        return false;
    };
    let Some(stem) = name.strip_suffix(".toml") else {
        return false;
    };
    !stem.contains('/') && env.host.as_deref() != Some(stem)
}

/// The files to back up now.
pub fn select(env: &Env, backup: &Backup, allow: &[String]) -> Selection {
    let mut sel = Selection::default();
    let mut seen = std::collections::BTreeSet::new();
    for written in listed(backup) {
        let root = live_path(env, &written);
        let mut found = Vec::new();
        walk(&root, &mut found);
        for live in found {
            let Some(rel) = rel_of(env, &live) else {
                continue;
            };
            if !seen.insert(rel.clone()) {
                continue;
            }
            if is_other_host_file(env, &rel) {
                continue;
            }
            let tilde = format!("~/{rel}");
            if excluded(&tilde, &backup.exclude) {
                continue;
            }
            if let Some(reason) = secret_by_place(&rel) {
                sel.skipped.push(Skipped {
                    path: tilde,
                    reason,
                    allowable: false,
                });
                continue;
            }
            let size = std::fs::metadata(&live).map(|m| m.len()).unwrap_or(0);
            if size > backup.max_size {
                sel.skipped.push(Skipped {
                    path: tilde,
                    reason: format!(
                        "{} is larger than max-size {}",
                        human(size),
                        human(backup.max_size)
                    ),
                    allowable: false,
                });
                continue;
            }
            let allowed = allow
                .iter()
                .any(|a| a == &tilde || env.expand(a) == live || Path::new(a) == live.as_path());
            if !allowed
                && let Ok(text) = std::fs::read(&live)
                && let Some(line) = secret_line(&text)
            {
                sel.skipped.push(Skipped {
                    path: tilde,
                    reason: format!("line {line} looks like a key or password"),
                    allowable: true,
                });
                continue;
            }
            sel.files.push(Entry { rel, live });
        }
    }
    sel.files.sort_by(|a, b| a.rel.cmp(&b.rel));
    sel
}

/// Files under `root`, or `root` itself; no `.git` directories and no
/// links to directories.
fn walk(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(meta) = std::fs::symlink_metadata(root) else {
        return;
    };
    if meta.is_dir() {
        let Ok(rd) = std::fs::read_dir(root) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for p in entries {
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            walk(&p, out);
        }
    } else if std::fs::metadata(root).is_ok_and(|m| m.is_file()) {
        out.push(root.to_owned());
    }
}

/// Whether `tilde` (`~/…`) matches an `exclude` entry: a path, a
/// directory ending in `/`, or a `*` pattern on the path or the name.
pub fn excluded(tilde: &str, exclude: &[String]) -> bool {
    let name = tilde.rsplit('/').next().unwrap_or(tilde);
    exclude.iter().any(|e| {
        if e.ends_with('/') {
            tilde.starts_with(e.as_str())
        } else if e.contains('*') {
            glob(e, tilde) || glob(e, name)
        } else {
            e == tilde || tilde.starts_with(&format!("{e}/"))
        }
    })
}

/// `*` matches any run of characters.
pub fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return pattern == text;
    };
    if parts.len() == 1 {
        return pattern == text;
    }
    if !text.starts_with(first) || text.len() < first.len() + last.len() || !text.ends_with(last) {
        return false;
    }
    let Some(mut rest) = text.get(first.len()..text.len() - last.len()) else {
        return false;
    };
    for mid in parts.iter().skip(1).take(parts.len().saturating_sub(2)) {
        match rest.find(mid) {
            Some(i) => rest = rest.get(i + mid.len()..).unwrap_or_default(),
            None => return false,
        }
    }
    true
}

/// Why a file is a secret by where it is or its name.
pub fn secret_by_place(rel: &str) -> Option<String> {
    for d in SECRET_DIRS {
        if rel == *d || rel.starts_with(&format!("{d}/")) {
            return Some(format!("files under ~/{d}/ are never backed up"));
        }
    }
    let name = rel.rsplit('/').next().unwrap_or(rel).to_ascii_lowercase();
    let secret_name = [
        "*.pem",
        "*.key",
        "id_*",
        ".env",
        "*token*",
        "*secret*",
        "credentials*",
    ]
    .iter()
    .any(|p| glob(p, &name));
    secret_name.then(|| "its name looks like a secret".to_owned())
}

/// The 1-based line that looks like a key or password, if any.
pub fn secret_line(content: &[u8]) -> Option<usize> {
    let text = std::str::from_utf8(content).ok()?;
    for (i, line) in text.lines().enumerate() {
        if line_has_secret(line) {
            return Some(i + 1);
        }
    }
    None
}

const KEY_PREFIXES: &[&str] = &[
    "sk-",
    "ghp_",
    "gho_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "AKIA",
];

fn line_has_secret(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') || trimmed.starts_with("//") {
        return false;
    }
    let Some(sep) = line.find(['=', ':']) else {
        return false;
    };
    let (key, value) = line.split_at(sep);
    let value = value
        .get(1..)
        .unwrap_or_default()
        .trim()
        .trim_end_matches([',', ';'])
        .trim_matches(['"', '\'', '`']);
    let key = key.trim().to_ascii_lowercase();
    if KEY_PREFIXES.iter().any(|p| value.starts_with(p)) && value.len() >= 20 {
        return true;
    }
    let named = [
        "token", "password", "passwd", "secret", "api-key", "api_key", "apikey",
    ]
    .iter()
    .any(|w| key.contains(w));
    named && looks_random(value)
}

/// Long, without spaces, letters and digits mixed.
fn looks_random(v: &str) -> bool {
    v.len() >= 16
        && !v.contains(char::is_whitespace)
        && !v.starts_with('$')
        && !v.contains("${")
        && v.chars().any(|c| c.is_ascii_digit())
        && v.chars().any(|c| c.is_ascii_alphabetic())
}

/// `1.5 MiB`, `300 KiB`, `12 B`.
pub fn human(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MiB", bytes as f64 / f64::from(1u32 << 20))
    } else if bytes >= 1 << 10 {
        format!("{} KiB", bytes >> 10)
    } else {
        format!("{bytes} B")
    }
}

/// Whether the file at `p` is executable.
pub fn executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

/// Writes `data` to `to`, creating directories, with or without the
/// executable bits.
pub fn write_file(to: &Path, data: &[u8], exec: bool) -> crate::error::Result<()> {
    use crate::error::ToolError;
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| ToolError::io("create", dir, &e))?;
    }
    let tmp = to.with_file_name(format!(
        ".{}.ri3-tool.tmp",
        to.file_name().and_then(|n| n.to_str()).unwrap_or("file")
    ));
    std::fs::write(&tmp, data).map_err(|e| ToolError::io("write", &tmp, &e))?;
    let mode = if exec { 0o755 } else { 0o644 };
    let keep = std::fs::metadata(to)
        .map(|m| m.permissions().mode() & 0o777)
        .ok();
    // Keep a live file's own mode (such as 0600), only the x bits follow.
    let mode = match keep {
        Some(m) if exec => m | 0o111,
        Some(m) => m & !0o111,
        None => mode,
    };
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))
        .map_err(|e| ToolError::io("set the mode of", &tmp, &e))?;
    std::fs::rename(&tmp, to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        ToolError::io("replace", to, &e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob("*.pem", "a.pem"));
        assert!(glob("id_*", "id_ed25519"));
        assert!(glob("*token*", "gh-token.txt"));
        assert!(!glob("*.pem", "pem"));
        assert!(glob("a*b*c", "aXXbYYc"));
        assert!(!glob("a*b*c", "aXXc"));
        assert!(glob("x", "x"));
    }

    #[test]
    fn excludes() {
        let ex = vec![
            "~/.config/nvim/plugin/packer_compiled.lua".to_owned(),
            "*.log".to_owned(),
            "~/.config/foot/themes/".to_owned(),
            "~/.config/kitty".to_owned(),
        ];
        assert!(excluded("~/.config/nvim/plugin/packer_compiled.lua", &ex));
        assert!(excluded("~/.config/x/a.log", &ex));
        assert!(excluded("~/.config/foot/themes/dark", &ex));
        assert!(excluded("~/.config/kitty/kitty.conf", &ex));
        assert!(!excluded("~/.config/kittyx/a", &ex));
        assert!(!excluded("~/.config/foot/foot.ini", &ex));
    }

    #[test]
    fn secrets_by_place_and_name() {
        assert!(secret_by_place(".ssh/config").is_some());
        assert!(secret_by_place(".gnupg/x").is_some());
        assert!(secret_by_place(".password-store/a.gpg").is_some());
        assert!(secret_by_place(".local/share/keyrings/login.keyring").is_some());
        for name in [
            "a.pem",
            "b.key",
            "id_rsa",
            ".env",
            "my-token",
            "client_secret.json",
            "credentials.json",
        ] {
            assert!(
                secret_by_place(&format!(".config/x/{name}")).is_some(),
                "{name}"
            );
        }
        assert!(secret_by_place(".config/ri3/config.toml").is_none());
        assert!(secret_by_place(".config/keyboard.conf").is_none());
    }

    #[test]
    fn secrets_by_line() {
        assert_eq!(
            secret_line(b"a = 1\napi-key = \"sk-abcdefghijklmnopqrstuv\"\n"),
            Some(2)
        );
        assert_eq!(secret_line(b"token = 9f8a7b6c5d4e3f2a1b0c\n"), Some(1));
        assert_eq!(secret_line(b"password: hunter2hunter2hunter2x9\n"), Some(1));
        assert_eq!(
            secret_line(b"x = \"ghp_0123456789abcdefghijklmnop\"\n"),
            Some(1)
        );
        // Not secrets: short, words, variables, comments.
        assert_eq!(secret_line(b"password = \"\"\n"), None);
        assert_eq!(
            secret_line(b"token = $GITHUB_TOKEN_FROM_ENVIRONMENT\n"),
            None
        );
        assert_eq!(secret_line(b"# token = 9f8a7b6c5d4e3f2a1b0c\n"), None);
        assert_eq!(secret_line(b"password-store = ~/.password-store\n"), None);
        assert_eq!(secret_line(b"font = monospace 12\n"), None);
    }

    #[test]
    fn host_files() {
        let env = Env::for_test(Path::new("/home/a"), "laptop");
        assert!(is_other_host_file(&env, ".config/ri3/hosts/desktop.toml"));
        assert!(!is_other_host_file(&env, ".config/ri3/hosts/laptop.toml"));
        assert!(!is_other_host_file(&env, ".config/ri3/config.toml"));
    }
}
