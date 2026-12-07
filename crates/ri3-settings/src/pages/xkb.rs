//! The XKB layouts and variants the system knows, from `evdev.lst`, for
//! the Input page's layout search.

/// Where XKB lists its layouts.
const LIST: &str = "/usr/share/X11/xkb/rules/evdev.lst";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Such as `de`.
    pub name: String,
    /// Such as `German`.
    pub description: String,
    /// `(variant, description)`, such as `("nodeadkeys", "German (no dead keys)")`.
    pub variants: Vec<(String, String)>,
}

/// The layouts on this system; empty if the list cannot be read.
pub fn load() -> Vec<Layout> {
    std::fs::read_to_string(LIST)
        .map(|t| parse(&t))
        .unwrap_or_default()
}

/// Reads the `! layout` and `! variant` sections.
pub fn parse(text: &str) -> Vec<Layout> {
    let mut layouts: Vec<Layout> = Vec::new();
    let mut section = "";
    for line in text.lines() {
        if let Some(name) = line.strip_prefix('!') {
            section = name.trim();
            continue;
        }
        let line = line.trim();
        let Some((name, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim();
        match section {
            "layout" => layouts.push(Layout {
                name: name.to_owned(),
                description: rest.to_owned(),
                variants: Vec::new(),
            }),
            "variant" => {
                let Some((layout, description)) = rest.split_once(':') else {
                    continue;
                };
                if let Some(l) = layouts.iter_mut().find(|l| l.name == layout) {
                    l.variants
                        .push((name.to_owned(), description.trim().to_owned()));
                }
            }
            _ => {}
        }
    }
    layouts
}

/// Layouts whose name or description contains `query`, any case; at most
/// `max`, names that start with it first.
pub fn search<'a>(layouts: &'a [Layout], query: &str, max: usize) -> Vec<&'a Layout> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<&Layout> = layouts
        .iter()
        .filter(|l| l.name.to_lowercase().contains(&q) || l.description.to_lowercase().contains(&q))
        .collect();
    found.sort_by_key(|l| {
        (
            !l.name.to_lowercase().starts_with(&q),
            !l.description.to_lowercase().starts_with(&q),
        )
    });
    found.truncate(max);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const LST: &str = "\
! model
  pc105           Generic 105-key PC

! layout
  us              English (US)
  de              German
  ru              Russian

! variant
  nodeadkeys      de: German (no dead keys)
  phonetic        ru: Russian (phonetic)
  dvorak          us: English (Dvorak)

! option
  grp                  Switching to another layout
";

    #[test]
    fn layouts_and_their_variants() {
        let l = parse(LST);
        assert_eq!(l.len(), 3);
        assert_eq!(l[1].name, "de");
        assert_eq!(l[1].description, "German");
        assert_eq!(
            l[1].variants,
            vec![("nodeadkeys".to_owned(), "German (no dead keys)".to_owned())]
        );
        assert_eq!(l[0].variants[0].0, "dvorak");
    }

    #[test]
    fn search_by_name_or_description() {
        let l = parse(LST);
        let names = |q: &str| {
            search(&l, q, 5)
                .iter()
                .map(|l| l.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("ger"), vec!["de"]);
        assert_eq!(names("RU"), vec!["ru"]);
        // Starting with the query comes first: `us` before `ru` (Russian).
        assert_eq!(names("us"), vec!["us", "ru"]);
        assert!(names(" ").is_empty());
    }
}
