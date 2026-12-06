//! The `Exec` key: splitting it into words and replacing field codes as
//! the Desktop Entry Specification says, and quoting words for `sh`.

use std::path::Path;

/// Splits an `Exec` value, already unescaped as a string, into words:
/// spaces separate them, double quotes group them, and inside quotes a
/// backslash escapes `"`, `` ` ``, `$` and `\`.
pub fn split(exec: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    // A word has started, perhaps as an empty `""`.
    let mut started = false;
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' => quoted = false,
                '\\' => match chars.next() {
                    Some(e @ ('"' | '`' | '$' | '\\')) => word.push(e),
                    Some(other) => {
                        word.push('\\');
                        word.push(other);
                    }
                    None => return Err("`Exec` ends inside quotes".into()),
                },
                c => word.push(c),
            }
            continue;
        }
        match c {
            ' ' | '\t' | '\n' => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '"' => {
                quoted = true;
                started = true;
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err("`Exec` has a quote that is not closed".into());
    }
    if started {
        words.push(word);
    }
    if words.is_empty() {
        return Err("`Exec` is empty".into());
    }
    Ok(words)
}

/// What field codes stand for when the runner starts an application:
/// no files or URLs.
pub struct Fields<'a> {
    pub icon: Option<&'a str>,
    /// The name, translated (`%c`).
    pub name: &'a str,
    /// The `.desktop` file (`%k`).
    pub file: &'a Path,
}

/// Replaces the field codes in `words`: `%f %F %u %U` and the deprecated
/// `%d %D %n %N %v %m` are removed, `%i` becomes `--icon <Icon>`, `%c`
/// the name, `%k` the file, `%%` a `%`. An unknown code is an error.
pub fn expand(words: Vec<String>, fields: &Fields) -> Result<Vec<String>, String> {
    const REMOVED: &[char] = &['f', 'F', 'u', 'U', 'd', 'D', 'n', 'N', 'v', 'm'];
    let mut out = Vec::with_capacity(words.len());
    for word in words {
        match word.as_str() {
            "%i" => {
                if let Some(icon) = fields.icon {
                    out.push("--icon".to_owned());
                    out.push(icon.to_owned());
                }
                continue;
            }
            w if w.len() == 2 && w.starts_with('%') && w.ends_with(REMOVED) => continue,
            _ => {}
        }
        let mut expanded = String::with_capacity(word.len());
        let mut chars = word.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                expanded.push(c);
                continue;
            }
            match chars.next() {
                Some('%') => expanded.push('%'),
                Some('c') => expanded.push_str(fields.name),
                Some('k') => expanded.push_str(&fields.file.to_string_lossy()),
                Some('i') => {}
                Some(c) if REMOVED.contains(&c) => {}
                Some(c) => return Err(format!("unknown field code `%{c}` in `Exec`")),
                None => return Err("`Exec` ends in a lone `%`".into()),
            }
        }
        out.push(expanded);
    }
    if out.is_empty() {
        return Err("`Exec` has no program".into());
    }
    Ok(out)
}

/// `word` quoted for `sh`: as it is when it has only safe characters,
/// else in single quotes.
pub fn quote(word: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !word.is_empty() && word.chars().all(safe) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// The `sh` command line for `argv`: after `terminal` when it is given,
/// and in `dir` when it is given.
pub fn command_line(argv: &[String], terminal: Option<&str>, dir: Option<&str>) -> String {
    let mut line = String::new();
    if let Some(dir) = dir {
        line.push_str(&format!("cd {} && ", quote(dir)));
    }
    if let Some(t) = terminal {
        line.push_str(t.trim());
        line.push(' ');
    }
    let words: Vec<String> = argv.iter().map(|w| quote(w)).collect();
    line.push_str(&words.join(" "));
    line
}

/// Whether `program` can be run: an executable file at its path, or in
/// `PATH` when it has no `/`.
pub fn found(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let executable = |p: &Path| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        return executable(Path::new(program));
    }
    if program.is_empty() {
        return false;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|d| executable(&d.join(program)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(exec: &str) -> Vec<String> {
        split(exec).unwrap()
    }

    #[test]
    fn splitting_as_the_spec_says() {
        assert_eq!(words("firefox %u"), ["firefox", "%u"]);
        assert_eq!(
            words(r#""/opt/My App/bin/app"  --flag   %F"#),
            ["/opt/My App/bin/app", "--flag", "%F"]
        );
        // Inside quotes: \" \` \$ \\ are escapes.
        assert_eq!(
            words(r#"sh -c "echo \"\$HOME\" \`x\` a\\b""#),
            ["sh", "-c", r#"echo "$HOME" `x` a\b"#]
        );
        assert_eq!(words(r#"app "" x"#), ["app", "", "x"]);
        assert_eq!(words(r#"a"b c"d"#), ["ab cd"]);
        assert!(split(r#"app "open"#).is_err());
        assert!(split("   ").is_err());
    }

    #[test]
    fn four_backslashes_are_one() {
        // In the file `"\\\\"`; the string escape makes it `"\\"`, the
        // quoting rule `\`.
        let file =
            crate::apps::entry::Entry::parse("[Desktop Entry]\nExec=app \"\\\\\\\\\"\n").unwrap();
        assert_eq!(words(&file.string("Exec").unwrap()), ["app", "\\"]);
    }

    #[test]
    fn field_codes() {
        let fields = Fields {
            icon: Some("firefox"),
            name: "Firefox",
            file: Path::new("/usr/share/applications/firefox.desktop"),
        };
        let x = |exec: &str| expand(words(exec), &fields);
        assert_eq!(
            x("firefox %u --name=%c %i %k 100%%").unwrap(),
            [
                "firefox",
                "--name=Firefox",
                "--icon",
                "firefox",
                "/usr/share/applications/firefox.desktop",
                "100%"
            ]
        );
        assert_eq!(x("app %F %U %d %D %n %N %v %m").unwrap(), ["app"]);
        assert_eq!(x("app --file=%f").unwrap(), ["app", "--file="]);
        assert!(x("app %z").is_err());
        assert!(x("app 5%").is_err());
        assert!(x("%U").is_err());
        let no_icon = Fields {
            icon: None,
            ..fields
        };
        assert_eq!(expand(words("app %i"), &no_icon).unwrap(), ["app"]);
    }

    #[test]
    fn quoting_survives_sh() {
        let argv: Vec<String> = [
            "printf",
            "%s|",
            "plain",
            "two words",
            "it's",
            "$HOME",
            "a;b",
            "\"q\"",
            "`x`",
            "",
            "back\\slash",
            "*",
        ]
        .map(str::to_owned)
        .to_vec();
        let line = command_line(&argv, None, None);
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&line)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "plain|two words|it's|$HOME|a;b|\"q\"|`x`||back\\slash|*|"
        );
        // The line stays one command for ri3.
        let cmds = ri3_core::command::parse(&format!("exec {line}")).unwrap();
        assert_eq!(cmds, [ri3_core::command::Command::Exec(line)]);
    }

    #[test]
    fn terminal_and_working_directory() {
        let argv = vec!["htop".to_owned()];
        assert_eq!(command_line(&argv, Some("foot"), None), "foot htop");
        assert_eq!(
            command_line(&argv, Some("alacritty -e"), Some("/tmp/a b")),
            "cd '/tmp/a b' && alacritty -e htop"
        );
    }

    #[test]
    fn programs_in_path() {
        assert!(found("sh"));
        assert!(found("/bin/sh"));
        assert!(!found("no-such-program-4b7e"));
        assert!(!found("/no/such/program"));
        assert!(!found(""));
    }
}
