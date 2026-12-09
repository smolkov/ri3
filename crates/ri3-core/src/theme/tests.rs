use super::*;
use crate::config::Config;

#[test]
fn hex_and_float() {
    assert_eq!(Rgba::hex(0x5e9ee6), Rgba(0x5e, 0x9e, 0xe6, 255));
    assert_eq!(Rgba(255, 0, 51, 255).to_f32(), [1.0, 0.0, 0.2, 1.0]);
    assert_eq!(Rgba::parse("#5E9EE6"), Some(Rgba::hex(0x5e9ee6)));
    assert_eq!(Rgba::parse("#11223344"), Some(Rgba(0x11, 0x22, 0x33, 0x44)));
    for bad in ["5e9ee6", "#5e9ee", "#5e9eeg", "#+1+2+3", ""] {
        assert_eq!(Rgba::parse(bad), None, "{bad}");
    }
    assert_eq!(Rgba::hex(0x5e9ee6).to_hex(), "#5e9ee6");
    assert_eq!(Rgba(1, 2, 3, 4).to_hex(), "#01020304");
}

#[test]
fn every_builtin_theme_loads_and_is_readable() {
    let names: Vec<&str> = BUILTIN.iter().map(|(n, _)| *n).collect();
    assert_eq!(names.first(), Some(&DEFAULT));
    assert_eq!(names.len(), 12);
    for (name, text) in BUILTIN {
        let mut warnings = Vec::new();
        let layer = parse_file(text, &mut warnings).unwrap();
        assert!(warnings.is_empty(), "{name}: {warnings:?}");
        assert_eq!(layer.palette.len(), 8, "{name} sets every role");
        let p = layer.palette();
        for (what, fg, bg) in [
            ("text on background", p.text, p.background),
            ("text on surface", p.text, p.surface),
            ("text-muted on background", p.text_muted, p.background),
        ] {
            let c = fg.contrast(bg);
            assert!(c >= 4.5, "{name}: {what} is {c:.2}:1");
        }
    }
    let light: Vec<&str> = list(None)
        .into_iter()
        .filter(|e| e.variant == Some(Variant::Light))
        .map(|e| e.name)
        .collect::<Vec<_>>()
        .iter()
        .map(|n| BUILTIN.iter().find(|(b, _)| b == n).unwrap().0)
        .collect();
    assert_eq!(light, ["ri3-light", "flexoki-light", "one-light"]);
    // The default theme's file and the constant agree.
    assert_eq!(load(DEFAULT, None).unwrap().palette(), Theme::RI3_DARK);
}

#[test]
fn the_config_wins_and_roles_fill_in() {
    let c = Config::parse(
        "[theme]\nname = \"nord\"\nfont = \"Inter 11\"\n\
         [theme.palette]\naccent = \"#ff0000\"\n\
         [theme.windows]\nborder-width = 3\nunfocused-border = \"text-muted\"\n\
         [theme.bar]\nbackground = \"#000000\"\ntext = \"accent\"\n",
    )
    .unwrap();
    let r = c.theme.resolve(None, None).unwrap();
    assert_eq!(r.name, "nord");
    assert_eq!(r.variant, Variant::Dark);
    assert_eq!(r.palette.background, Rgba::hex(0x2e3440), "from nord");
    assert_eq!(r.palette.accent, Rgba::hex(0xff0000), "from the config");
    assert_eq!(r.windows.border_width, 3);
    assert_eq!(
        r.windows.focused_border,
        Rgba::hex(0xff0000).mix(r.palette.background, FOCUSED_BORDER_PERCENT),
        "60 % of the config's accent"
    );
    assert_eq!(r.windows.focused_title, Rgba::hex(0xff0000));
    assert_eq!(r.windows.unfocused_border, Rgba::hex(0xa3abba));
    assert_eq!(r.windows.focused_title_text, r.palette.background);
    assert_eq!(r.bar.background, Rgba::hex(0));
    assert_eq!(r.bar.text, Rgba::hex(0xff0000));
    assert_eq!(r.panels, r.palette);
    assert_eq!(r.font.family, "Inter");
    // The bar takes the theme's font unless it has its own.
    assert_eq!(c.bar.font.family, "Inter");
    let c = Config::parse("[theme]\nfont = \"Inter 11\"\n[bar]\nfont = \"mono 9\"\n").unwrap();
    assert_eq!(c.bar.font.family, "mono");
    // Another theme gets the config's tables too.
    let c = Config::parse("[theme.palette]\naccent = \"#ff0000\"\n").unwrap();
    let r = c.theme.resolve(Some("ri3-light"), None).unwrap();
    assert_eq!(r.variant, Variant::Light);
    assert_eq!(r.palette.accent, Rgba::hex(0xff0000));
}

#[test]
fn errors_have_their_line() {
    for (text, line, part) in [
        (
            "[theme.palette]\nacent = \"#000000\"\n",
            2,
            "not a palette role",
        ),
        ("[theme.palette]\naccent = \"text\"\n", 2, "not a colour"),
        ("[theme.windows]\nborder-width = 99\n", 2, "from 0 to 20"),
        ("[theme.windows]\nfocus = \"accent\"\n", 2, "not a key"),
        ("\n[theme.bar]\ntext = \"blue\"\n", 3, "is not a colour"),
        (
            "[theme.windows]\nfocused-border = \"accent 101%\"\n",
            2,
            "`accent 60%`",
        ),
        ("[theme]\nname = \"../x\"\n", 2, "not a theme name"),
        (
            "[theme]\nfont = \"Inter\"\n",
            2,
            "needs a family and a size",
        ),
    ] {
        let e = Config::parse(text).unwrap_err();
        assert_eq!(e.line, Some(line), "{text}");
        assert!(e.message.contains(part), "{text}: {}", e.message);
    }
    let c = Config::parse("[theme.windows]\ntitle-bar = false\n").unwrap();
    assert!(c.warnings[0].contains("not supported yet"));
}

#[test]
fn mixing_a_role_with_the_background() {
    let (a, b) = (Rgba::hex(0x5e9ee6), Rgba::hex(0x1c1f24));
    assert_eq!(a.mix(b, 100), a);
    assert_eq!(a.mix(b, 0), b);
    assert_eq!(a.mix(b, 60), Rgba(0x44, 0x6b, 0x98, 255));
    assert_eq!(a.mix(b, 200), a, "over 100 counts as 100");
    assert_eq!(
        Rgba(0, 0, 0, 255).mix(Rgba(255, 255, 255, 0), 50),
        Rgba(128, 128, 128, 128),
        "rounded, alpha too"
    );

    assert_eq!(
        Value::parse("accent 60%"),
        Some(Value::Mix(Role::Accent, 60))
    );
    assert_eq!(
        Value::parse("text-muted 0%"),
        Some(Value::Mix(Role::TextMuted, 0))
    );
    assert_eq!(Value::Mix(Role::Accent, 60).to_string(), "accent 60%");
    for bad in [
        "accent 101%",
        "accent 60",
        "accent %",
        "accent -5%",
        "accent 6o%",
        "background 50%",
        "#5e9ee6 60%",
        "acent 60%",
    ] {
        assert_eq!(Value::parse(bad), None, "{bad}");
    }

    // The default focused border is softer; the bright one is a role away.
    let r = Resolved::default();
    let p = Theme::RI3_DARK;
    assert_eq!(r.windows.focused_border, Rgba(0x44, 0x6b, 0x98, 255));
    assert_eq!(r.windows.focused_title, p.accent, "titles keep the accent");
    let light = ThemeConfig::default()
        .resolve(Some("ri3-light"), None)
        .unwrap();
    assert_eq!(
        light.windows.focused_border,
        light.palette.accent.mix(light.palette.background, 60)
    );
    let c = Config::parse(
        "[theme.windows]\nfocused-border = \"accent\"\nunfocused-border = \"text 30%\"\n\
         [theme.bar]\nsurface = \"accent 50%\"\n",
    )
    .unwrap();
    let r = c.theme.resolve(None, None).unwrap();
    assert_eq!(r.windows.focused_border, p.accent);
    assert_eq!(r.windows.unfocused_border, p.text.mix(p.background, 30));
    assert_eq!(r.bar.surface, p.accent.mix(p.background, 50));
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ri3-theme-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("themes")).unwrap();
    d
}

#[test]
fn theme_files_the_list_and_a_missing_theme() {
    let d = temp_dir("files");
    let themes = d.join("themes");
    std::fs::write(
        themes.join("paper.toml"),
        "[theme]\nname = \"x\"\n[theme.palette]\nbackground = \"#ffffff\"\ntext = \"#000000\"\n",
    )
    .unwrap();
    std::fs::write(
        themes.join("broken.toml"),
        "[theme.palette]\nacent = \"#000000\"\n",
    )
    .unwrap();
    std::fs::write(themes.join("nord.toml"), "").unwrap();
    std::fs::write(themes.join("bad name.toml"), "").unwrap();
    std::fs::write(themes.join("notes.txt"), "").unwrap();

    let mut warnings = Vec::new();
    let text = std::fs::read_to_string(themes.join("paper.toml")).unwrap();
    let paper = parse_file(&text, &mut warnings).unwrap();
    assert_eq!(warnings.len(), 1, "name is ignored in a theme file");
    // Unset roles come from ri3-dark.
    assert_eq!(paper.palette().accent, Theme::RI3_DARK.accent);

    let l = list(Some(&themes));
    let files: Vec<(&str, bool)> = l
        .iter()
        .skip(BUILTIN.len())
        .map(|e| (e.name.as_str(), e.usable()))
        .collect();
    assert_eq!(files, [("broken", false), ("nord", false), ("paper", true)]);
    let broken = &l[BUILTIN.len()];
    assert!(broken.error.as_deref().unwrap().contains("line 2"));
    assert_eq!(l.last().unwrap().variant, Some(Variant::Light));

    // `next` and `prev` skip broken themes and wrap around.
    assert_eq!(step(&l, "paper", true).as_deref(), Some("ri3-dark"));
    assert_eq!(step(&l, "ri3-dark", false).as_deref(), Some("paper"));
    assert_eq!(step(&l, "tokyo-night", true).as_deref(), Some("paper"));

    let path = d.join("config");
    std::fs::write(&path, "[theme]\nname = \"paper\"\n").unwrap();
    assert_eq!(Config::load(&path).unwrap().theme.name, "paper");
    std::fs::write(&path, "\n[theme]\nname = \"missing\"\n").unwrap();
    let e = Config::load(&path).unwrap_err();
    assert_eq!(e.line, Some(3));
    assert!(e.message.contains("no theme `missing`"), "{}", e.message);
    std::fs::write(&path, "[theme]\nname = \"broken\"\n").unwrap();
    assert!(Config::load(&path).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn toggle_and_resolved_json() {
    let t = ThemeConfig::default();
    assert_eq!(t.toggled(Variant::Dark), "ri3-light");
    assert_eq!(t.toggled(Variant::Light), "ri3-dark");
    let r = Resolved::default();
    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["palette"]["text-muted"], "#8a919c");
    assert_eq!(json["windows"]["border-width"], 2);
    assert_eq!(json["variant"], "dark");
    let back: Resolved = serde_json::from_value(json).unwrap();
    assert_eq!(back, r);
}

#[test]
fn a_written_theme_file_reads_back() {
    let p = load("nord", None).unwrap().palette();
    let text = file_text("copy of nord", &p);
    assert!(text.starts_with("# copy of nord\n"));
    assert_eq!(parse_file(&text, &mut Vec::new()).unwrap().palette(), p);
}
