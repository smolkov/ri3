//! `init`, `backup`, `status`, `diff`, `log` and `restore` in a temp home.

mod common;

use std::os::unix::fs::PermissionsExt;

use common::Home;

const CONFIG: &str = ".config/ri3/config.toml";

fn init(home: &Home) -> String {
    home.ok("init --yes --no-system")
}

#[test]
fn init_writes_the_config_the_host_file_and_the_repository_once() {
    let h = Home::new("init", "laptop");
    let out = init(&h);
    assert!(out.contains("write   ~/.config/ri3/config.toml"), "{out}");
    assert!(out.contains("hosts/laptop.toml"), "{out}");
    assert!(out.contains("create  ~/.local/share/ri3/backup"), "{out}");
    let config = h.read(CONFIG);
    assert!(
        config.contains("[keys]") && config.contains("# mod = \"Super\""),
        "{config}"
    );
    ri3_core::config::Config::parse(&config).unwrap();
    assert!(h.path(".config/ri3/hosts/laptop.toml").exists());
    assert!(
        h.path(".config/xdg-desktop-portal/ri3-portals.conf")
            .exists()
    );
    assert!(
        h.path(".local/share/bash-completion/completions/ri3-tool")
            .exists()
    );
    assert!(
        h.read(".local/share/ri3/backup/ri3-backup.toml")
            .contains("host = \"laptop\"")
    );
    assert!(
        h.git(&["log", "--format=%s"])
            .starts_with("first backup laptop")
    );
    assert!(
        h.git(&["ls-files"])
            .contains("files/.config/ri3/config.toml")
    );
    // Again: nothing to do, nothing changed.
    let before = h.read(CONFIG);
    let out = init(&h);
    assert!(out.contains("Everything is set up already"), "{out}");
    assert_eq!(h.read(CONFIG), before);
}

#[test]
fn init_force_keeps_the_old_config() {
    let h = Home::new("force", "laptop");
    h.write(CONFIG, "[keys]\nmod = \"Alt\"\n");
    h.ok("init --yes --no-system --no-backup --force");
    assert!(h.read(CONFIG).contains("# mod = \"Super\""));
    let bak: Vec<_> = std::fs::read_dir(h.path(".config/ri3"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".bak"))
        .collect();
    assert_eq!(bak.len(), 1);
}

#[test]
fn init_without_yes_and_without_a_terminal_changes_nothing() {
    let h = Home::new("noyes", "laptop");
    let (r, _) = h.run("init --no-system");
    assert!(r.is_err());
    assert!(!h.path(CONFIG).exists());
}

#[test]
fn init_dry_run_shows_the_content() {
    let h = Home::new("dry", "laptop");
    let out = h.ok("init --dry-run --no-system");
    assert!(out.contains("--- ~/.config/ri3/config.toml"), "{out}");
    assert!(!h.path(CONFIG).exists());
}

#[test]
fn backups_changes_removals_and_modes() {
    let h = Home::new("backup", "laptop");
    init(&h);
    let out = h.ok("backup");
    assert!(out.contains("Nothing to back up"), "{out}");
    // A change and a new file with the executable bit.
    h.write(CONFIG, "[keys]\nmod = \"Alt\"\n");
    h.write(".config/ri3/scripts/x.sh", "#!/bin/sh\n");
    std::fs::set_permissions(
        h.path(".config/ri3/scripts/x.sh"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    assert_eq!(h.run("status").0, Ok(3));
    let out = h.ok("backup -m new-mod");
    assert!(out.contains("M  ~/.config/ri3/config.toml"), "{out}");
    assert!(out.contains("A  ~/.config/ri3/scripts/x.sh"), "{out}");
    assert_eq!(h.git(&["log", "-1", "--format=%s"]).trim(), "new-mod");
    let tree = h.git(&["ls-tree", "-r", "HEAD", "files/.config/ri3/scripts/x.sh"]);
    assert!(tree.starts_with("100755"), "{tree}");
    assert_eq!(h.run("status").0, Ok(0));
    // A removed file goes from the backup.
    std::fs::remove_file(h.path(".config/ri3/scripts/x.sh")).unwrap();
    let out = h.ok("backup");
    assert!(out.contains("D  ~/.config/ri3/scripts/x.sh"), "{out}");
    assert!(!h.git(&["ls-files"]).contains("x.sh"));
    // `log` lists them, newest first.
    let log = h.ok("log");
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines[1].contains("new-mod"), "{log}");
    let log = h.ok("log ~/.config/ri3/scripts/x.sh");
    assert_eq!(log.lines().count(), 2, "{log}");
}

#[test]
fn another_machine_s_host_file_stays() {
    let h = Home::new("hosts", "laptop");
    init(&h);
    // As if `sync` brought the desktop's host file into the repository.
    let other = h.path(".local/share/ri3/backup/files/.config/ri3/hosts/desktop.toml");
    std::fs::write(&other, "[output.\"DP-1\"]\nscale = 1.0\n").unwrap();
    h.git(&["add", "-A"]);
    h.git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-qm",
        "desktop",
    ]);
    h.write(CONFIG, "# changed\n");
    h.ok("backup");
    assert!(other.exists());
    assert!(!h.path(".config/ri3/hosts/desktop.toml").exists());
    // `restore` copies only this machine's.
    h.ok("restore --yes HEAD~1");
    assert!(!h.path(".config/ri3/hosts/desktop.toml").exists());
}

#[test]
fn diff_and_restore() {
    let h = Home::new("restore", "laptop");
    init(&h);
    let original = h.read(CONFIG);
    h.write(CONFIG, "[keys]\nmod = \"Alt\"\n");
    let (code, out) = h.run("diff");
    assert_eq!(code, Ok(3));
    assert!(out.contains("+mod = \"Alt\""), "{out}");
    assert!(out.contains("a/.config/ri3/config.toml"), "{out}");
    let (code, out) = h.run("diff --stat ~/.config/ri3/config.toml");
    assert_eq!(code, Ok(3));
    assert!(out.contains(".config/ri3/config.toml"), "{out}");
    h.ok("backup -m alt");
    assert_eq!(h.run("diff").0, Ok(0));
    assert_eq!(h.run("diff HEAD~1..HEAD").0, Ok(3));
    // Restore the first backup: the current state is kept first.
    let out = h.ok("restore --yes HEAD~1");
    assert!(out.contains("M  ~/.config/ri3/config.toml"), "{out}");
    assert_eq!(h.read(CONFIG), original);
    let log = h.git(&["log", "--format=%s"]);
    let subjects: Vec<&str> = log.lines().collect();
    assert!(subjects[0].starts_with("restore of HEAD~1"), "{log}");
    // `restore HEAD~1` undoes it.
    h.ok("restore --yes HEAD~1");
    assert_eq!(h.read(CONFIG), "[keys]\nmod = \"Alt\"\n");
    // Without --yes and a terminal nothing is restored.
    let (r, _) = h.run("restore HEAD~1");
    assert!(r.is_err());
    assert_eq!(h.read(CONFIG), "[keys]\nmod = \"Alt\"\n");
}

#[test]
fn restore_of_one_file_and_delete() {
    let h = Home::new("restore-one", "laptop");
    h.write(
        ".config/ri3/themes/dusk.toml",
        "[theme.palette]\naccent = \"#112233\"\n",
    );
    init(&h);
    h.write(CONFIG, "# changed\n");
    h.write(
        ".config/ri3/themes/dusk.toml",
        "[theme.palette]\naccent = \"#445566\"\n",
    );
    h.write(
        ".config/ri3/themes/new.toml",
        "[theme.palette]\naccent = \"#778899\"\n",
    );
    h.ok("restore --yes HEAD ~/.config/ri3/themes/dusk.toml");
    assert_eq!(h.read(CONFIG), "# changed\n");
    assert!(h.read(".config/ri3/themes/dusk.toml").contains("#112233"));
    assert!(h.path(".config/ri3/themes/new.toml").exists());
    // `--delete` removes live files the backup does not have.
    h.ok("restore --yes --delete HEAD~2");
    assert!(!h.path(".config/ri3/themes/new.toml").exists());
}

#[test]
fn secrets_are_never_backed_up() {
    let h = Home::new("secrets", "laptop");
    h.write(".config/ri3/config.toml", "");
    h.write(".config/ri3/id_rsa", "x");
    h.write(".config/ri3/api.pem", "x");
    h.write(".config/ri3/github-token", "x");
    h.write(".config/ri3/.env", "x");
    h.write(".config/ri3/credentials.json", "x");
    h.write(".config/ri3/client_secret", "x");
    h.write(
        ".config/ri3/keys.toml",
        "api-key = \"sk-abcdefghijklmnopqrstuvwxyz\"\n",
    );
    h.write(".config/ri3/big", &"x".repeat(2 << 20));
    h.write(".ssh/config", "Host x\n");
    h.write(
        ".config/ri3/backup.toml",
        "[backup]\npaths = [\"~/.ssh/\"]\n",
    );
    let out = init(&h);
    let files = h.git(&["ls-files"]);
    for name in [
        "id_rsa",
        "api.pem",
        "github-token",
        ".env",
        "credentials.json",
        "client_secret",
        "keys.toml",
        "big",
        ".ssh",
    ] {
        assert!(!files.contains(name), "{name} in {files}");
    }
    assert!(out.contains("keys.toml: line 1 looks like a key"), "{out}");
    assert!(out.contains("--allow ~/.config/ri3/keys.toml"), "{out}");
    // `--allow` takes it, and keeps taking it.
    h.ok("backup --allow ~/.config/ri3/keys.toml");
    assert!(h.git(&["ls-files"]).contains("keys.toml"));
    h.write(
        ".config/ri3/backup.toml",
        "[backup]\npaths = [\"~/.ssh/\"]\n# x\n",
    );
    h.ok("backup");
    assert!(h.git(&["ls-files"]).contains("keys.toml"));
    // `status` and `backup list` know that it is taken.
    let (code, out) = h.run("status");
    assert_eq!(code, Ok(0), "{out}");
    let out = h.ok("backup list --files");
    assert!(out.contains("   ~/.config/ri3/keys.toml\n"), "{out}");
    // A name or a place never.
    h.ok("backup --allow ~/.config/ri3/id_rsa");
    assert!(!h.git(&["ls-files"]).contains("id_rsa"));
}

#[test]
fn an_invalid_config_is_backed_up_with_a_warning() {
    let h = Home::new("invalid", "laptop");
    init(&h);
    h.write(CONFIG, "[keys]\nmod = \"Nope\"\n");
    let out = h.ok("backup");
    assert!(
        out.contains("warning: the ri3 config has an error"),
        "{out}"
    );
    assert!(
        h.git(&["show", "HEAD:files/.config/ri3/config.toml"])
            .contains("Nope")
    );
}

#[test]
fn sets_and_paths() {
    let h = Home::new("sets", "laptop");
    h.write(".config/foot/foot.ini", "font=x\n");
    h.write(".bashrc", "alias a=b\n");
    h.write(".config/nvim/init.lua", "x\n");
    h.write(".config/nvim/.git/HEAD", "x\n");
    h.write(".config/nvim/plugin/packer_compiled.lua", "x\n");
    h.write(".config/nvim/a.log", "x\n");
    h.write(
        ".config/ri3/backup.toml",
        "[backup]\nsets = [\"terminal\"]\npaths = [\"~/.config/nvim/\"]\n\
         exclude = [\"~/.config/nvim/plugin/packer_compiled.lua\", \"*.log\"]\n",
    );
    init(&h);
    let files = h.git(&["ls-files"]);
    assert!(files.contains("files/.config/foot/foot.ini"), "{files}");
    assert!(files.contains("files/.config/nvim/init.lua"), "{files}");
    assert!(!files.contains(".bashrc"), "{files}");
    assert!(!files.contains(".git/HEAD"), "{files}");
    assert!(!files.contains("packer_compiled"), "{files}");
    assert!(!files.contains("a.log"), "{files}");
}

#[test]
fn json_output() {
    let h = Home::new("json", "laptop");
    init(&h);
    h.write(CONFIG, "# x\n");
    let (code, out) = h.run("status --json");
    assert_eq!(code, Ok(3));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["changes"][0]["kind"], "M");
    let out = h.ok("log --json");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v[0]["host"], "laptop");
}

#[test]
fn the_old_config_name_is_renamed() {
    let h = Home::new("rename", "laptop");
    h.write(".config/ri3/config", "[keys]\nmod = \"Alt\"\n");
    let out = h.ok("init --yes --no-system");
    assert!(
        out.contains("Renamed ~/.config/ri3/config to ~/.config/ri3/config.toml."),
        "{out}"
    );
    assert!(!h.path(".config/ri3/config").exists());
    assert_eq!(h.read(CONFIG), "[keys]\nmod = \"Alt\"\n");
    assert!(
        h.git(&["ls-files"])
            .contains("files/.config/ri3/config.toml")
    );
}

#[test]
fn backup_list_shows_files_and_what_is_left_out() {
    let h = Home::new("list", "laptop");
    h.write(
        ".config/ri3/backup.toml",
        "[backup]\nsets = [\"terminal\"]\nexclude = [\"*.log\"]\n\
         paths = [\"~/dots/\", \"~/.config/kanshi/config\"]\n",
    );
    h.write("dots/same", "x");
    h.write("dots/changed", "x");
    h.write("dots/gone", "x");
    h.write("dots/a.log", "x");
    init(&h);
    h.write("dots/changed", "y");
    h.write("dots/new", "x");
    std::fs::remove_file(h.path("dots/gone")).unwrap();
    h.write("dots/keys", "a = 1\ntoken = 9f8a7b6c5d4e3f2a1b0c\n");
    h.write("dots/big", &"x".repeat(2 << 20));
    h.write(
        ".local/share/ri3/backup/files/.config/ri3/hosts/desktop.toml",
        "",
    );
    let before = h.git(&["status", "--porcelain"]);
    let out = h.ok("backup list");
    for line in [
        "   ~/dots/same",
        "M  ~/dots/changed",
        "A  ~/dots/new",
        "D  ~/dots/gone",
        "   ~/.config/ri3/hosts/desktop.toml",
        "Left out (3)",
        "   ~/.config/kanshi/config    does not exist",
        "   ~/dots/big                 2.0 MiB is larger than max-size 1.0 MiB",
        "   ~/dots/keys                line 2 looks like a key or password",
        "Packages (0)",
    ] {
        assert!(out.lines().any(|l| l == line), "{line:?} not in\n{out}");
    }
    assert!(out.starts_with("Files ("), "{out}");
    assert!(!out.contains("a.log"), "{out}");
    // A missing path of a set is not named.
    assert!(!out.contains("alacritty"), "{out}");
    // It changes nothing.
    assert_eq!(h.git(&["status", "--porcelain"]), before);
    // Sorted, and alone in a pipe.
    let out = h.ok("backup list --files");
    let paths: Vec<&str> = out.lines().map(|l| &l[3..]).collect();
    assert!(paths.iter().all(|p| p.starts_with("~/")), "{out}");
    assert!(paths.is_sorted(), "{out}");
    let tty = h.ok_tty("backup list --files");
    assert!(
        tty.starts_with("Files (") && tty.contains("\nLeft out (3)\n"),
        "{tty}"
    );
    assert!(!tty.contains("Packages"), "{tty}");
    // JSON.
    let v: serde_json::Value = serde_json::from_str(&h.ok("backup list --files --json")).unwrap();
    assert!(v.get("packages").is_none(), "{v}");
    let files = v["files"].as_array().unwrap();
    assert!(files.contains(&serde_json::json!({"path": "~/dots/new", "state": "A"})));
    assert!(files.contains(&serde_json::json!({"path": "~/dots/same", "state": null})));
    assert_eq!(
        v["left_out"][0],
        serde_json::json!({"path": "~/.config/kanshi/config", "reason": "does not exist"})
    );
    // Nothing left out: no section.
    h.write(".config/ri3/backup.toml", "");
    assert!(!h.ok("backup list").contains("Left out"));
}
