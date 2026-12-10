//! `backup add`, `backup remove`, and the packages of the backup, on a fake Debian:
//! `dpkg-query`, `apt-cache` and `apt-get` scripts on `$PATH`, and an
//! `/etc/os-release` under the test root. Commands as root are recorded.

mod common;

use common::{Home, bare};

const CONFIG: &str = ".config/ri3/config.toml";
const BACKUP: &str = ".config/ri3/backup.toml";

fn script(h: &Home, name: &str, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    let p = h.path(&format!("bin/{name}"));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Makes `h` a Debian machine with `installed` packages; apt also knows
/// `ripgrep` and `fd-find`.
fn debian(h: &Home, installed: &str) {
    h.write("root/etc/os-release", "ID=debian\nVERSION_ID=\"13\"\n");
    script(
        h,
        "dpkg-query",
        &format!(
            "#!/bin/sh\ninstalled=\" {installed} \"\nshift 3\n\
             if [ $# -eq 0 ]; then for p in $installed; do printf '%s\\tinstalled\\n' \"$p\"; done; exit 0; fi\n\
             rc=0\nfor n in \"$@\"; do case \"$installed\" in *\" $n \"*) printf '%s\\tamd64\\tinstalled\\n' \"$n\";; *) rc=1;; esac; done\n\
             exit $rc\n"
        ),
    );
    script(
        h,
        "apt-cache",
        &format!(
            "#!/bin/sh\nknown=\" {installed} ripgrep fd-find \"\n\
             case \"$known\" in *\" $2 \"*) printf '%s:\\n  Installed: (none)\\n  Candidate: 1.0\\n' \"$2\";; esac\n"
        ),
    );
    script(h, "apt-get", "#!/bin/sh\nexit 0\n");
}

#[test]
fn add_and_remove_paths_keep_the_comments() {
    let h = Home::new("add-paths", "laptop");
    h.write(
        BACKUP,
        "# My config.\n[backup]\nsets = [\"terminal\"]\n# Mine:\npaths = [\n  \"~/notes.txt\",  # notes\n]\n",
    );
    h.write("notes.txt", "n");
    h.write(".config/nvim/init.lua", "x");
    h.write(".config/nvim/lazy-lock.json", "{}");
    h.write(".config/kanshi/config", "k");
    h.write(".config/foot/foot.ini", "f");
    let out = h.ok("backup add ~/.config/nvim/ .config/kanshi/config");
    assert!(
        out.contains("Added to the backup: ~/.config/nvim/, ~/.config/kanshi/config"),
        "{out}"
    );
    assert!(
        out.contains("The next `ri3-tool backup` takes them."),
        "{out}"
    );
    assert_eq!(
        h.read(BACKUP),
        "# My config.\n[backup]\nsets = [\"terminal\"]\n# Mine:\npaths = [\n  \"~/notes.txt\",  # notes\n  \
         \"~/.config/nvim/\",\n  \"~/.config/kanshi/config\",\n]\n"
    );
    // Covered already: by a listed directory, by a set.
    let out = h.ok("backup add ~/.config/nvim/init.lua ~/.config/foot/foot.ini");
    assert!(
        out.contains("backed up already, by `~/.config/nvim/`"),
        "{out}"
    );
    assert!(out.contains("by the set `terminal`"), "{out}");
    // Remove: from paths, or into exclude when a directory or set holds it.
    let out =
        h.ok("backup remove ~/.config/nvim/lazy-lock.json ~/notes.txt ~/.config/foot/foot.ini");
    assert!(out.contains("Taken off the backup: ~/notes.txt"), "{out}");
    assert!(
        out.contains("Left out by exclude: ~/.config/nvim/lazy-lock.json, ~/.config/foot/foot.ini"),
        "{out}"
    );
    let text = h.read(BACKUP);
    assert!(!text.contains("notes"), "{text}");
    assert!(text.contains("# Mine:"), "{text}");
    assert!(
        text.contains("exclude = [\"~/.config/nvim/lazy-lock.json\", \"~/.config/foot/foot.ini\"]"),
        "{text}"
    );
    // Adding an excluded file takes it out of exclude.
    let out = h.ok("backup add ~/.config/foot/foot.ini");
    assert!(
        out.contains("Taken out of exclude: ~/.config/foot/foot.ini"),
        "{out}"
    );
    assert!(!h.read(BACKUP).contains("foot.ini"));
    // Not backed up: exit code 0.
    let out = h.ok("backup remove ~/elsewhere");
    assert!(out.contains("`~/elsewhere` is not backed up"), "{out}");
}

#[test]
fn missing_secret_and_outside_paths_are_errors_for_that_argument() {
    let h = Home::new("add-errors", "laptop");
    h.write(CONFIG, "");
    h.write(".ssh/config", "Host x");
    h.write(".config/app/api.token", "t");
    h.write(".config/kanshi/config", "k");
    let (code, out) = h.run(
        "backup add ~/.ssh/config ~/.config/app/api.token ~/missing /etc/hostname ~/.config/kanshi/config",
    );
    assert_eq!(code, Ok(1), "{out}");
    assert!(out.contains("`~/.ssh/config` is never backed up"), "{out}");
    assert!(out.contains("api.token` is never backed up"), "{out}");
    assert!(out.contains("`~/missing` does not exist"), "{out}");
    assert!(
        out.contains("/etc/hostname` is not under your home"),
        "{out}"
    );
    // The good one is still added.
    assert!(
        h.read(BACKUP).contains("~/.config/kanshi/config"),
        "{}",
        h.read(BACKUP)
    );
    // The ri3 config is always backed up.
    let (code, out) = h.run("backup remove ~/.config/ri3/config.toml");
    assert_eq!(code, Ok(1));
    assert!(out.contains("always backed up"), "{out}");
}

#[test]
fn dry_run_shows_the_kinds_and_the_diff() {
    let h = Home::new("add-dry", "laptop");
    debian(&h, "alacritty");
    h.write(CONFIG, "[keys]\nmod = \"Super\"\n");
    h.write(".config/kanshi/config", "k");
    let out = h.ok("backup add --dry-run ~/.config/kanshi/config alacritty");
    assert!(
        out.contains("alacritty: the package alacritty (debian)"),
        "{out}"
    );
    assert!(out.contains("the path ~/.config/kanshi/config"), "{out}");
    assert!(out.contains("+ debian = [\"alacritty\"]"), "{out}");
    assert_eq!(h.read(CONFIG), "[keys]\nmod = \"Super\"\n");
    assert!(!h.path(BACKUP).exists());
}

#[test]
fn packages_and_paths_in_one_call() {
    let h = Home::new("add-packages", "laptop");
    debian(&h, "alacritty");
    h.write(CONFIG, "");
    h.write(".config/kanshi/config", "k");
    // A file named like a package, here in the current directory.
    h.write("alacritty", "");
    let (code, out) =
        h.run("backup add ~/.config/kanshi/config alacritty ripgrep fd-find nosuchpkg");
    assert_eq!(code, Ok(1), "{out}");
    assert!(
        out.contains("Added packages (debian): alacritty, ripgrep, fd-find"),
        "{out}"
    );
    assert!(
        out.contains("`alacritty` is a package; for the file, write `./alacritty`"),
        "{out}"
    );
    assert!(
        out.contains("`ripgrep` is not installed on this machine"),
        "{out}"
    );
    assert!(
        out.contains("`nosuchpkg` is neither a package apt knows nor a file here"),
        "{out}"
    );
    let text = h.read(BACKUP);
    assert!(
        text.contains("[backup.packages]\ndebian = [\"alacritty\", \"ripgrep\", \"fd-find\"]"),
        "{text}"
    );
    // --package takes a name apt does not know, with a note.
    let out = h.ok("backup add --package nosuchpkg");
    assert!(out.contains("does not know `nosuchpkg`"), "{out}");
    // --path takes a package name as a file.
    let (code, out) = h.run("backup add --path ripgrep");
    assert_eq!(code, Ok(1));
    assert!(out.contains("does not exist"), "{out}");
    // remove: a listed name is a package even if apt does not know it.
    let out = h.ok("backup remove fd-find nosuchpkg");
    assert!(
        out.contains("Removed packages (debian): fd-find, nosuchpkg"),
        "{out}"
    );
    assert!(out.contains("No package is uninstalled"), "{out}");
    assert!(
        h.read(BACKUP)
            .contains("debian = [\"alacritty\", \"ripgrep\"]")
    );
    // A name not listed is no error.
    let out = h.ok("backup remove ripgrep ripgrep");
    assert!(
        out.contains("`ripgrep` is not in the package list"),
        "{out}"
    );
}

#[test]
fn other_systems_take_every_argument_as_a_path() {
    let h = Home::new("add-fedora", "laptop");
    h.write("root/etc/os-release", "ID=fedora\n");
    h.write(
        BACKUP,
        "[backup.packages]\ndebian = [\"ripgrep\"]\nfedora = [\"ripgrep\"]\n",
    );
    let (code, out) = h.run("backup add ripgrep");
    assert_eq!(code, Ok(1));
    assert!(out.contains("`ripgrep` is not a file here"), "{out}");
    let (code, _) = h.run("backup add --package ripgrep");
    let e = code.unwrap_err();
    assert!(e.contains("unsupported"), "{e}");
    h.ok("init --yes --no-system");
    let (code, out) = h.run("status");
    assert!(code.is_ok(), "{out}");
    assert!(
        out.contains("packages: only Debian is supported, skipped"),
        "{out}"
    );
    assert!(
        out.contains("`[backup.packages] fedora` is not supported yet"),
        "{out}"
    );
    let out = h.ok("restore --packages");
    assert!(out.contains("only Debian is supported"), "{out}");
}

#[test]
fn status_restore_and_doctor_name_the_missing_packages() {
    let h = Home::new("packages-status", "laptop");
    debian(&h, "alacritty");
    h.write(CONFIG, "");
    h.ok("init --yes --no-system");
    h.ok("backup add alacritty ripgrep");
    h.ok("backup add --package from-elsewhere");
    h.ok("backup");
    let manifest = h.read(".local/share/ri3/backup/ri3-backup.toml");
    assert!(
        manifest.contains("packages-system = \"debian\""),
        "{manifest}"
    );
    // status: P lines, the exit code only for files.
    let (code, out) = h.run("status");
    assert_eq!(code, Ok(0), "{out}");
    assert!(
        out.contains("P  ripgrep         listed, not installed here"),
        "{out}"
    );
    assert!(!out.contains("P  alacritty"), "{out}");
    let (_, out) = h.run("status --json");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v["packages"],
        serde_json::json!(["ripgrep", "from-elsewhere"])
    );
    // restore --packages: asks once, leaves out what apt does not know.
    let (code, out, recorded) = h.run_recorded("restore --packages", &[true]);
    assert_eq!(code, Ok(0), "{out}");
    assert!(out.contains("Install 1 package with apt? ripgrep"), "{out}");
    assert!(
        out.contains("not in this machine's apt sources, left out: from-elsewhere"),
        "{out}"
    );
    assert_eq!(recorded, ["sudo apt-get install -- ripgrep"]);
    // Without a yes nothing runs.
    let (_, out, recorded) = h.run_recorded("restore --packages", &[false]);
    assert!(recorded.is_empty(), "{recorded:?}");
    assert!(out.contains("Installed nothing"), "{out}");
    // doctor: warn, and --fix installs.
    let (code, out) = h.run("doctor packages");
    assert_eq!(code, Ok(0), "{out}");
    assert!(out.contains("warn packages"), "{out}");
    assert!(out.contains("ripgrep, from-elsewhere"), "{out}");
    let (_, out, recorded) = h.run_recorded("doctor --fix packages", &[true]);
    assert_eq!(recorded, ["sudo apt-get install -- ripgrep"], "{out}");
}

#[test]
fn setup_installs_the_listed_packages_and_sync_names_new_ones() {
    let a = Home::new("packages-setup", "a");
    debian(&a, "alacritty ripgrep");
    let remote = bare(&a).display().to_string();
    a.write(CONFIG, "");
    a.ok("init --yes --no-system");
    a.ok(&format!("remote set {remote}"));
    a.ok("backup add alacritty ripgrep --now");
    let b = a.sibling("b", "b");
    debian(&b, "alacritty");
    let (code, out, recorded) = b.run_recorded(&format!("setup --yes --no-system {remote}"), &[]);
    assert!(code.is_ok(), "{code:?}\n{out}");
    assert!(out.contains("Install 1 package with apt? ripgrep"), "{out}");
    assert!(
        recorded.contains(&"sudo apt-get install -- ripgrep".to_owned()),
        "{recorded:?}"
    );
    // A package added on a: b's sync names it and installs nothing.
    a.ok("backup add fd-find");
    a.ok("sync");
    let (code, out, recorded) = b.run_recorded("sync", &[]);
    assert!(code.is_ok(), "{out}");
    assert!(
        out.contains("The config lists packages not installed here: fd-find"),
        "{out}"
    );
    assert!(recorded.is_empty(), "{recorded:?}");
}

#[test]
fn completion_of_add_and_remove() {
    let h = Home::new("packages-complete", "laptop");
    debian(&h, "alacritty foot");
    h.write(BACKUP, "[backup]\npaths = [\"~/.config/kanshi/config\"]\n\n[backup.packages]\ndebian = [\"ripgrep\"]\n");
    h.write(".config/kanshi/config", "k");
    h.write("alpha.txt", "");
    let env = h.env();
    let values = |c: Vec<clap_complete::engine::CompletionCandidate>| -> Vec<String> {
        c.iter()
            .map(|c| c.get_value().to_string_lossy().into_owned())
            .collect()
    };
    let add = values(ri3_tool::complete::add_item_in(&env, "al"));
    assert_eq!(add, ["alpha.txt", "alacritty"]);
    let add = values(ri3_tool::complete::add_item_in(&env, "~/.config/k"));
    assert_eq!(add, ["~/.config/kanshi/"]);
    let rm = values(ri3_tool::complete::remove_item_in(&env, ""));
    assert!(rm.contains(&"ripgrep".to_owned()), "{rm:?}");
    assert!(rm.contains(&"~/.config/kanshi/config".to_owned()), "{rm:?}");
    // Backed-up files one directory level at a time.
    h.write(".config/ri3/themes/dark.toml", "");
    h.ok("init --yes --no-system");
    let rm = values(ri3_tool::complete::remove_item_in(&env, "~/.config/r"));
    assert_eq!(rm, ["~/.config/ri3/"]);
    let rm = values(ri3_tool::complete::remove_item_in(&env, "~/.config/ri3/"));
    assert!(rm.contains(&"~/.config/ri3/themes/".to_owned()), "{rm:?}");
    assert!(
        rm.contains(&"~/.config/ri3/config.toml".to_owned()),
        "{rm:?}"
    );
    assert!(!rm.iter().any(|v| v.ends_with("dark.toml")), "{rm:?}");
    // Live paths for words that start with `.`.
    let rm = values(ri3_tool::complete::remove_item_in(&env, ".config/ka"));
    assert_eq!(rm, [".config/kanshi/"]);
}

#[test]
fn next_level_cuts_after_the_next_slash() {
    let all = ["~/a/b/c", "~/a/b/d", "~/a/e", "~/f"].map(String::from);
    let n = |p: &str| ri3_tool::complete::next_level(p, all.iter().cloned());
    assert_eq!(n("~/"), ["~/a/", "~/f"]);
    assert_eq!(n("~/a/"), ["~/a/b/", "~/a/e"]);
    assert_eq!(n("~/a/b/c"), ["~/a/b/c"]);
}

#[test]
fn backup_list_shows_the_packages() {
    let h = Home::new("packages-list", "laptop");
    debian(&h, "alacritty");
    h.write(
        BACKUP,
        "[backup.packages]\ndebian = [\"ripgrep\", \"alacritty\"]\n",
    );
    // No repository: only the files need one.
    assert!(h.run("backup list").0.is_err());
    assert!(h.run("backup list --files").0.is_err());
    let list = "P  ripgrep    not installed here\n   alacritty\n";
    assert_eq!(h.ok("backup list --packages"), list);
    assert_eq!(
        h.ok_tty("backup list --packages"),
        format!("Packages (2)\n{list}")
    );
    let v: serde_json::Value =
        serde_json::from_str(&h.ok("backup list --packages --json")).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"packages": [
            {"name": "ripgrep", "system": "debian", "installed": false},
            {"name": "alacritty", "system": "debian", "installed": true},
        ]})
    );
    // Off Debian: no state.
    h.write("root/etc/os-release", "ID=fedora\n");
    assert_eq!(
        h.ok_tty("backup list --packages"),
        "Packages (2)\n   ripgrep\n   alacritty\npackages: only Debian is supported, skipped\n"
    );
    assert_eq!(h.ok("backup list --packages"), "   ripgrep\n   alacritty\n");
    let v: serde_json::Value =
        serde_json::from_str(&h.ok("backup list --packages --json")).unwrap();
    assert!(v["packages"][0]["installed"].is_null(), "{v}");
    // None listed.
    h.write(BACKUP, "");
    assert_eq!(h.ok_tty("backup list --packages"), "Packages (0)\n");
    // The usual error for an invalid file.
    h.write(BACKUP, "[backup]\nnope = 1\n");
    assert!(h.run("backup list --packages").0.is_err());
}
