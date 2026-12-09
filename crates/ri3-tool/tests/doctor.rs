//! `doctor` in a temp home; commands as root are recorded, not run.

mod common;

use common::Home;

const CONFIG: &str = ".config/ri3/config.toml";

fn line<'a>(out: &'a str, name: &str) -> &'a str {
    out.lines()
        .find(|l| l.split_whitespace().nth(1) == Some(name))
        .unwrap_or_else(|| panic!("no line for {name} in\n{out}"))
}

#[test]
fn lists_the_checks() {
    let h = Home::new("doctor-list", "laptop");
    let out = h.ok("doctor --list");
    assert_eq!(out.lines().count(), ri3_tool::doctor::NAMES.len());
    assert!(out.contains("config") && out.contains("backup"));
}

#[test]
fn a_broken_config_fails_and_is_restored_from_the_backup() {
    let h = Home::new("doctor-config", "laptop");
    h.ok("init --yes --no-system");
    let good = h.read(CONFIG);
    h.write(CONFIG, "[keys]\nmod = \"Nope\"\n");
    let (code, out) = h.run("doctor config");
    assert_eq!(code, Ok(3), "{out}");
    let l = line(&out, "config");
    assert!(l.contains("fail"), "{out}");
    assert!(out.contains("restore the config of the backup"), "{out}");
    // `--fix` without an answer changes nothing.
    let (code, _) = h.run("doctor --fix config");
    assert_eq!(code, Ok(3));
    assert!(h.read(CONFIG).contains("Nope"));
    // With a yes it restores, and the broken one is kept in the history.
    let (code, out) = h.run_with("doctor --fix config", &[true], h.env());
    assert_eq!(code, Ok(0), "{out}");
    assert_eq!(h.read(CONFIG), good);
    assert!(h.git(&["log", "-p"]).contains("Nope"));
}

#[test]
fn a_config_with_no_backup_names_the_line() {
    let h = Home::new("doctor-noback", "laptop");
    h.write(CONFIG, "[keys]\nmod = \"Nope\"\n");
    let (code, out) = h.run("doctor config");
    assert_eq!(code, Ok(3));
    assert!(out.contains("line 2"), "{out}");
    assert!(out.contains("fix the line named"), "{out}");
}

#[test]
fn session_and_pam_are_installed_through_sudo() {
    let h = Home::new("doctor-system", "laptop");
    let (code, out) = h.run("doctor session pam");
    assert_eq!(code, Ok(3), "{out}");
    assert!(line(&out, "session").contains("fail"), "{out}");
    let (code, out, recorded) = h.run_recorded("doctor --fix session pam", &[true, true]);
    assert!(code.is_ok(), "{out}");
    let all = recorded.join("\n");
    assert!(all.contains("/share/wayland-sessions/ri3.desktop"), "{all}");
    assert!(all.contains("/etc/pam.d/ri3-lock"), "{all}");
    assert!(
        all.starts_with("sudo ") || all.starts_with("pkexec "),
        "{all}"
    );
}

#[test]
fn json_output_and_the_exit_code() {
    let h = Home::new("doctor-json", "laptop");
    h.write(".config/ri3/themes/bad.toml", "[theme.palette\n");
    h.write(CONFIG, "");
    let (code, out) = h.run("doctor --json config themes");
    assert_eq!(code, Ok(0), "{out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let list = v.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["name"], "config");
    assert_eq!(list[0]["result"], "ok");
    assert_eq!(list[1]["result"], "warn");
}

#[test]
fn init_installs_the_system_files_and_activates_the_session() {
    let h = Home::new("init-system", "laptop");
    let (code, out, recorded) = h.run_recorded("init --yes --no-backup", &[]);
    assert!(code.is_ok(), "{code:?}\n{out}");
    let all = recorded.join("\n");
    assert!(all.contains("ri3.desktop"), "{all}");
    assert!(all.contains("ri3-lock"), "{all}");
    // Without a display manager: the profile starts ri3 on tty1.
    assert!(
        h.read(".profile").contains("exec ri3"),
        "{}",
        h.read(".profile")
    );
    // Again: the profile line is not doubled.
    let _ = h.run_recorded("init --yes --no-backup", &[]);
    assert_eq!(h.read(".profile").matches("exec ri3").count(), 1);
}

#[test]
fn a_stale_socket_is_removed() {
    let h = Home::new("doctor-socket", "laptop");
    let dir = h.path("run/ri3");
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join(ri3_core::ipc::SOCKET_NAME);
    // Bound and closed: the file stays, nothing answers.
    drop(std::os::unix::net::UnixListener::bind(&sock).unwrap());
    let (code, out) = h.run("doctor socket");
    assert_eq!(code, Ok(3), "{out}");
    assert!(out.contains("left from a ri3 that ended"), "{out}");
    let (code, out) = h.run_with("doctor --fix socket", &[true], h.env());
    assert_eq!(code, Ok(0), "{out}");
    assert!(!sock.exists());
}

/// The files the Debian package installs, under the test root.
fn install_package(h: &Home) {
    h.write(
        "root/usr/share/wayland-sessions/ri3.desktop",
        "[Desktop Entry]\nName=ri3\nExec=/usr/bin/ri3\n",
    );
    h.write("root/etc/pam.d/ri3-lock", "auth include login\n# edited\n");
    h.write(
        "root/usr/share/xdg-desktop-portal/ri3-portals.conf",
        ri3_tool::system::PORTALS,
    );
    h.write("root/usr/share/bash-completion/completions/ri3-tool", "");
}

#[test]
fn init_writes_no_system_files_over_a_package() {
    let h = Home::new("init-package", "laptop");
    install_package(&h);
    let (code, out, recorded) = h.run_recorded("init --yes --no-backup", &[]);
    assert!(code.is_ok(), "{code:?}\n{out}");
    // Nothing for sudo: not the session file, not the edited PAM file.
    assert!(recorded.is_empty(), "{recorded:?}");
    assert!(!out.contains("(sudo)"), "{out}");
    // No user copies of what the package installed.
    assert!(
        !h.path(".config/xdg-desktop-portal/ri3-portals.conf")
            .exists()
    );
    assert!(
        !h.path(".local/share/bash-completion/completions/ri3-tool")
            .exists()
    );
    // The config is still written.
    assert!(h.path(CONFIG).exists());
}

#[test]
fn doctor_accepts_the_package_files() {
    let h = Home::new("doctor-package", "laptop");
    install_package(&h);
    let (code, out) = h.run("doctor session pam portals");
    assert!(code.is_ok(), "{out}");
    assert!(line(&out, "session").starts_with("ok"), "{out}");
    assert!(line(&out, "pam").starts_with("ok"), "{out}");
    assert!(
        !line(&out, "portals").contains("no ri3-portals.conf"),
        "{out}"
    );
}

#[test]
fn a_second_session_file_is_found_and_removed() {
    let h = Home::new("doctor-twice", "laptop");
    install_package(&h);
    h.write(
        "root/usr/local/share/wayland-sessions/ri3.desktop",
        "[Desktop Entry]\nName=ri3\nExec=/usr/local/bin/ri3\n",
    );
    let (code, out) = h.run("doctor session");
    assert_eq!(code, Ok(0), "{out}");
    let l = line(&out, "session");
    assert!(l.starts_with("warn") && l.contains("twice"), "{out}");
    let (_, out, recorded) = h.run_recorded("doctor --fix session", &[true]);
    assert_eq!(recorded.len(), 1, "{out}");
    assert!(
        recorded[0].ends_with(" rm -f /usr/local/share/wayland-sessions/ri3.desktop"),
        "{recorded:?}"
    );
}

#[test]
fn programs_names_the_deb_when_a_package_installed_ri3() {
    let h = Home::new("doctor-programs", "laptop");
    let (_, out) = h.run("doctor programs");
    assert!(out.contains("ci/install.sh"), "{out}");
    install_package(&h);
    let (_, out) = h.run("doctor programs");
    let deb = format!(
        "sudo apt install ./ri3_{}-1_{}.deb",
        env!("CARGO_PKG_VERSION"),
        ri3_tool::system::deb_arch()
    );
    assert!(out.contains(&deb), "{out}");
}
