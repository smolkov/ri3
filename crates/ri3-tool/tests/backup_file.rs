//! `backup.toml`: the stop while the config has `[backup]`, and the move
//! by `doctor config --fix`. See RFC 0021.

mod common;

use common::Home;

const CONFIG: &str = ".config/ri3/config.toml";
const BACKUP: &str = ".config/ri3/backup.toml";

const OLD: &str = "# My config.\n[keys]\nmod = \"Alt\"\n\n# Where my backups go.\n[backup]\n\
                   sets = [\"terminal\"]  # foot\npaths = [\"~/notes.txt\"]\n\n\
                   [backup.packages]\ndebian = [\"ripgrep\"]\n\n# The bar.\n[bar]\nposition = \"top\"\n";

#[test]
fn init_writes_a_default_backup_file() {
    let h = Home::new("bfile-init", "laptop");
    let out = h.ok("init --yes --no-system");
    assert!(out.contains("write   ~/.config/ri3/backup.toml"), "{out}");
    let text = h.read(BACKUP);
    assert!(text.contains("[backup]"), "{text}");
    assert!(!h.read(CONFIG).contains("[backup"));
    assert!(
        h.git(&["ls-files"])
            .contains("files/.config/ri3/backup.toml")
    );
    // An existing file is kept.
    h.write(BACKUP, "[backup]\npush = false\n");
    h.ok("init --yes --no-system");
    assert_eq!(h.read(BACKUP), "[backup]\npush = false\n");
}

#[test]
fn backup_in_the_config_stops_the_backup_commands() {
    let h = Home::new("bfile-guard", "laptop");
    h.ok("init --yes --no-system");
    h.write(CONFIG, OLD);
    h.write("notes.txt", "n");
    let before = h.git(&["rev-parse", "HEAD"]);
    for cmd in [
        "backup",
        "status",
        "backup add ~/notes.txt",
        "remote none",
        "log",
    ] {
        let (code, out) = h.run(cmd);
        let e = code.unwrap_err();
        assert!(
            e.contains("the config still has [backup]"),
            "{cmd}: {e} {out}"
        );
        assert!(e.contains("doctor config --fix"), "{cmd}: {e}");
    }
    assert_eq!(h.git(&["rev-parse", "HEAD"]), before);
    assert_eq!(h.read(CONFIG), OLD);
    // ri3 itself only warns: the rest of the config loads.
    let c = ri3_core::config::Config::parse(OLD).unwrap();
    assert_eq!(c.warnings, [ri3_core::config::backup::MOVED_WARNING]);
}

#[test]
fn doctor_moves_the_section_with_its_comments() {
    let h = Home::new("bfile-move", "laptop");
    h.ok("init --yes --no-system");
    std::fs::remove_file(h.path(BACKUP)).unwrap();
    h.write(CONFIG, OLD);
    let (code, out) = h.run("doctor config");
    assert_eq!(code, Ok(3), "{out}");
    assert!(
        out.contains("[backup] belongs in ~/.config/ri3/backup.toml"),
        "{out}"
    );
    // --dry-run shows it and changes nothing.
    let (_, out) = h.run_with("doctor --fix --dry-run config", &[true], h.env());
    assert!(!h.path(BACKUP).exists(), "{out}");
    let (code, out) = h.run_with("doctor --fix config", &[true], h.env());
    assert_eq!(code, Ok(0), "{out}");
    assert_eq!(
        h.read(CONFIG),
        "# My config.\n[keys]\nmod = \"Alt\"\n\n# The bar.\n[bar]\nposition = \"top\"\n"
    );
    assert_eq!(
        h.read(BACKUP),
        format!(
            "{}\n# Where my backups go.\n[backup]\nsets = [\"terminal\"]  # foot\n\
             paths = [\"~/notes.txt\"]\n\n[backup.packages]\ndebian = [\"ripgrep\"]\n",
            ri3_core::config::backup::FILE_HEADER
        )
    );
    // Now the commands run again, with the moved settings.
    h.write("notes.txt", "n");
    h.ok("backup");
    assert!(h.git(&["ls-files"]).contains("files/notes.txt"));
    let out = h.ok("doctor config");
    assert!(!out.contains("[backup]"), "{out}");
}

#[test]
fn a_different_backup_file_wins_after_a_question() {
    let h = Home::new("bfile-differ", "laptop");
    h.ok("init --yes --no-system");
    h.write(BACKUP, "[backup]\npush = false\n");
    h.write(CONFIG, OLD);
    // No to the second question: nothing changes.
    let (code, out) = h.run_with("doctor --fix config", &[true, false], h.env());
    assert_eq!(code, Ok(3), "{out}");
    assert_eq!(h.read(CONFIG), OLD);
    let (code, out) = h.run_with("doctor --fix config", &[true, true], h.env());
    assert_eq!(code, Ok(0), "{out}");
    assert_eq!(h.read(BACKUP), "[backup]\npush = false\n");
    assert!(!h.read(CONFIG).contains("[backup"));
}

#[test]
fn a_backup_in_a_host_file_is_named() {
    let h = Home::new("bfile-host", "laptop");
    h.ok("init --yes --no-system");
    h.write(
        ".config/ri3/hosts/laptop.toml",
        "[backup]\npaths = [\"~/x\"]\n",
    );
    let out = h.ok("doctor config");
    assert!(
        out.contains("hosts/laptop.toml has a [backup] section"),
        "{out}"
    );
}

#[test]
fn setup_moves_the_section_of_an_old_backup() {
    let a = Home::new("bfile-setup", "a");
    let remote = common::bare(&a).display().to_string();
    a.ok("init --yes --no-system");
    a.ok(&format!("remote set {remote}"));
    // A backup made before backup.toml: [backup] in the config.
    std::fs::remove_file(a.path(BACKUP)).unwrap();
    let mut old = a.read(CONFIG);
    old.push_str(&format!("\n[backup]\nremote = \"{remote}\"\n"));
    a.write(CONFIG, &old);
    a.git(&["rm", "-q", "files/.config/ri3/backup.toml"]);
    std::fs::write(
        a.path(".local/share/ri3/backup/files/.config/ri3/config.toml"),
        &old,
    )
    .unwrap();
    a.git(&["commit", "-qam", "old layout"]);
    a.git(&["push", "-q"]);
    let b = a.sibling("bfile-setup-b", "b");
    let out = b.ok(&format!("setup --yes --no-system {remote}"));
    assert!(
        out.contains("moved it to ~/.config/ri3/backup.toml"),
        "{out}"
    );
    assert!(!b.read(CONFIG).contains("[backup"));
    assert!(b.read(BACKUP).contains(&remote));
}
