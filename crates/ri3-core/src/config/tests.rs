use super::*;
use crate::keys::Key;
use crate::tree::WorkspaceTarget;

fn find<'a>(c: &'a Config, mode: &str, combo: &str) -> Option<&'a Binding> {
    let combo = KeyCombo::parse(combo, c.modifier).unwrap();
    c.bindings(mode).iter().find(|b| b.combo == combo)
}

fn err(text: &str) -> String {
    Config::parse(text).unwrap_err().to_string()
}

#[test]
fn empty_config_gives_a_working_session() {
    let c = Config::parse("").unwrap();
    assert_eq!(c.modifier, Modifiers::SUPER);
    assert_eq!(
        find(&c, "default", "Super+Return").unwrap().text,
        "exec foot"
    );
    assert_eq!(find(&c, "default", "Super+Shift+e").unwrap().text, "exit");
    assert_eq!(find(&c, "default", "Super+0").unwrap().text, "workspace 10");
    assert_eq!(
        find(&c, "default", "Super+Ctrl+3").unwrap().commands,
        [Command::MoveToWorkspace {
            target: WorkspaceTarget::Number(3),
            follow: true
        }]
    );
    assert_eq!(c.keyboard, Keyboard::default());
    assert!(c.startup.is_empty());
    assert!(c.warnings.is_empty());
    assert_eq!(c, Config::default());
}

#[test]
fn default_bindings_are_unique() {
    let c = Config::default();
    let mut combos: Vec<&KeyCombo> = c.bindings("default").iter().map(|b| &b.combo).collect();
    let n = combos.len();
    combos.sort();
    combos.dedup();
    assert_eq!(combos.len(), n);
    assert_eq!(n, DEFAULT_BINDINGS.len() + 30);
}

#[test]
fn mod_changes_every_default() {
    let c = Config::parse("[keys]\nmod = \"Alt\"\n").unwrap();
    assert!(find(&c, "default", "Alt+Return").is_some());
    assert!(find(&c, "default", "Super+Return").is_none());
}

#[test]
fn user_bindings_add_replace_and_remove() {
    let c = Config::parse(
        r#"
[keys.bindings]
"Mod+Return" = "exec alacritty"
"Mod+Shift+q" = ""
"XF86AudioMute" = "exec pactl set-sink-mute @DEFAULT_SINK@ toggle"
"#,
    )
    .unwrap();
    let b = find(&c, "default", "Super+Return").unwrap();
    assert_eq!(b.text, "exec alacritty");
    assert_eq!(b.line, Some(3));
    assert!(find(&c, "default", "Super+Shift+q").is_none());
    assert_eq!(
        find(&c, "default", "XF86AudioMute").unwrap().combo.key,
        Key::Sym("xf86audiomute".into())
    );
}

#[test]
fn without_defaults_only_user_bindings() {
    let c =
        Config::parse("[keys]\ndefault-bindings = false\n[keys.bindings]\n\"Mod+x\" = \"kill\"\n")
            .unwrap();
    assert_eq!(c.bindings("default").len(), 1);
}

#[test]
fn modes_and_release_bindings() {
    let c = Config::parse(
        r#"
[keys.bindings]
"Mod+r" = "mode resize"
"--release Mod+x" = "kill"

[keys.modes.resize]
"Escape" = "mode default"
"h" = "focus left"
"#,
    )
    .unwrap();
    assert_eq!(c.bindings("resize").len(), 2);
    assert!(
        find(&c, "default", "--release Super+x")
            .unwrap()
            .combo
            .release
    );
    assert!(c.warnings.is_empty());
}

#[test]
fn a_mode_without_an_exit_warns() {
    let c = Config::parse("[keys.modes.trap]\n\"h\" = \"focus left\"\n").unwrap();
    assert_eq!(c.warnings, ["mode `trap` has no key that leaves it"]);
}

#[test]
fn keyboard_and_options() {
    let c = Config::parse(
        r#"
[keyboard]
layout = "us,de"
variant = ","
options = "grp:alt_shift_toggle"
repeat-delay = 250
repeat-rate = 40
numlock = true

[focus]
wrap = false

[workspace]
auto-back-and-forth = true
"#,
    )
    .unwrap();
    assert_eq!(c.keyboard.layout, "us,de");
    assert_eq!(c.keyboard.repeat_delay, 250);
    assert!(c.keyboard.numlock);
    assert!(!c.tree.focus_wrap);
    assert!(c.tree.auto_back_and_forth);
}

#[test]
fn startup_entries() {
    let c = Config::parse(
        r#"
[[startup]]
command = "firefox"
workspace = 2

[[startup]]
command = "slack"
enabled = false

[[startup]]
command = "nm-applet"
restart = true
"#,
    )
    .unwrap();
    assert_eq!(
        c.startup,
        [
            Startup {
                command: "firefox".into(),
                workspace: Some(2)
            },
            Startup {
                command: "nm-applet".into(),
                workspace: None
            },
        ]
    );
    assert_eq!(
        c.warnings,
        ["line 10: `restart` in `[[startup]]` is not supported yet and is ignored"]
    );
}

#[test]
fn sections_not_built_yet_warn() {
    let c = Config::parse(
        "[theme]\nname = \"ri3-dark\"\n[output.\"DP-1\"]\nscale = 1.5\n[workspace]\noutput = { 1 = \"DP-1\" }\n",
    )
    .unwrap();
    assert_eq!(
        c.warnings,
        [
            "`[workspace] output` is not supported yet and is ignored",
            "`[output]` is not supported yet and is ignored",
            "`[theme]` is not supported yet and is ignored",
        ]
    );
}

#[test]
fn errors_carry_the_line_and_reason() {
    assert!(err("[keys]\nmod = \"Hyper\"\n").starts_with("line 2: unknown modifier `Hyper`"));
    assert_eq!(
        err("[keys.bindings]\n\"Mod+x\" = \"jump\"\n"),
        "line 2: `jump`: unknown command `jump`"
    );
    assert_eq!(
        err("[keys.bindings]\n\"Mod+x\" = \"kill\"\n\"Super+X\" = \"exit\"\n"),
        "line 3: `Super+X` and `Mod+x` are the same keys (Super+x), bound twice"
    );
    assert_eq!(
        err("[keys.bindings]\n\"Mod+r\" = \"mode resize\"\n"),
        "line 2: `mode resize` switches to mode `resize`, which does not exist"
    );
    assert!(
        err("[[startup]]\ncommand = \"x\"\nworkspace = 11\n")
            .starts_with("line 3: workspace must be")
    );
    assert!(
        err("[keys]\ndefualt-bindings = false\n")
            .starts_with("line 2: unknown field `defualt-bindings`")
    );
    assert!(err("[colours]\n").starts_with("line 1: unknown field `colours`"));
    assert!(err("[keys\n").starts_with("line 1:"));
}

#[test]
fn missing_file_gives_defaults() {
    let c = Config::load(Path::new("/nonexistent/ri3/config")).unwrap();
    assert_eq!(c, Config::default());
}

#[test]
fn reload_reads_the_changed_file_or_reports_the_error() {
    let path = std::env::temp_dir().join(format!("ri3-reload-{}.toml", std::process::id()));
    std::fs::write(&path, "[keys.bindings]\n\"Mod+x\" = \"kill\"\n").unwrap();
    let first = Config::load(&path).unwrap();
    assert!(find(&first, "default", "Super+x").is_some());

    std::fs::write(&path, "[keys.bindings]\n\"Mod+y\" = \"exit\"\n").unwrap();
    let second = Config::load(&path).unwrap();
    assert!(find(&second, "default", "Super+x").is_none());
    assert!(find(&second, "default", "Super+y").is_some());

    // A broken file is an error with its line; the caller keeps `second`.
    std::fs::write(
        &path,
        "[keys.bindings]\n\"Mod+y\" = \"exit\"\n\"Mod+z\" = \"fly\"\n",
    )
    .unwrap();
    let e = Config::load(&path).unwrap_err();
    assert_eq!(e.line, Some(3));
    std::fs::remove_file(&path).unwrap();
}
