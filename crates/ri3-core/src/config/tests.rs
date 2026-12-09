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
    assert_eq!(
        find(&c, "default", "Super+Shift+e").unwrap().text,
        "session-dialog"
    );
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
                floating: false,
                command: "firefox".into(),
                workspace: Some(2)
            },
            Startup {
                floating: false,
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
fn xwayland_is_on_unless_turned_off() {
    assert!(Config::default().xwayland.enabled);
    let c = Config::parse("[xwayland]\nenabled = false\n").unwrap();
    assert!(!c.xwayland.enabled);
    assert!(Config::parse("[xwayland]\nscale = 2\n").is_err());
}

#[test]
fn sections_not_built_yet_warn() {
    let c = Config::parse("[agent]\nenabled = true\n").unwrap();
    assert_eq!(
        c.warnings,
        ["`[agent]` is not supported yet and is ignored"]
    );
}

#[test]
fn outputs_inputs_and_workspace_outputs() {
    let c = Config::parse(
        "[output.\"DP-1\"]\nmode = \"2560x1440@144\"\nscale = 1.5\nposition = [0, 0]\n\
         transform = \"90\"\nprimary = true\n\
         [output.\"*\"]\nscale = 1\nadaptive-sync = true\n\
         [workspace]\noutput = { 1 = \"DP-1\", 9 = \"Dell Inc. U2720Q ABC\" }\n\
         [input.\"type:touchpad\"]\ntap = false\naccel-profile = \"flat\"\naccel-speed = -0.5\n",
    )
    .unwrap();
    assert_eq!(c.outputs.len(), 2);
    let dp = c.outputs.iter().find(|r| r.pattern == "DP-1").unwrap();
    assert_eq!(
        dp.settings,
        OutputSettings {
            mode: Some(ModeSpec::Exact {
                width: 2560,
                height: 1440,
                refresh: 144_000
            }),
            scale: Some(1.5),
            position: Some((0, 0)),
            transform: Some(Transform::R90),
            enabled: None,
            primary: Some(true),
        }
    );
    assert_eq!(dp.line, Some(1));
    assert_eq!(
        c.tree.workspaces.get(&9).map(|w| w.outputs[0].as_str()),
        Some("Dell Inc. U2720Q ABC")
    );
    assert_eq!(c.inputs[0].pattern, "type:touchpad");
    assert_eq!(c.inputs[0].settings.tap, Some(false));
    assert_eq!(c.inputs[0].settings.accel_speed, Some(-0.5));
    assert_eq!(
        c.warnings,
        ["`[output.\"*\"] adaptive-sync` is not supported yet and is ignored"]
    );

    assert_eq!(
        err("[output.\"DP-1\"]\nscale = 5\n"),
        "line 2: scale must be from 1 to 4, got 5"
    );
    assert!(err("[output.\"DP-1\"]\nmode = \"big\"\n").starts_with("line 2: bad mode `big`"));
    assert!(err("[output.\"DP-1\"]\ntransform = \"45\"\n").starts_with("line 2: bad transform"));
    assert_eq!(
        err("[output.\"DP-1\"]\nposition = [1]\n"),
        "line 2: position must be [x, y] in logical pixels"
    );
    assert!(err("[output.\"DP-1\"]\nsize = 3\n").starts_with("line 2:"));
    assert!(
        err("[workspace]\noutput = { 11 = \"DP-1\" }\n")
            .starts_with("line 2: workspace output: `11` is not a workspace")
    );
    assert_eq!(
        err("[input.\"x\"]\naccel-speed = 2.0\n"),
        "line 2: accel-speed must be from -1 to 1, got 2"
    );
    assert!(err("[input.\"type:mouse\"]\ntap = true\n").contains("unknown device type `mouse`"));
    assert!(err("[input.\"x\"]\naccel-profile = \"fast\"\n").starts_with("line 2:"));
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

// ---- [bar] ----------------------------------------------------------------

#[test]
fn bar_defaults() {
    let b = Config::default().bar;
    assert!(b.enabled);
    assert_eq!(b.position, Position::Top);
    assert_eq!(b.height, 26);
    assert_eq!(b.font, Font::parse("sans 10").unwrap());
    assert_eq!(b.command, "ri3-status");
    assert_eq!(
        b.blocks,
        [
            Block::Network,
            Block::Volume,
            Block::Battery,
            Block::Clock {
                format: "%a %d %b %H:%M".into()
            }
        ]
    );
}

#[test]
fn bar_every_key() {
    let c = Config::parse(
        r#"
[bar]
enabled = false
position = "bottom"
height = 30
font = "JetBrains Mono 11.5"
command = "/opt/bar"

[[bar.blocks]]
type = "command"
command = "date +%s"
interval = 60
on-click = "foot"

[[bar.blocks]]
type = "clock"
format = "%H:%M:%S"
"#,
    )
    .unwrap();
    let b = c.bar;
    assert!(!b.enabled);
    assert_eq!(b.position, Position::Bottom);
    assert_eq!(b.height, 30);
    assert_eq!(b.font.family, "JetBrains Mono");
    assert!((b.font.size - 11.5).abs() < f32::EPSILON);
    assert_eq!(b.command, "/opt/bar");
    assert_eq!(
        b.blocks,
        [
            Block::Command {
                command: "date +%s".into(),
                interval: 60,
                on_click: Some("foot".into())
            },
            Block::Clock {
                format: "%H:%M:%S".into()
            }
        ]
    );
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
}

#[test]
fn bar_command_block_defaults_and_empty_block_list() {
    let c = Config::parse("[bar]\nblocks = [{ type = \"command\", command = \"x\" }]\n").unwrap();
    assert_eq!(
        c.bar.blocks,
        [Block::Command {
            command: "x".into(),
            interval: 5,
            on_click: None
        }]
    );
    let c = Config::parse("[bar]\nblocks = []\n").unwrap();
    assert!(c.bar.blocks.is_empty());
}

#[test]
fn bar_font_parsing() {
    let f = Font::parse("  Noto Sans Mono 9 ").unwrap();
    assert_eq!(f.family, "Noto Sans Mono");
    assert!((f.size - 9.0).abs() < f32::EPSILON);
    assert!(
        Font::parse("sans")
            .unwrap_err()
            .contains("needs a family and a size")
    );
    assert!(Font::parse("sans big").unwrap_err().contains("not a size"));
    assert!(Font::parse("sans 5").unwrap_err().contains("from 6 to 32"));
    assert!(Font::parse("sans 33").unwrap_err().contains("from 6 to 32"));
    assert!(Font::parse(" 10").is_err());
}

#[test]
fn bar_errors_have_lines() {
    assert_eq!(
        err("[bar]\nheight = 10\n"),
        "line 2: bar height must be from 16 to 64 pixels, got 10"
    );
    assert_eq!(
        err("[bar]\n\nfont = \"sans 40\"\n"),
        "line 3: font `sans 40`: the size must be from 6 to 32 points"
    );
    assert!(err("[bar]\nposition = \"left\"\n").starts_with("line 2:"));
    assert!(err("[bar]\ncolour = 1\n").starts_with("line 2:"));
    assert_eq!(
        err("[bar]\ncommand = \" \"\n"),
        "line 2: the bar `command` is empty"
    );
    assert_eq!(
        err("[[bar.blocks]]\ntype = \"weather\"\n"),
        "line 1: unknown block type `weather`; use clock, battery, network, volume or command"
    );
    assert_eq!(
        err("[[bar.blocks]]\ntype = \"battery\"\nformat = \"%H\"\n"),
        "line 1: a `battery` block has no `format`"
    );
    assert_eq!(
        err("[[bar.blocks]]\ntype = \"command\"\n"),
        "line 1: a `command` block needs a `command`"
    );
    assert_eq!(
        err("[[bar.blocks]]\ntype = \"command\"\ncommand = \"x\"\ninterval = 0\n"),
        "line 1: `interval` must be at least 1 second, got 0"
    );
}

#[test]
fn bar_font_taller_than_the_bar_warns() {
    let c = Config::parse("[bar]\nheight = 16\nfont = \"sans 20\"\n").unwrap();
    assert_eq!(
        c.warnings,
        ["the bar font `sans 20` is taller than the bar (16 pixels); text will be cut"]
    );
}

#[test]
fn bar_round_trips_through_json() {
    let b = Config::parse("[bar]\nblocks = [{ type = \"command\", command = \"x\", on-click = \"y\" }, { type = \"battery\" }]\n")
        .unwrap()
        .bar;
    let json = serde_json::to_value(&b).unwrap();
    assert_eq!(json["blocks"][0]["on-click"], "y");
    assert_eq!(json["blocks"][1]["type"], "battery");
    assert_eq!(json["position"], "top");
    assert_eq!(json["font"]["family"], "sans");
    let back: Bar = serde_json::from_value(json).unwrap();
    assert_eq!(back, b);
}

#[test]
fn sound_step_default_range_and_errors() {
    assert_eq!(Config::default().sound.step, 5);
    let c = Config::parse("[sound]\nstep = 25\n").unwrap();
    assert_eq!(c.sound, Sound { step: 25 });
    assert_eq!(
        err("[sound]\nstep = 0\n"),
        "line 2: sound step must be from 1 to 25 percent, got 0"
    );
    assert_eq!(
        err("[sound]\n\nstep = 26\n"),
        "line 3: sound step must be from 1 to 25 percent, got 26"
    );
    assert!(err("[sound]\nvolume = 3\n").starts_with("line 2:"));
}

#[test]
fn network_and_volume_blocks() {
    let d = Config::default().bar.blocks;
    assert_eq!(d[..2], [Block::Network, Block::Volume]);
    let c =
        Config::parse("[[bar.blocks]]\ntype = \"volume\"\n[[bar.blocks]]\ntype = \"network\"\n")
            .unwrap();
    assert_eq!(c.bar.blocks, [Block::Volume, Block::Network]);
    assert_eq!(
        err("[[bar.blocks]]\ntype = \"volume\"\ncommand = \"x\"\n"),
        "line 1: a `volume` block has no `command`"
    );
}

#[test]
fn runner_terminal_and_mod_d() {
    let c = Config::default();
    assert_eq!(c.runner.terminal, "foot");
    assert!(
        c.bindings(DEFAULT_MODE)
            .iter()
            .any(|b| b.combo.to_string() == "Super+d" && b.text == "runner")
    );
    assert!(
        c.bindings(DEFAULT_MODE)
            .iter()
            .any(|b| b.combo.to_string() == "Super+Shift+p" && b.text == "command-panel")
    );
    let c = Config::parse("[runner]\nterminal = \"alacritty -e\"\n").unwrap();
    assert_eq!(c.runner.terminal, "alacritty -e");
    assert_eq!(
        err("[runner]\n\nterminal = \"  \"\n"),
        "line 3: runner terminal must not be empty; use a command such as \"foot\""
    );
    assert!(err("[runner]\nfont = \"x\"\n").starts_with("line 2:"));
}

#[test]
fn lock_and_idle_sections() {
    use std::time::Duration;
    let c = Config::default();
    assert_eq!(c.lock.command, "ri3-lock");
    assert!(c.lock.before_sleep);
    assert_eq!(c.idle.lock, Some(Duration::from_secs(300)));
    assert_eq!(c.idle.screens_off, Some(Duration::from_secs(600)));
    assert!(
        c.bindings(DEFAULT_MODE)
            .iter()
            .any(|b| b.combo.to_string() == "Super+Ctrl+l" && b.text == "lock")
    );
    let c = Config::parse(
        "[lock]\ncommand = \"swaylock -f\"\nbefore-sleep = false\n\
         [idle]\nlock = 0\nscreens-off = 120\n",
    )
    .unwrap();
    assert_eq!(c.lock.command, "swaylock -f");
    assert!(!c.lock.before_sleep);
    assert_eq!(c.idle.lock, None);
    assert_eq!(c.idle.screens_off, Some(Duration::from_secs(120)));
    assert!(c.warnings.is_empty());
    assert_eq!(
        err("[lock]\ncommand = \"\"\n"),
        "line 2: lock command must not be empty; use a locker such as \"ri3-lock\""
    );
    assert_eq!(
        err("[idle]\n\nlock = -1\n"),
        "line 3: idle lock must be from 0 to 86400 seconds, got -1"
    );
    assert_eq!(
        err("[idle]\nscreens-off = 90000\n"),
        "line 2: idle screens-off must be from 0 to 86400 seconds, got 90000"
    );
    assert!(err("[idle]\ndim = 3\n").starts_with("line 2:"));
}

// ---- host file --------------------------------------------------------------

fn with_host(config: &str, host: &str) -> Result<Config, ConfigError> {
    Config::parse_with_host(config, Some((Path::new("/h/hosts/laptop.toml"), host)))
}

#[test]
fn host_file_values_win_key_by_key() {
    let c = with_host(
        "[keyboard]\nlayout = \"de\"\nrepeat-delay = 200\n\
         [output.\"eDP-1\"]\nscale = 1.5\nposition = [0, 0]\n\
         [workspace]\noutput = { 1 = \"HDMI-A-1\", 2 = \"HDMI-A-1\" }\n\
         [input.\"type:touchpad\"]\ntap = true\n",
        "[keyboard]\nlayout = \"us\"\n\
         [output.\"eDP-1\"]\nscale = 2.0\n\
         [workspace]\noutput = { 2 = \"eDP-1\" }\n\
         [input.\"SynPS/2 Synaptics TouchPad\"]\nnatural-scroll = true\n",
    )
    .unwrap();
    assert_eq!(c.keyboard.layout, "us");
    assert_eq!(c.keyboard.repeat_delay, 200);
    let edp = c.outputs.iter().find(|o| o.pattern == "eDP-1").unwrap();
    assert_eq!(edp.settings.scale, Some(2.0));
    assert_eq!(edp.settings.position, Some((0, 0)));
    assert_eq!(c.tree.workspaces[&1].outputs, ["HDMI-A-1"]);
    assert_eq!(c.tree.workspaces[&2].outputs, ["eDP-1"]);
    assert_eq!(c.inputs.len(), 2);
}

#[test]
fn host_file_bindings_add_and_replace_with_the_config_mod() {
    let c = with_host(
        "[keys]\nmod = \"Alt\"\n[keys.bindings]\n\"Mod+x\" = \"kill\"\n\"Mod+y\" = \"exit\"\n",
        "[keys.bindings]\n\"Mod+y\" = \"reload\"\n\"Mod+z\" = \"exec foot\"\n",
    )
    .unwrap();
    assert_eq!(find(&c, "default", "Alt+x").unwrap().text, "kill");
    let y = find(&c, "default", "Alt+y").unwrap();
    assert_eq!(y.text, "reload");
    assert_eq!(y.line, Some(2));
    assert_eq!(y.file.as_deref(), Some(Path::new("/h/hosts/laptop.toml")));
    let x = find(&c, "default", "Alt+x").unwrap();
    assert_eq!((x.line, x.file.as_deref()), (Some(4), None));
    assert!(find(&c, "default", "Alt+z").is_some());
}

#[test]
fn host_file_startup_runs_after_the_config() {
    let c = with_host(
        "[[startup]]\ncommand = \"a\"\n[[startup]]\ncommand = \"b\"\n",
        "[[startup]]\ncommand = \"c\"\n",
    )
    .unwrap();
    let names: Vec<&str> = c.startup.iter().map(|s| s.command.as_str()).collect();
    assert_eq!(names, ["a", "b", "c"]);
    let only_host = with_host("", "[[startup]]\ncommand = \"c\"\n").unwrap();
    assert_eq!(only_host.startup.len(), 1);
}

#[test]
fn host_file_errors_name_the_file_and_line() {
    let e = with_host(
        "[keyboard]\nlayout = \"de\"\n",
        "\n[keyboard]\nlayot = \"us\"\n",
    )
    .unwrap_err();
    assert_eq!(e.line, Some(3));
    assert_eq!(e.file.as_deref(), Some(Path::new("/h/hosts/laptop.toml")));
    assert!(
        e.to_string().starts_with("/h/hosts/laptop.toml: line 3:"),
        "{e}"
    );

    let e = with_host("", "[keys.bindings]\n\"Mod+x\" = \"fly\"\n").unwrap_err();
    assert_eq!((e.line, e.file.is_some()), (Some(2), true));

    let e = with_host("[keys\n", "").unwrap_err();
    assert_eq!((e.line, e.file), (Some(1), None));

    let e = with_host("a = 1\n", "[x\n").unwrap_err();
    assert_eq!(e.file.as_deref(), Some(Path::new("/h/hosts/laptop.toml")));
    assert_eq!(e.line, Some(1));

    // The config's errors stay in the config.
    let e = with_host("x = 1\n", "").unwrap_err();
    assert_eq!((e.line, e.file), (Some(1), None));
}

#[test]
fn host_file_warnings_name_the_file() {
    let c = with_host("", "\n[[startup]]\ncommand = \"a\"\ndelay = 3\n").unwrap();
    assert!(
        c.warnings
            .iter()
            .any(|w| w.starts_with("/h/hosts/laptop.toml: line 2:")),
        "{:?}",
        c.warnings
    );
}

#[test]
fn host_file_loads_next_to_the_config() {
    let dir = std::env::temp_dir().join(format!("ri3-host-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("hosts")).unwrap();
    let path = dir.join("config");
    std::fs::write(&path, "[keyboard]\nlayout = \"de\"\n").unwrap();
    // Missing host file: the config alone.
    assert_eq!(
        Config::load_for_host(&path, Some("a"))
            .unwrap()
            .keyboard
            .layout,
        "de"
    );
    std::fs::write(dir.join("hosts/a.toml"), "[keyboard]\nlayout = \"fr\"\n").unwrap();
    std::fs::write(dir.join("hosts/b.toml"), "[keyboard]\nlayout = \"it\"\n").unwrap();
    assert_eq!(
        Config::load_for_host(&path, Some("a"))
            .unwrap()
            .keyboard
            .layout,
        "fr"
    );
    assert_eq!(
        Config::load_for_host(&path, Some("b"))
            .unwrap()
            .keyboard
            .layout,
        "it"
    );
    assert_eq!(
        Config::load_for_host(&path, None).unwrap().keyboard.layout,
        "de"
    );
    // A host file without a config.
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        Config::load_for_host(&path, Some("a"))
            .unwrap()
            .keyboard
            .layout,
        "fr"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn host_names() {
    assert_eq!(host::short_host_name("laptop.example.org\n"), "laptop");
    assert!(host::valid_host_name("my-laptop_2"));
    assert!(!host::valid_host_name(""));
    assert!(!host::valid_host_name("a b"));
    assert!(!host::valid_host_name("../x"));
    assert_eq!(
        host::host_path(Path::new("/c/ri3/config"), "a"),
        Path::new("/c/ri3/hosts/a.toml")
    );
}

#[test]
fn screenshot_section_and_keys() {
    let c = Config::parse("").unwrap();
    assert_eq!(c.screenshot, crate::screenshot::Files::default());
    let c = Config::parse("[screenshot]\ndirectory = \"~/shots\"\nname = \"%H\"\n").unwrap();
    assert_eq!(c.screenshot.directory.as_deref(), Some("~/shots"));
    assert_eq!(c.screenshot.name, "%H");
    for (bad, line) in [
        ("directory = \"shots\"", "absolute"),
        ("name = \"\"", "empty"),
        ("name = \"a/b\"", "must not contain `/`"),
        ("name = \"%Q\"", "not a time format"),
    ] {
        let e = Config::parse(&format!("[screenshot]\n{bad}\n")).unwrap_err();
        assert_eq!(e.line, Some(2));
        assert!(e.message.contains(line), "{e}");
    }
    assert!(Config::parse("[screenshot]\nquality = 1\n").is_err());

    // The keys are bindings like any other.
    let text = "[keys.bindings]\n\"Print\" = \"screenshot area --both\"\n\"Alt+Print\" = \"\"\n";
    let c = Config::parse(text).unwrap();
    let key = |k: &str| {
        let combo = KeyCombo::parse(k, c.modifier).unwrap();
        c.bindings(DEFAULT_MODE)
            .iter()
            .find(|b| b.combo == combo)
            .map(|b| b.text.clone())
    };
    assert_eq!(key("Print").as_deref(), Some("screenshot area --both"));
    assert_eq!(key("Alt+Print"), None);
    assert_eq!(key("Mod+Shift+s").as_deref(), Some("screenshot area"));
}

#[test]
fn notices_section() {
    let c = Config::parse("").unwrap();
    assert_eq!(c.notices, Notices::default());
    let c = Config::parse("[notices]\nenabled = false\ntimeout = 10\n").unwrap();
    assert!(!c.notices.enabled);
    assert_eq!(c.notices.timeout, std::time::Duration::from_secs(10));
    let e = Config::parse("[notices]\ntimeout = 0\n").unwrap_err();
    assert_eq!(e.line, Some(2));
    assert!(e.message.contains("from 1 to 600"), "{e}");
    assert!(Config::parse("[notices]\nloud = true\n").is_err());
}

#[test]
fn windows_floating_and_rules_load() {
    use crate::rules::NewWindow;
    use crate::tree::{BorderStyle, HideEdgeBorders, Length, MouseWarping, Position};
    let c = Config::parse(
        r#"
[windows]
border = "normal"
floating-border = "none"
hide-edge-borders = "smart"
mouse-warping = "none"

[floating]
size = ["60%", 400]
min-size = [200, 120]
max-size = ["90%", "90%"]
step = 40
dialogs = false
dialog-border = "pixel"

[[window]]
app-id = "^pavucontrol$"
floating = true
size = [800, 500]

[[window]]
title = "Picture-in-Picture"
position = ["100%", 0]
border = "none"
workspace = 2
focus = true

[[startup]]
command = "foot -e htop"
floating = true
"#,
    )
    .unwrap();
    assert_eq!(c.tree.border, BorderStyle::Normal);
    assert_eq!(c.tree.floating_border, BorderStyle::None);
    assert_eq!(c.tree.hide_edge_borders, HideEdgeBorders::Smart);
    assert_eq!(c.tree.mouse_warping, MouseWarping::None);
    assert_eq!(c.tree.floating_step, 40);
    let f = c.tree.floating;
    assert_eq!(f.size, Some([Length::Percent(60), Length::Px(400)]));
    assert_eq!(f.min_size, [Length::Px(200), Length::Px(120)]);
    assert_eq!(f.max_size, [Length::Percent(90), Length::Percent(90)]);
    assert!(!f.dialogs);
    assert_eq!(f.dialog_border, BorderStyle::Pixel);
    assert_eq!(c.rules.len(), 2);
    let pip = &c.rules[1].actions;
    assert_eq!(
        pip.position,
        Some(Position::At([Length::Percent(100), Length::Px(0)]))
    );
    assert_eq!(pip.border, Some(BorderStyle::None));
    assert_eq!((pip.workspace, pip.focus), (Some(2), Some(true)));
    let w = NewWindow {
        app_id: "pavucontrol",
        ..NewWindow::default()
    };
    assert!(c.rules[0].matches(&w));
    assert!(c.startup[0].floating);
    assert!(
        !c.warnings.iter().any(|w| w.contains("floating")),
        "{:?}",
        c.warnings
    );
    // Defaults.
    let d = Config::default();
    assert_eq!(d.tree.border, BorderStyle::Pixel);
    assert_eq!(d.tree.floating_border, BorderStyle::Normal);
    assert_eq!(d.tree.mouse_warping, MouseWarping::Output);
    assert_eq!(d.tree.floating.dialog_border, BorderStyle::None);
    assert!(d.rules.is_empty());
}

#[test]
fn windows_floating_and_rule_errors_have_lines() {
    assert_eq!(
        err("[windows]\nborder = \"thick\"\n"),
        "line 2: unknown border `thick`; use normal, pixel or none"
    );
    assert!(
        err("[windows]\nhide-edge-borders = \"vertical\"\n")
            .starts_with("line 2: unknown hide-edge-borders")
    );
    assert_eq!(
        err("[windows]\nmouse-warping = \"container\"\n"),
        "line 2: unknown mouse-warping `container`; use output or none"
    );
    assert_eq!(
        err("[floating]\ndialog-border = \"thin\"\n"),
        "line 2: unknown dialog-border `thin`; use normal, pixel or none"
    );
    assert_eq!(
        err("[floating]\nmin-size = [500, 100]\nmax-size = [400, 400]\n"),
        "line 2: `min-size` is larger than `max-size`"
    );
    assert!(err("[floating]\nsize = [100]\n").starts_with("line 2: `size`: needs two values"));
    assert!(err("[floating]\nsize = [\"0%\", 10]\n").starts_with("line 2: `size`: `0%`"));
    assert!(err("[floating]\nsize = [0, 10]\n").starts_with("line 2: `size`: 0 pixels"));
    assert!(err("[floating]\nstep = 0\n").starts_with("line 2: floating step must be"));
    assert!(
        err("[[window]]\nfloating = true\n")
            .starts_with("line 1: a `[[window]]` rule needs `app-id`")
    );
    assert!(
        err("[[window]]\napp-id = \"(\"\n").starts_with("line 2: invalid regular expression `(`")
    );
    assert!(
        err("[[window]]\napp-id = \"x\"\nworkspace = 0\n").starts_with("line 3: workspace must be")
    );
    assert!(
        err("[[window]]\napp-id = \"x\"\nposition = \"middle\"\n")
            .starts_with("line 3: unknown position `middle`")
    );
    assert!(
        err("[[window]]\napp-id = \"x\"\nsticky = true\n")
            .starts_with("line 3: unknown field `sticky`")
    );
}

#[test]
fn workspace_tables_load() {
    let c = Config::parse(
        "[workspace]\nauto-back-and-forth = true\n\
         [workspace.1]\nname = \"term\"\nicon = \"\u{f120}\"\npersistent = true\n\
         [workspace.2]\nname = \"web\"\nlayout = \"tabbed\"\n\
         [workspace.9]\noutput = [\"HDMI-A-1\", \"eDP-1\"]\nlabel = \"{icon}\"\n\
         [bar.workspaces]\nlabel = \"{num} {icon} {name}\"\nmin-width = 28\n",
    )
    .unwrap();
    assert!(c.tree.auto_back_and_forth);
    let ws = &c.tree.workspaces;
    assert_eq!(
        (ws[&1].name.as_str(), ws[&1].icon.as_str()),
        ("term", "\u{f120}")
    );
    assert_eq!(ws[&2].layout, Some(crate::tree::Layout::Tabbed));
    assert_eq!(ws[&9].outputs, ["HDMI-A-1", "eDP-1"]);
    let bar = &c.bar.workspaces;
    assert_eq!(bar.min_width, 28);
    assert!(bar.each[&1].persistent && !bar.each[&2].persistent);
    assert_eq!(bar.label_of(1), "1 \u{f120} term");
    assert_eq!(bar.label_of(2), "2 web");
    assert_eq!(bar.label_of(4), "4");
    assert_eq!(bar.label_of(9), "9");
    // The bar reads it back from JSON with number keys.
    let json = serde_json::to_value(&c.bar).unwrap();
    assert_eq!(json["workspaces"]["each"]["9"]["output"][1], "eDP-1");
    let back: Bar = serde_json::from_value(json).unwrap();
    assert_eq!(back, c.bar);
    // Defaults.
    let d = Config::parse("").unwrap();
    assert!(d.tree.workspaces.is_empty());
    assert_eq!(d.bar.workspaces.label, "{num}: {name}");
}

#[test]
fn workspace_table_errors_have_their_line() {
    assert_eq!(
        err("[workspace]\nnames = { 1 = \"web\" }\n"),
        "line 2: `[workspace] names` is not a key; give each workspace a table, as in \
         `[workspace.2]` with `name = \"web\"` and `icon = \"…\"`"
    );
    assert!(err("[workspace.11]\nname = \"x\"\n").starts_with("line 1: `[workspace.11]`"));
    assert!(err("[workspace]\nfoo = 1\n").contains("unknown key `foo`"));
    assert!(err("\n[workspace.2]\nlayout = \"grid\"\n").starts_with("line 3:"));
    assert!(err("[workspace.2]\nname = \"a\"\ncolour = 1\n").contains("colour"));
    assert!(
        err("[workspace.2]\n\nname = \"012345678901234567890123456789012\"\n")
            .starts_with("line 3:")
    );
    assert!(err("[workspace.2]\nicon = \"abcde\"\n").contains("at most 4"));
    assert!(err("[workspace.2]\nlabel = \"{title}\"\n").contains("{title}"));
    assert!(err("[workspace.2]\noutput = []\n").contains("needs an output"));
    assert!(
        err("[workspace]\noutput = { 2 = \"DP-1\" }\n[workspace.2]\noutput = \"eDP-1\"\n")
            .contains("both")
    );
    assert!(err("[bar.workspaces]\nlabel = \"web\"\n").contains("none of"));
    assert!(err("[bar.workspaces]\nmin-width = 500\n").starts_with("line 2:"));
}

#[test]
fn host_file_workspace_tables_merge_key_by_key() {
    let c = with_host(
        "[workspace.9]\nname = \"chat\"\noutput = \"eDP-1\"\n",
        "[workspace.9]\noutput = \"HDMI-A-1\"\n",
    )
    .unwrap();
    assert_eq!(c.tree.workspaces[&9].name, "chat");
    assert_eq!(c.tree.workspaces[&9].outputs, ["HDMI-A-1"]);
    let e = with_host("", "[workspace.9]\nlayout = \"grid\"\n").unwrap_err();
    assert_eq!(e.line, Some(2));
    assert!(e.file.is_some());
}

#[test]
fn the_old_config_name_is_renamed_once() {
    let dir = std::env::temp_dir().join(format!("ri3-rename-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(FILE_NAME);
    let old = dir.join(OLD_FILE_NAME);
    // Nothing there: nothing to do.
    assert_eq!(rename_old(&path), Ok(None));
    std::fs::write(&old, "[keys]\nmod = \"Alt\"\n").unwrap();
    assert_eq!(rename_old(&path), Ok(Some(old.clone())));
    assert!(!old.exists());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[keys]\nmod = \"Alt\"\n"
    );
    // Both there: the new one wins, the old one stays.
    std::fs::write(&old, "old").unwrap();
    assert_eq!(rename_old(&path), Ok(None));
    assert_eq!(std::fs::read_to_string(&old).unwrap(), "old");
    // Another name (`--config`) is left alone.
    std::fs::remove_file(&path).unwrap();
    assert_eq!(rename_old(&dir.join("mine.toml")), Ok(None));
    assert!(old.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}
