//! Two machines on one remote: `remote set`, `setup`, `sync`.

mod common;

use common::{Home, bare};

const CONFIG: &str = ".config/ri3/config.toml";
const BACKUP: &str = ".config/ri3/backup.toml";

/// Machine `a` with a remote, machine `b` set up from it.
fn two(name: &str) -> (Home, Home, String) {
    let a = Home::new(name, "a");
    let remote = bare(&a).display().to_string();
    a.write(
        ".config/ri3/hosts/a.toml",
        "[output.\"eDP-1\"]\nscale = 2.0\n",
    );
    a.ok("init --yes --no-system");
    let out = a.ok(&format!("remote set {remote}"));
    assert!(out.contains("Pushed the backups"), "{out}");
    assert!(a.read(BACKUP).contains(&format!("remote = \"{remote}\"")));
    assert!(!a.read(CONFIG).contains("[backup"));
    let b = a.sibling("b", "b");
    let out = b.ok(&format!("setup --yes --no-system {remote}"));
    assert!(out.contains("Cloned"), "{out}");
    (a, b, remote)
}

#[test]
fn setup_restores_and_writes_this_machine_s_host_file() {
    let (a, b, remote) = two("setup");
    assert_eq!(b.read(CONFIG), a.read(CONFIG));
    assert_eq!(b.read(BACKUP), a.read(BACKUP));
    assert!(b.read(BACKUP).contains(&remote));
    // a's host file stays a's.
    assert!(!b.path(".config/ri3/hosts/a.toml").exists());
    assert!(b.path(".config/ri3/hosts/b.toml").exists());
    assert!(
        b.path(".config/xdg-desktop-portal/ri3-portals.conf")
            .exists()
    );
    // setup again: the same remote pulls.
    b.ok(&format!("setup --yes --no-system {remote}"));
    // Another remote is an error.
    let (r, _) = b.run("setup --yes --no-system /elsewhere.git");
    assert!(r.is_err());
}

#[test]
fn changes_of_both_machines_meet() {
    let (a, b, _) = two("meet");
    a.write(CONFIG, &format!("{}\n# from a\n", a.read(CONFIG)));
    let out = a.ok("sync");
    assert!(out.contains("Nothing came in"), "{out}");
    b.write(
        ".config/ri3/themes/dusk.toml",
        "[theme.palette]\naccent = \"#112233\"\n",
    );
    let out = b.ok("sync");
    assert!(out.contains("1 file(s) from a: config"), "{out}");
    assert!(b.read(CONFIG).contains("# from a"));
    let out = a.ok("sync");
    assert!(out.contains("from b: themes/dusk.toml"), "{out}");
    assert!(a.path(".config/ri3/themes/dusk.toml").exists());
    // Host files stay with their machine, in the repository both.
    assert!(!a.path(".config/ri3/hosts/b.toml").exists());
    assert!(!b.path(".config/ri3/hosts/a.toml").exists());
    let files = a.git(&["ls-files"]);
    assert!(
        files.contains("hosts/a.toml") && files.contains("hosts/b.toml"),
        "{files}"
    );
    // A file removed on one machine goes on the other.
    std::fs::remove_file(b.path(".config/ri3/themes/dusk.toml")).unwrap();
    b.ok("sync");
    a.ok("sync");
    assert!(!a.path(".config/ri3/themes/dusk.toml").exists());
}

#[test]
fn conflicts_ours_and_theirs() {
    let (a, b, _) = two("conflicts");
    let base = a.read(CONFIG);
    a.write(CONFIG, &format!("{base}\n# a was here\n"));
    a.ok("sync");
    b.write(CONFIG, &format!("{base}\n# b was here\n"));
    let (r, out) = b.run("sync");
    let e = r.unwrap_err();
    assert!(e.contains("changed here and on another machine"), "{e}");
    assert!(out.contains("~/.config/ri3/config.toml"), "{out}");
    // Nothing changed: the live file is b's, the repository as after its backup.
    assert!(b.read(CONFIG).contains("# b was here"));
    assert!(!b.path(".local/share/ri3/backup/.git/rebase-merge").exists());
    // b's version wins.
    b.ok("sync --ours");
    assert!(b.read(CONFIG).contains("# b was here"));
    a.ok("sync");
    assert!(a.read(CONFIG).contains("# b was here"));
    assert!(!a.read(CONFIG).contains("# a was here"));
    // Again, the remote's wins.
    let base = a.read(CONFIG);
    a.write(CONFIG, &format!("{base}\n# a again\n"));
    a.ok("sync");
    b.write(CONFIG, &format!("{base}\n# b again\n"));
    b.ok("sync --theirs");
    assert!(b.read(CONFIG).contains("# a again"));
    assert!(!b.read(CONFIG).contains("# b again"));
    // The losing version stays in the history.
    assert!(b.git(&["log", "-p", "--all"]).contains("# b again"));
}

#[test]
fn a_refused_backup_push_says_to_sync() {
    let (a, b, _) = two("refused");
    // `setup` pushed b's host file.
    a.ok("sync");
    a.write(CONFIG, &format!("{}\n# a\n", a.read(CONFIG)));
    let out = a.ok("backup");
    assert!(out.contains("Pushed"), "{out}");
    b.write(
        ".config/ri3/themes/x.toml",
        "[theme.palette]\naccent = \"#000000\"\n",
    );
    let out = b.ok("backup");
    assert!(out.contains("`ri3-tool sync`"), "{out}");
    // The commit is kept.
    assert!(b.git(&["ls-files"]).contains("x.toml"));
    let out = b.ok("status");
    assert!(out.contains("to sync from a"), "{out}");
    b.ok("sync");
    assert!(b.read(CONFIG).contains("# a"));
}

#[test]
fn sync_without_a_remote_says_to_add_one() {
    let h = Home::new("noremote", "a");
    h.ok("init --yes --no-system");
    let e = h.run("sync").0.unwrap_err();
    assert!(
        e.contains("no remote") && e.contains("ri3-tool remote"),
        "{e}"
    );
}
