//! Where outputs go (RFC 0007, `spec/configuration.md#displays`): from
//! the connected outputs and `[output]`, each output's mode, scale,
//! transform, position, whether it is on, and which one is primary. No
//! I/O, so all of it is tested here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::outputs::{Hz, OutputRule, OutputSettings};
use crate::config::{ModeSpec, Transform};
use crate::geometry::Rect;

/// A mode an output offers; refresh in mHz.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
}

impl std::fmt::Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}@{}", self.width, self.height, Hz(self.refresh))
    }
}

/// A connected output, as the backend sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// The connector: `DP-1`, `eDP-1`.
    pub name: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    /// Best first is not required; `preferred` points into it.
    pub modes: Vec<Mode>,
    pub preferred: Option<usize>,
}

impl Head {
    /// `"<make> <model> <serial>"`, what `[output]` can match besides
    /// the connector.
    pub fn match_string(&self) -> String {
        format!("{} {} {}", self.make, self.model, self.serial)
    }

    /// The mode the output reports as best, else the largest.
    pub fn preferred_mode(&self) -> Option<Mode> {
        self.preferred
            .and_then(|i| self.modes.get(i))
            .or_else(|| {
                self.modes
                    .iter()
                    .max_by_key(|m| (m.width * m.height, m.refresh))
            })
            .copied()
    }
}

/// What `get_outputs` tells about a connected output besides the tree.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutputInfo {
    pub name: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    #[serde(rename = "match")]
    pub match_string: String,
    pub enabled: bool,
    pub primary: bool,
    pub scale: f64,
    pub transform: Transform,
    pub current_mode: Option<Mode>,
    pub modes: Vec<Mode>,
    /// The output's own best mode, which `mode = "preferred"` picks.
    pub preferred: Option<Mode>,
}

/// What an output becomes.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub name: String,
    pub enabled: bool,
    pub mode: Mode,
    pub scale: f64,
    pub transform: Transform,
    /// Logical position and size; meaningless when disabled.
    pub rect: Rect,
    pub primary: bool,
}

/// The outcome for every connected output, by connector name, and what
/// was not as the config asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub outputs: BTreeMap<String, Placed>,
    /// Problems fixed on the way: a mode not offered, an overlap.
    /// `reload` turns these into errors.
    pub problems: Vec<String>,
    /// Choices made for the user: several primary, every output off.
    pub warnings: Vec<String>,
}

impl Plan {
    pub fn primary(&self) -> Option<&str> {
        self.outputs
            .values()
            .find(|p| p.primary)
            .map(|p| p.name.as_str())
    }
}

/// Runtime changes from the `output` command, on top of the config,
/// until the next `reload`.
pub type Overrides = BTreeMap<String, OutputSettings>;

/// The settings for `head`: `"*"`, then its connector table, then its
/// make/model/serial table, then the runtime overrides.
pub fn settings_for(rules: &[OutputRule], overrides: &Overrides, head: &Head) -> OutputSettings {
    let full = head.match_string();
    let mut out = OutputSettings::default();
    for pattern in ["*", head.name.as_str(), full.as_str()] {
        for r in rules.iter().filter(|r| r.pattern == pattern) {
            out = out.merged(&r.settings);
        }
    }
    match overrides.get(&head.name) {
        Some(o) => out.merged(o),
        None => out,
    }
}

/// The mode `spec` picks from what `head` offers.
pub fn choose_mode(spec: ModeSpec, head: &Head) -> Result<Mode, String> {
    let offered = || {
        let mut sizes: Vec<String> = head.modes.iter().map(Mode::to_string).collect();
        sizes.dedup();
        sizes.join(", ")
    };
    match spec {
        ModeSpec::Preferred => head
            .preferred_mode()
            .ok_or_else(|| format!("{} offers no modes", head.name)),
        ModeSpec::Size { width, height } => head
            .modes
            .iter()
            .filter(|m| m.width == width && m.height == height)
            .max_by_key(|m| m.refresh)
            .copied()
            .ok_or_else(|| format!("{} has no mode {spec}; it offers {}", head.name, offered())),
        ModeSpec::Exact {
            width,
            height,
            refresh,
        } => head
            .modes
            .iter()
            .filter(|m| m.width == width && m.height == height)
            .min_by_key(|m| m.refresh.abs_diff(refresh))
            .copied()
            .ok_or_else(|| format!("{} has no mode {spec}; it offers {}", head.name, offered())),
    }
}

/// The logical size of `mode` at `scale` and `transform`.
pub fn logical_size(mode: Mode, scale: f64, transform: Transform) -> (i32, i32) {
    let (w, h) = if transform.turns() {
        (mode.height, mode.width)
    } else {
        (mode.width, mode.height)
    };
    let l = |px: u32| ((f64::from(px) / scale).round() as i32).max(1);
    (l(w), l(h))
}

/// Plans every connected output. The plan always works: problems are
/// fixed and listed (`reload` rejects a file that has any).
pub fn plan(rules: &[OutputRule], overrides: &Overrides, heads: &[Head]) -> Plan {
    let mut problems = Vec::new();
    let mut warnings = Vec::new();
    let mut heads: Vec<&Head> = heads.iter().filter(|h| !h.modes.is_empty()).collect();
    heads.sort_by(|a, b| a.name.cmp(&b.name));

    let mut placed: Vec<(Placed, Option<(i32, i32)>)> = Vec::new();
    for head in &heads {
        let s = settings_for(rules, overrides, head);
        let mode = match choose_mode(s.mode.unwrap_or(ModeSpec::Preferred), head) {
            Ok(m) => m,
            Err(e) => {
                problems.push(e);
                head.preferred_mode().expect("a head with modes has one")
            }
        };
        let scale = s.scale.unwrap_or(1.0);
        let transform = s.transform.unwrap_or_default();
        let (w, h) = logical_size(mode, scale, transform);
        placed.push((
            Placed {
                name: head.name.clone(),
                enabled: s.enabled.unwrap_or(true),
                mode,
                scale,
                transform,
                rect: Rect::new(0, 0, w, h),
                primary: s.primary.unwrap_or(false),
            },
            s.position,
        ));
    }

    // Never every output off: the first stays on.
    if !placed.is_empty() && placed.iter().all(|(p, _)| !p.enabled) {
        warnings.push(format!(
            "every output would be off; {} stays on",
            placed[0].0.name
        ));
        placed[0].0.enabled = true;
    }

    // Outputs with a position first, then the rest to the right.
    let mut taken: Vec<(String, Rect)> = Vec::new();
    for (p, pos) in &mut placed {
        if let (true, Some((x, y))) = (p.enabled, *pos) {
            p.rect.x = x;
            p.rect.y = y;
            if let Some((other, _)) = taken.iter().find(|(_, r)| r.intersect(p.rect).is_some()) {
                problems.push(format!("{} overlaps {other}; it goes to the right", p.name));
                *pos = None;
                continue;
            }
            taken.push((p.name.clone(), p.rect));
        }
    }
    for (p, pos) in &mut placed {
        if p.enabled && pos.is_none() {
            p.rect.x = taken.iter().map(|(_, r)| r.right()).max().unwrap_or(0);
            p.rect.y = 0;
            taken.push((p.name.clone(), p.rect));
        }
    }

    // One primary: the first asked for, else the first that is on.
    let asked: Vec<usize> = (0..placed.len())
        .filter(|&i| placed[i].0.enabled && placed[i].0.primary)
        .collect();
    if asked.len() > 1 {
        warnings.push(format!(
            "several outputs are primary; {} is",
            placed[asked[0]].0.name
        ));
    }
    let primary = asked
        .first()
        .copied()
        .or_else(|| placed.iter().position(|(p, _)| p.enabled));
    for (i, (p, _)) in placed.iter_mut().enumerate() {
        p.primary = Some(i) == primary;
    }

    Plan {
        outputs: placed
            .into_iter()
            .map(|(p, _)| (p.name.clone(), p))
            .collect(),
        problems,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: u32, height: u32, hz: u32) -> Mode {
        Mode {
            width,
            height,
            refresh: hz * 1000,
        }
    }

    fn head(name: &str, modes: &[Mode]) -> Head {
        Head {
            name: name.into(),
            make: "Dell Inc.".into(),
            model: "U2720Q".into(),
            serial: name.to_lowercase(),
            modes: modes.to_vec(),
            preferred: Some(0),
        }
    }

    fn rule(pattern: &str, settings: OutputSettings) -> OutputRule {
        OutputRule {
            pattern: pattern.into(),
            settings,
            line: None,
        }
    }

    fn laptop() -> Head {
        head("eDP-1", &[mode(1920, 1080, 60), mode(1280, 720, 60)])
    }

    fn monitor() -> Head {
        head(
            "DP-1",
            &[
                mode(3840, 2160, 60),
                mode(2560, 1440, 144),
                mode(2560, 1440, 60),
            ],
        )
    }

    #[test]
    fn defaults_place_left_to_right_by_name() {
        let p = plan(&[], &Overrides::new(), &[laptop(), monitor()]);
        assert!(p.problems.is_empty());
        let dp = &p.outputs["DP-1"];
        assert_eq!(dp.rect, Rect::new(0, 0, 3840, 2160));
        assert!(dp.primary);
        assert_eq!(p.outputs["eDP-1"].rect, Rect::new(3840, 0, 1920, 1080));
        assert_eq!(p.primary(), Some("DP-1"));
    }

    #[test]
    fn modes_by_size_and_refresh() {
        let m = monitor();
        let size = ModeSpec::Size {
            width: 2560,
            height: 1440,
        };
        assert_eq!(choose_mode(size, &m), Ok(mode(2560, 1440, 144)));
        let exact = ModeSpec::Exact {
            width: 2560,
            height: 1440,
            refresh: 59_950,
        };
        assert_eq!(choose_mode(exact, &m), Ok(mode(2560, 1440, 60)));
        let missing = ModeSpec::Size {
            width: 800,
            height: 600,
        };
        assert_eq!(
            choose_mode(missing, &m),
            Err(
                "DP-1 has no mode 800x600; it offers 3840x2160@60, 2560x1440@144, 2560x1440@60"
                    .into()
            )
        );
    }

    #[test]
    fn scale_transform_position_and_primary() {
        let rules = [
            rule(
                "*",
                OutputSettings {
                    scale: Some(2.0),
                    ..OutputSettings::default()
                },
            ),
            rule(
                "eDP-1",
                OutputSettings {
                    scale: Some(1.5),
                    position: Some((0, 0)),
                    primary: Some(true),
                    ..OutputSettings::default()
                },
            ),
            // The make/model/serial table beats the connector one.
            rule(
                "Dell Inc. U2720Q dp-1",
                OutputSettings {
                    transform: Some(Transform::R90),
                    position: Some((-1080, 0)),
                    ..OutputSettings::default()
                },
            ),
        ];
        let p = plan(&rules, &Overrides::new(), &[laptop(), monitor()]);
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(p.outputs["eDP-1"].rect, Rect::new(0, 0, 1280, 720));
        // 3840x2160 turned, at 2.
        assert_eq!(p.outputs["DP-1"].rect, Rect::new(-1080, 0, 1080, 1920));
        assert_eq!(p.primary(), Some("eDP-1"));
    }

    #[test]
    fn overlaps_missing_modes_and_all_off_are_fixed_and_listed() {
        let rules = [
            rule(
                "eDP-1",
                OutputSettings {
                    position: Some((0, 0)),
                    mode: Some(ModeSpec::Size {
                        width: 800,
                        height: 600,
                    }),
                    ..OutputSettings::default()
                },
            ),
            rule(
                "DP-1",
                OutputSettings {
                    position: Some((100, 100)),
                    ..OutputSettings::default()
                },
            ),
        ];
        let p = plan(&rules, &Overrides::new(), &[laptop(), monitor()]);
        assert_eq!(p.problems.len(), 2, "{:?}", p.problems);
        assert!(p.problems[0].starts_with("eDP-1 has no mode 800x600"));
        // DP-1 comes first by name and keeps its place; eDP-1 moves.
        assert_eq!(p.problems[1], "eDP-1 overlaps DP-1; it goes to the right");
        assert_eq!(p.outputs["DP-1"].rect.x, 100);
        assert_eq!(p.outputs["eDP-1"].rect, Rect::new(3940, 0, 1920, 1080));

        let off = OutputSettings {
            enabled: Some(false),
            ..OutputSettings::default()
        };
        let p = plan(&[rule("*", off)], &Overrides::new(), &[laptop(), monitor()]);
        assert_eq!(p.warnings, ["every output would be off; DP-1 stays on"]);
        assert!(p.outputs["DP-1"].enabled && !p.outputs["eDP-1"].enabled);
    }

    #[test]
    fn overrides_beat_the_config_and_one_primary_wins() {
        let primary = OutputSettings {
            primary: Some(true),
            ..OutputSettings::default()
        };
        let rules = [rule("*", primary)];
        let mut overrides = Overrides::new();
        overrides.insert(
            "DP-1".into(),
            OutputSettings {
                enabled: Some(false),
                ..OutputSettings::default()
            },
        );
        let p = plan(&rules, &overrides, &[laptop(), monitor()]);
        assert!(!p.outputs["DP-1"].enabled);
        assert_eq!(p.primary(), Some("eDP-1"));
        assert!(p.problems.is_empty() && p.warnings.is_empty());
        let p = plan(&rules, &Overrides::new(), &[laptop(), monitor()]);
        assert_eq!(p.warnings, ["several outputs are primary; DP-1 is"]);
    }
}
