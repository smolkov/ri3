//! `import` of i3's default config and a sway config.

mod common;

use std::path::PathBuf;

use common::Home;
use ri3_core::config::Config;
use ri3_core::keys::KeyCombo;
use ri3_tool::cli::Source;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn binding<'a>(c: &'a Config, mode: &str, combo: &str) -> Option<&'a str> {
    let combo = KeyCombo::parse(combo, c.modifier).ok()?;
    c.bindings(mode)
        .iter()
        .find(|b| b.combo == combo)
        .map(|b| b.text.as_str())
}

#[test]
fn i3_s_default_config() {
    let h = Home::new("import-i3", "laptop");
    let path = fixture("i3-default.config");
    let i = ri3_tool::import::convert(&h.env(), Source::I3, &path).unwrap();
    let c = Config::parse(&i.config).unwrap();
    assert!(i.host.is_empty());
    assert_eq!(c.modifier, ri3_core::keys::Modifiers::SUPER);
    assert!(i.config.contains("mod = \"Super\""));
    assert_eq!(
        binding(&c, "default", "Mod+Return"),
        Some("exec i3-sensible-terminal")
    );
    assert_eq!(binding(&c, "default", "Mod+d"), Some("exec dmenu_run"));
    assert_eq!(binding(&c, "default", "Mod+1"), Some("workspace 1"));
    assert_eq!(binding(&c, "default", "Mod+0"), Some("workspace 10"));
    assert_eq!(
        binding(&c, "default", "Mod+Shift+3"),
        Some("move container to workspace 3")
    );
    assert_eq!(binding(&c, "default", "Mod+Shift+r"), Some("reload"));
    assert_eq!(
        binding(&c, "default", "Mod+space"),
        Some("focus mode toggle")
    );
    assert_eq!(binding(&c, "default", "Mod+r"), Some("mode resize"));
    let exit = binding(&c, "default", "Mod+Shift+e").unwrap();
    assert!(exit.contains("'ri3msg exit'"), "{exit}");
    // Defaults the source did not set stay.
    assert_eq!(binding(&c, "default", "Mod+comma"), Some("settings"));
    // The resize mode: `resize` is not a ri3 command, so commented out.
    assert_eq!(binding(&c, "resize", "Escape"), Some("mode default"));
    assert!(binding(&c, "resize", "j").is_none());
    assert!(
        i.config
            .contains("# not converted: ri3 has no such command")
    );
    assert_eq!(c.theme.font.family, "monospace");
    let startup: Vec<&str> = c.startup.iter().map(|s| s.command.as_str()).collect();
    assert_eq!(startup[0], "dex --autostart --environment i3");
    assert!(startup.contains(&"nm-applet"));
    // Every entry names its source line.
    assert!(
        i.config
            .contains("# i3:45 bindsym $mod+Return exec i3-sensible-terminal"),
        "{}",
        i.config
    );
    // The report.
    let r = &i.report;
    assert!(r.converted + r.rewritten > 40, "{r:?}");
    assert_eq!(r.commented_out, 2, "{r:?}");
    let whats: Vec<&str> = r.notes.iter().map(|n| n.what.as_str()).collect();
    assert!(whats.contains(&"floating_modifier"), "{whats:?}");
    assert!(whats.contains(&"bar { … }"), "{whats:?}");
    let bar = r.notes.iter().find(|n| n.what == "bar { … }").unwrap();
    assert!(bar.why.contains("i3status"));
}

#[test]
fn a_sway_config_with_outputs_inputs_modes_and_includes() {
    let h = Home::new("import-sway", "laptop");
    let path = fixture("sway/config");
    let i = ri3_tool::import::convert(&h.env(), Source::Sway, &path).unwrap();
    let host = std::path::Path::new("/h/hosts/laptop.toml");
    let c = Config::parse_with_host(&i.config, Some((host, &i.host))).unwrap();
    // Displays and the touchpad in the host file.
    assert!(i.host.contains("[output.\"eDP-1\"]"), "{}", i.host);
    assert!(!i.config.contains("[output."), "{}", i.config);
    let edp = c.outputs.iter().find(|o| o.pattern == "eDP-1").unwrap();
    assert_eq!(edp.settings.scale, Some(2.0));
    assert_eq!(edp.settings.position, Some((0, 0)));
    let hdmi = c.outputs.iter().find(|o| o.pattern == "HDMI-A-1").unwrap();
    assert!(hdmi.settings.transform.is_some());
    assert!(
        i.host
            .contains("[input.\"ELAN1300:00 04F3:3059 Touchpad\"]"),
        "{}",
        i.host
    );
    // Types and the keyboard in the config.
    assert!(i.config.contains("[input.\"type:pointer\"]"));
    assert_eq!(c.keyboard.layout, "de,us");
    assert_eq!(c.keyboard.repeat_delay, 250);
    // Bindings.
    assert_eq!(binding(&c, "default", "Mod+Return"), Some("exec foot"));
    assert_eq!(binding(&c, "default", "Mod+h"), Some("focus left"));
    assert_eq!(binding(&c, "default", "Mod+Shift+e"), Some("exit"));
    assert!(binding(&c, "default", "Mod+x").is_none());
    assert_eq!(
        binding(&c, "default", "Mod+Pause"),
        Some("mode system-l-lock-e-exit")
    );
    assert_eq!(
        binding(&c, "system-l-lock-e-exit", "l"),
        Some("exec swaylock; mode default")
    );
    assert_eq!(binding(&c, "system-l-lock-e-exit", "e"), Some("exit"));
    assert!(i.config.contains("(--to-code dropped)"));
    // Other settings.
    assert!(!c.tree.focus_wrap);
    assert_eq!(
        c.tree.workspaces.get(&9).map(|w| w.outputs[0].as_str()),
        Some("HDMI-A-1")
    );
    assert_eq!(c.theme.layer.windows.len(), 3);
    // The include.
    let startup: Vec<&str> = c.startup.iter().map(|s| s.command.as_str()).collect();
    assert_eq!(startup, ["mako", "kanshi"]);
    assert!(
        i.config.contains("# 50-autostart:2 exec_always kanshi"),
        "{}",
        i.config
    );
    // Not converted, with their line.
    let r = &i.report;
    let find = |what: &str| r.notes.iter().find(|n| n.what.starts_with(what));
    assert_eq!(find("output bg").unwrap().line, 12);
    assert!(find("bindcode").is_some());
    assert!(find("gaps").is_some());
    assert!(find("for_window").is_none(), "converted to a rule");
    assert_eq!(c.rules.len(), 1);
    assert_eq!(c.rules[0].actions.floating, Some(true));
    assert_eq!(c.tree.border, ri3_core::tree::BorderStyle::Pixel);
    assert!(find("bindsym Mod4+x").unwrap().why.contains("criteria"));
}

#[test]
fn import_writes_config_imported_next_to_an_existing_config() {
    let h = Home::new("import-side", "laptop");
    h.write(
        ".config/sway/config",
        &std::fs::read_to_string(fixture("i3-default.config")).unwrap(),
    );
    h.write(".config/ri3/config.toml", "[keys]\nmod = \"Alt\"\n");
    let out = h.ok("import sway");
    assert!(out.contains("config.imported"), "{out}");
    assert_eq!(h.read(".config/ri3/config.toml"), "[keys]\nmod = \"Alt\"\n");
    assert!(h.path(".config/ri3/config.imported").exists());
    // `--replace`, with no repository: the old one is moved aside.
    h.ok("import sway --replace");
    assert!(
        h.read(".config/ri3/config.toml")
            .contains("Imported from ~/.config/sway/config")
    );
    // `--json` with `--dry-run`: the report only.
    let out = h.ok("import sway --dry-run --json");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["notes"].as_array().is_some_and(|a| !a.is_empty()));
    // `--stdout` prints it.
    let out = h.ok("import sway --stdout");
    assert!(out.contains("[keys.bindings]"));
}

#[test]
fn init_offers_the_import() {
    let h = Home::new("import-init", "laptop");
    h.write(
        ".config/sway/config",
        &std::fs::read_to_string(fixture("sway/config")).unwrap(),
    );
    h.write(".config/sway/config.d/50-autostart", "exec mako\n");
    let out = h.ok("init --yes --no-system --no-backup");
    assert!(out.contains("imported from sway"), "{out}");
    assert!(h.read(".config/ri3/config.toml").contains("Imported from"));
    assert!(
        h.read(".config/ri3/hosts/laptop.toml")
            .contains("[output.\"eDP-1\"]")
    );
}

#[test]
fn every_rewritten_command_parses() {
    for t in [
        "workspace number 3",
        "move container to workspace number 3",
        "move to workspace number 4",
        "workspace 2: web",
        "move container to workspace 2: web",
        "exec --no-startup-id x",
        "restart",
        "exec i3-msg exit",
        "focus mode_toggle",
        "layout default",
        "fullscreen",
        "floating on",
        "mode \"a b\"",
    ] {
        let (c, rewritten) = ri3_tool::import::map::command(t).unwrap();
        assert!(rewritten, "{t}");
        ri3_core::command::parse(&c).unwrap();
    }
}

#[test]
fn named_workspaces_become_tables() {
    let h = Home::new("import-named", "laptop");
    h.write(
        ".config/i3/config",
        "set $mod Mod4\nset $ws1 \"1: term\"\nset $ws2 \"2: \u{e7c4} web\"\n\
         set $ws9 \"9: chat\"\n\
         bindsym $mod+1 workspace $ws1\nbindsym $mod+Shift+1 move container to workspace $ws1\n\
         bindsym $mod+2 workspace number $ws2\nworkspace $ws9 output HDMI-A-1\n",
    );
    let path = h.path(".config/i3/config");
    let i = ri3_tool::import::convert(&h.env(), Source::I3, &path).unwrap();
    let c = Config::parse(&i.config).unwrap();
    assert_eq!(binding(&c, "default", "Mod+1"), Some("workspace 1"));
    assert_eq!(
        binding(&c, "default", "Mod+Shift+1"),
        Some("move container to workspace 1")
    );
    assert_eq!(binding(&c, "default", "Mod+2"), Some("workspace 2"));
    let ws = &c.tree.workspaces;
    assert_eq!(ws[&1].name, "term");
    assert_eq!(
        (ws[&2].name.as_str(), ws[&2].icon.as_str()),
        ("web", "\u{e7c4}")
    );
    assert_eq!(ws[&9].name, "chat");
    assert_eq!(ws[&9].outputs, ["HDMI-A-1"]);
}
