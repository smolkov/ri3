//! The command line: parsing, help, exit codes and completion.

use std::process::Command;

use clap::{CommandFactory, Parser};
use ri3_tool::cli::Cli;

/// The binary in an empty home of its own, so no test touches the
/// user's files.
fn bin() -> Command {
    let home = std::env::temp_dir().join(format!("ri3-tool-cli-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    let mut c = Command::new(env!("CARGO_BIN_EXE_ri3-tool"));
    c.env_remove("COMPLETE")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env_remove("XDG_RUNTIME_DIR")
        .env_remove(ri3_core::ipc::SOCKET_ENV);
    c
}

#[test]
fn the_command_line_is_consistent() {
    Cli::command().debug_assert();
}

#[test]
fn every_command_has_help() {
    let out = bin().arg("--help").output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for c in [
        "init",
        "import",
        "backup",
        "status",
        "diff",
        "log",
        "restore",
        "sync",
        "setup",
        "remote",
        "login",
        "doctor",
        "completions",
    ] {
        assert!(text.contains(c), "{c} missing in\n{text}");
        let out = bin().args([c, "--help"]).output().unwrap();
        assert!(out.status.success(), "{c} --help");
    }
}

/// `--help` of each command against `tests/snapshots/<command>.txt`.
/// `UPDATE_SNAPSHOTS=1 cargo test` writes them after a deliberate change.
#[test]
fn help_snapshots() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    let mut cmd = Cli::command();
    let mut pages = vec![("ri3-tool".to_owned(), cmd.render_long_help().to_string())];
    for sub in cmd.get_subcommands_mut() {
        let name = sub.get_name().to_owned();
        pages.push((name.clone(), sub.render_long_help().to_string()));
        // `backup add` as `backup-add.txt`.
        for nested in sub.get_subcommands_mut().filter(|n| n.get_name() != "help") {
            let nested_name = format!("{name}-{}", nested.get_name());
            pages.push((nested_name, nested.render_long_help().to_string()));
        }
    }
    let mut stale = Vec::new();
    for (name, text) in pages {
        let file = dir.join(format!("{name}.txt"));
        if update {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&file, &text).unwrap();
        } else if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "help changed for {stale:?}; check, then UPDATE_SNAPSHOTS=1 cargo test"
    );
}

#[test]
fn a_usage_error_exits_with_two() {
    let out = bin().arg("nope").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = bin().args(["sync", "--ours", "--theirs"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = bin().args(["doctor", "nosuchcheck"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn flags_parse() {
    let cli = Cli::try_parse_from(["ri3-tool", "backup", "-m", "x", "--dry-run"]).unwrap();
    assert!(cli.common.dry_run);
    let cli = Cli::try_parse_from([
        "ri3-tool",
        "restore",
        "HEAD~2",
        "~/.config/ri3/config.toml",
        "--yes",
    ]);
    assert!(cli.is_ok());
    assert!(Cli::try_parse_from(["ri3-tool", "remote", "github", "dots", "--public"]).is_ok());
    assert!(Cli::try_parse_from(["ri3-tool", "import", "i3", "/x", "--replace"]).is_ok());
    assert!(Cli::try_parse_from(["ri3-tool", "completions", "zsh"]).is_ok());
    assert!(
        Cli::try_parse_from(["ri3-tool", "backup", "add", "--package", "--path", "x"]).is_err()
    );
    assert!(Cli::try_parse_from(["ri3-tool", "backup", "add"]).is_err());
    assert!(Cli::try_parse_from(["ri3-tool", "backup", "-m", "x", "add", "y"]).is_err());
    assert!(Cli::try_parse_from(["ri3-tool", "backup", "add", "--now", "x", "--dry-run"]).is_ok());
    assert!(Cli::try_parse_from(["ri3-tool", "backup", "list", "--files", "--packages"]).is_err());
    assert!(Cli::try_parse_from(["ri3-tool", "backup", "-m", "x", "list"]).is_err());
    for sub in ["add", "remove", "list"] {
        let out = bin().args(["backup", sub, "--help"]).output().unwrap();
        assert!(out.status.success(), "backup {sub} --help");
    }
    assert!(Cli::try_parse_from(["ri3-tool", "restore", "--packages", "HEAD"]).is_err());
}

#[test]
fn completion_offers_commands_checks_and_shells() {
    let complete = |line: &[&str]| -> Vec<String> {
        let mut cmd = Cli::command();
        let args: Vec<std::ffi::OsString> = line.iter().map(Into::into).collect();
        let index = args.len() - 1;
        clap_complete::engine::complete(&mut cmd, args, index, None)
            .unwrap()
            .into_iter()
            .map(|c| c.get_value().to_string_lossy().into_owned())
            .collect()
    };
    let top = complete(&["ri3-tool", "s"]);
    assert!(
        top.contains(&"sync".to_owned()) && top.contains(&"setup".to_owned()),
        "{top:?}"
    );
    let checks = complete(&["ri3-tool", "doctor", "se"]);
    assert!(
        checks.contains(&"session".to_owned()) && checks.contains(&"services".to_owned()),
        "{checks:?}"
    );
    let shells = complete(&["ri3-tool", "completions", ""]);
    assert!(shells.contains(&"fish".to_owned()), "{shells:?}");
}

#[test]
fn completion_scripts_name_the_program() {
    for shell in ["bash", "zsh", "fish"] {
        let out = bin().args(["completions", shell]).output().unwrap();
        assert!(out.status.success(), "{shell}");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("ri3-tool"), "{shell}: {text}");
    }
}
