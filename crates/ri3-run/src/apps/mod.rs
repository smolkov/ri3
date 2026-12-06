//! The installed applications: their `.desktop` files, found and read as
//! the freedesktop specs say. Read each time the runner opens; no cache.

pub mod entry;
pub mod exec;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tracing::warn;

use entry::Entry;
use exec::Fields;

/// The value of `XDG_CURRENT_DESKTOP` that `ri3` sets.
pub const DESKTOP: &str = "ri3";

/// An application the runner lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// The desktop id, without `.desktop`: `org.gnome.Calculator`.
    pub id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub keywords: Vec<String>,
    /// `Exec` in words, field codes replaced.
    pub argv: Vec<String>,
    /// `Terminal=true`: runs in `[runner] terminal`.
    pub terminal: bool,
    /// `Path`: the working directory.
    pub dir: Option<String>,
}

impl App {
    /// What a row shows after the name: `GenericName`, else `Comment`.
    pub fn description(&self) -> Option<&str> {
        self.generic_name.as_deref().or(self.comment.as_deref())
    }

    /// The program, as written in `Exec`.
    pub fn program(&self) -> &str {
        &self.argv[0]
    }

    /// The program's file name, for matching.
    pub fn program_name(&self) -> &str {
        let p = self.program();
        p.rsplit('/').next().unwrap_or(p)
    }

    /// The `sh` command line that starts it.
    pub fn command_line(&self, terminal: &str) -> String {
        exec::command_line(
            &self.argv,
            self.terminal.then_some(terminal),
            self.dir.as_deref(),
        )
    }

    /// Why it cannot start now: its program or terminal is not found.
    pub fn missing(&self, terminal: &str) -> Option<String> {
        let mut programs = vec![self.program()];
        if self.terminal {
            programs.insert(0, terminal.split_whitespace().next().unwrap_or(terminal));
        }
        programs
            .into_iter()
            .find(|p| !exec::found(p))
            .map(|p| format!("{p}: not found"))
    }
}

/// Where applications are looked for: `$XDG_DATA_HOME` (default
/// `~/.local/share`), then each `$XDG_DATA_DIRS` entry (default
/// `/usr/local/share:/usr/share`), each with `applications/`.
pub fn dirs() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let home = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|h| Path::new(&h).join(".local/share")));
    let system = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(
            system
                .split(':')
                .filter(|d| !d.is_empty())
                .map(PathBuf::from),
        )
        .map(|d| d.join("applications"))
        .collect()
}

/// The `.desktop` files under `dirs`, each with its desktop id: the path
/// below `applications/` with `/` as `-`. The first directory with an
/// id wins.
pub fn files(dirs: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let mut found = Vec::new();
        walk(dir, 0, &mut found);
        found.sort();
        for path in found {
            let Some(id) = desktop_id(dir, &path) else {
                continue;
            };
            if seen.insert(id.clone()) {
                out.push((id, path));
            }
        }
    }
    out
}

/// Symbolic links may loop; no real tree is this deep.
const MAX_DEPTH: usize = 8;

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // Follows links, as applications are often linked in.
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() && depth < MAX_DEPTH {
            walk(&path, depth + 1, out);
        } else if meta.is_file() && path.extension().is_some_and(|e| e == "desktop") {
            out.push(path);
        }
    }
}

fn desktop_id(base: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?.to_str()?;
    Some(rel.strip_suffix(".desktop")?.replace('/', "-"))
}

/// What decides which entries are left out, from the environment.
pub struct Env {
    pub locales: Vec<String>,
    /// `XDG_CURRENT_DESKTOP`, split at `:`.
    pub desktops: Vec<String>,
}

impl Env {
    pub fn current() -> Self {
        let desktops = std::env::var("XDG_CURRENT_DESKTOP")
            .ok()
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| DESKTOP.into());
        Self {
            locales: entry::locale_keys(&entry::current_locale()),
            desktops: desktops.split(':').map(str::to_owned).collect(),
        }
    }
}

/// The application of one file, or `None` when it is left out: not an
/// application, no `Name` or `Exec`, `NoDisplay`, `Hidden`, not for this
/// desktop, or its `TryExec` is not found. An `Exec` that cannot be
/// split is an error.
pub fn from_entry(id: &str, file: &Path, e: &Entry, env: &Env) -> Result<Option<App>, String> {
    if e.string("Type").as_deref() != Some("Application") || e.bool("NoDisplay") || e.bool("Hidden")
    {
        return Ok(None);
    }
    let for_us =
        |list: Option<Vec<String>>| list.map(|l| l.iter().any(|d| env.desktops.contains(d)));
    if for_us(e.list("OnlyShowIn")) == Some(false) || for_us(e.list("NotShowIn")) == Some(true) {
        return Ok(None);
    }
    if let Some(t) = e.string("TryExec")
        && !exec::found(&t)
    {
        return Ok(None);
    }
    let (Some(name), Some(exec_value)) = (e.localized("Name", &env.locales), e.string("Exec"))
    else {
        return Ok(None);
    };
    let icon = e.string("Icon");
    let argv = exec::expand(
        exec::split(&exec_value)?,
        &Fields {
            icon: icon.as_deref(),
            name: &name,
            file,
        },
    )?;
    Ok(Some(App {
        id: id.to_owned(),
        name,
        generic_name: e.localized("GenericName", &env.locales),
        comment: e.localized("Comment", &env.locales),
        keywords: e
            .localized_list("Keywords", &env.locales)
            .unwrap_or_default(),
        argv,
        terminal: e.bool("Terminal"),
        dir: e.string("Path").filter(|p| !p.is_empty()),
    }))
}

/// Every application in `dirs`. A file that cannot be read or parsed is
/// left out and logged.
pub fn load(dirs: &[PathBuf], env: &Env) -> Vec<App> {
    let mut apps = Vec::new();
    for (id, path) in files(dirs) {
        let read = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| Entry::parse(&text))
            .and_then(|e| from_entry(&id, &path, &e, env));
        match read {
            Ok(Some(app)) => apps.push(app),
            Ok(None) => {}
            Err(e) => warn!("{}: {e}", path.display()),
        }
    }
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        Env {
            locales: entry::locale_keys("de_DE.UTF-8"),
            desktops: vec!["ri3".into()],
        }
    }

    fn app(text: &str) -> Option<App> {
        let e = Entry::parse(&format!("[Desktop Entry]\nType=Application\n{text}")).unwrap();
        from_entry("x", Path::new("/a/x.desktop"), &e, &env()).unwrap()
    }

    #[test]
    fn an_application_with_its_fields() {
        let a = app(
            "Name=Files\nName[de]=Dateien\nGenericName=File Manager\nKeywords=folder;\n\
             Exec=/usr/bin/nautilus --new-window %U\nTerminal=true\nPath=/tmp\n",
        )
        .unwrap();
        assert_eq!(a.name, "Dateien");
        assert_eq!(a.description(), Some("File Manager"));
        assert_eq!(a.keywords, ["folder"]);
        assert_eq!(a.argv, ["/usr/bin/nautilus", "--new-window"]);
        assert_eq!(a.program_name(), "nautilus");
        assert_eq!(
            a.command_line("foot"),
            "cd /tmp && foot /usr/bin/nautilus --new-window"
        );
        let c = app("Name=A\nComment=Does things\nExec=a\n").unwrap();
        assert_eq!(c.description(), Some("Does things"));
    }

    #[test]
    fn entries_left_out() {
        assert!(app("Name=A\nExec=sh\n").is_some());
        for text in [
            "Exec=sh\n",
            "Name=A\n",
            "Name=A\nExec=sh\nNoDisplay=true\n",
            "Name=A\nExec=sh\nHidden=true\n",
            "Name=A\nExec=sh\nOnlyShowIn=GNOME;KDE;\n",
            "Name=A\nExec=sh\nNotShowIn=ri3;\n",
            "Name=A\nExec=sh\nTryExec=no-such-program-4b7e\n",
        ] {
            assert_eq!(app(text), None, "{text}");
        }
        assert!(app("Name=A\nExec=sh\nOnlyShowIn=GNOME;ri3;\n").is_some());
        assert!(app("Name=A\nExec=sh\nTryExec=/bin/sh\n").is_some());
        let link = Entry::parse("[Desktop Entry]\nType=Link\nName=A\nExec=sh\n").unwrap();
        assert_eq!(from_entry("x", Path::new("x"), &link, &env()), Ok(None));
        // An Exec that cannot be split is an error, logged by `load`.
        let bad = Entry::parse("[Desktop Entry]\nType=Application\nName=A\nExec=\"a\n").unwrap();
        assert!(from_entry("x", Path::new("x"), &bad, &env()).is_err());
    }

    #[test]
    fn desktop_ids_and_the_first_directory_wins() {
        let root = std::env::temp_dir().join(format!("ri3-run-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (user, system) = (root.join("user"), root.join("system"));
        let write = |dir: &Path, rel: &str, text: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let entry =
            |name: &str| format!("[Desktop Entry]\nType=Application\nName={name}\nExec=sh\n");
        write(&system, "kde/dolphin.desktop", &entry("Dolphin"));
        write(&system, "firefox.desktop", &entry("System Firefox"));
        write(&system, "gone.desktop", &entry("Gone"));
        write(&system, "broken.desktop", "not a desktop file");
        write(&system, "notes.txt", "");
        write(&user, "firefox.desktop", &entry("My Firefox"));
        // A user's Hidden entry hides the system's.
        write(
            &user,
            "gone.desktop",
            "[Desktop Entry]\nType=Application\nName=Gone\nExec=sh\nHidden=true\n",
        );
        let dirs = [user, system];
        let ids: Vec<String> = files(&dirs).into_iter().map(|(id, _)| id).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(sorted, ["broken", "firefox", "gone", "kde-dolphin"]);
        let apps = load(&dirs, &env());
        let mut names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["Dolphin", "My Firefox"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
