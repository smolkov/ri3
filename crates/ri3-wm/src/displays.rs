//! Connected displays and how `[output]` and the `output` command apply
//! to them (RFC 0007, `spec/configuration.md#displays`).
//!
//! The backends report what is connected; [`ri3_core::outputs::plan`]
//! decides each output's mode, scale, transform, position and whether it
//! is on; this module applies that to the Smithay outputs, their globals,
//! the space and the tree. The TTY backend then sets the modes on the
//! hardware ([`crate::backend::tty::TtyData::apply_modes`]).

use std::collections::BTreeMap;

use ri3_core::command::OutputChange;
use ri3_core::geometry::Rect;
use ri3_core::ipc::InputInfo;
use ri3_core::outputs::{self, Head, Mode, OutputInfo, Overrides, Placed, Plan};
use smithay::desktop::layer_map_for_output;
use smithay::output::{self as so, Output};
use smithay::reexports::wayland_server::backend::GlobalId;
use smithay::utils::Transform;
use smithay::wayland::compositor::{send_surface_state, with_states};
use smithay::wayland::fractional_scale::with_fractional_scale;
use tracing::{info, warn};

use crate::state::Ri3;

/// One connected display.
pub struct Display {
    pub head: Head,
    pub output: Output,
    /// The `wl_output` global, while the output is on.
    global: Option<GlobalId>,
    /// What was applied last; `None` before the first time.
    pub placed: Option<Placed>,
}

#[derive(Default)]
pub struct Displays {
    pub connected: BTreeMap<String, Display>,
    /// The `output` command's changes, until `reload`.
    pub overrides: Overrides,
    /// `ri3 --nested`: only `scale` applies; the window decides the rest.
    pub nested: bool,
}

pub fn to_smithay_mode(m: Mode) -> so::Mode {
    so::Mode {
        size: (
            i32::try_from(m.width).unwrap_or(i32::MAX),
            i32::try_from(m.height).unwrap_or(i32::MAX),
        )
            .into(),
        refresh: i32::try_from(m.refresh).unwrap_or(60_000),
    }
}

pub fn from_smithay_mode(m: so::Mode) -> Mode {
    Mode {
        width: u32::try_from(m.size.w).unwrap_or(0),
        height: u32::try_from(m.size.h).unwrap_or(0),
        refresh: u32::try_from(m.refresh).unwrap_or(0),
    }
}

fn to_smithay_transform(t: ri3_core::config::Transform) -> Transform {
    use ri3_core::config::Transform as T;
    match t {
        T::Normal => Transform::Normal,
        T::R90 => Transform::_90,
        T::R180 => Transform::_180,
        T::R270 => Transform::_270,
        T::Flipped => Transform::Flipped,
        T::Flipped90 => Transform::Flipped90,
        T::Flipped180 => Transform::Flipped180,
        T::Flipped270 => Transform::Flipped270,
    }
}

impl Ri3 {
    /// Displays were connected, all at once so that the primary one
    /// is placed first. Each `Output` has its physical properties set;
    /// its mode, scale and position come from the plan.
    pub fn connect_displays(&mut self, new: Vec<(Head, Output)>) {
        for (head, output) in new {
            info!(
                "display {}: {} ({} modes)",
                head.name,
                head.match_string(),
                head.modes.len()
            );
            self.tree.set_output_match(&head.name, &head.match_string());
            self.displays.connected.insert(
                head.name.clone(),
                Display {
                    head,
                    output,
                    global: None,
                    placed: None,
                },
            );
        }
        self.apply_displays();
    }

    /// A display was unplugged: its workspaces move, its panels close.
    pub fn disconnect_display(&mut self, name: &str) {
        let Some(d) = self.displays.connected.remove(name) else {
            return;
        };
        if self.outputs.contains_key(name) {
            self.remove_output(&d.output);
        }
        if let Some(g) = d.global {
            self.display_handle.remove_global::<Ri3>(g);
        }
        self.apply_displays();
    }

    /// The modes of a nested window changed: it was resized.
    pub fn display_modes_changed(&mut self, name: &str, modes: Vec<Mode>) {
        if let Some(d) = self.displays.connected.get_mut(name) {
            d.head.modes = modes;
            d.head.preferred = Some(0);
        }
        self.apply_displays();
    }

    /// The plan for the connected displays with `rules` and the current
    /// overrides.
    pub fn plan_displays(&self, rules: &[ri3_core::config::OutputRule]) -> Plan {
        let heads: Vec<Head> = self
            .displays
            .connected
            .values()
            .map(|d| d.head.clone())
            .collect();
        outputs::plan(rules, &self.displays.overrides, &heads)
    }

    /// Applies the config and the overrides to every connected display.
    /// Outputs that did not change are not touched.
    pub fn apply_displays(&mut self) {
        let plan = self.plan_displays(&self.config.outputs);
        for p in plan.problems.iter().chain(&plan.warnings) {
            warn!("outputs: {p}");
        }
        // Turn outputs off first, so their workspaces move to one that
        // stays on.
        for placed in plan.outputs.values().filter(|p| !p.enabled) {
            let Some(d) = self.displays.connected.get_mut(&placed.name) else {
                continue;
            };
            let output = d.output.clone();
            let global = d.global.take();
            d.placed = Some(placed.clone());
            if self.outputs.contains_key(&placed.name) {
                info!("output {} off", placed.name);
                self.remove_output(&output);
            }
            if let Some(g) = global {
                self.display_handle.remove_global::<Ri3>(g);
            }
        }
        // Then the ones that are on, the primary first, so that at start
        // it takes the focus and workspace 1.
        let mut on: Vec<&Placed> = plan.outputs.values().filter(|p| p.enabled).collect();
        on.sort_by_key(|p| !p.primary);
        let nested = self.displays.nested;
        for placed in on {
            let Some(d) = self.displays.connected.get_mut(&placed.name) else {
                continue;
            };
            let changed =
                d.placed.as_ref() != Some(placed) || !self.outputs.contains_key(&placed.name);
            d.placed = Some(placed.clone());
            if d.global.is_none() {
                d.global = Some(d.output.create_global::<Ri3>(&self.display_handle));
            }
            if !changed {
                continue;
            }
            let output = d.output.clone();
            let mut placed = placed.clone();
            if nested {
                placed.rect.x = 0;
                placed.rect.y = 0;
            }
            let placed = &placed;
            let transform = if nested {
                // The nested window is drawn upside down by GL.
                Transform::Flipped180
            } else {
                to_smithay_transform(placed.transform)
            };
            output.change_current_state(
                Some(to_smithay_mode(placed.mode)),
                Some(transform),
                Some(so::Scale::Fractional(placed.scale)),
                Some((placed.rect.x, placed.rect.y).into()),
            );
            info!(
                "output {}: {} scale {} at {},{} ({}x{} logical){}",
                placed.name,
                placed.mode,
                placed.scale,
                placed.rect.x,
                placed.rect.y,
                placed.rect.width,
                placed.rect.height,
                if placed.primary { ", primary" } else { "" }
            );
            self.add_output(output.clone(), placed.rect);
            self.lock_output_resized(&output);
        }
        self.update_surface_scales();
        // The TTY sets the modes; while it runs this itself, it is not in
        // the state and does it after.
        crate::backend::tty::apply_modes(self);
        self.backend.request_redraw();
    }

    /// Tells every surface the scale and transform of its output:
    /// `wl_surface.preferred_buffer_scale` and the fractional scale.
    pub fn update_surface_scales(&self) {
        let tell = |output: &Output, surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface| {
            let scale = output.current_scale();
            let transform = output.current_transform();
            smithay::wayland::compositor::with_surface_tree_downward(
                surface,
                (),
                |_, _, ()| smithay::wayland::compositor::TraversalAction::DoChildren(()),
                |s, states, ()| {
                    send_surface_state(s, states, scale.integer_scale(), transform);
                    with_fractional_scale(states, |f| {
                        f.set_preferred_scale(scale.fractional_scale());
                    });
                },
                |_, _, ()| true,
            );
        };
        for (_, layout) in self.tree.layout_all() {
            for frame in &layout.frames {
                let Some(window) = self.windows.get(&frame.window) else {
                    continue;
                };
                let Some(output) = self
                    .tree
                    .window_node(frame.window)
                    .map(|n| self.tree.output_of(self.tree.workspace_of(n)))
                    .and_then(|o| self.outputs.get(self.tree.output_name(o)))
                else {
                    continue;
                };
                if let Some(t) = window.toplevel() {
                    tell(output, t.wl_surface());
                }
            }
        }
        for output in self.outputs.values() {
            let map = layer_map_for_output(output);
            for layer in map.layers() {
                tell(output, layer.wl_surface());
            }
            if let Some(lock) = self.lock.surface(&output.name()) {
                tell(output, lock);
            }
        }
    }

    /// Where a new surface's scale comes from before it is shown: the
    /// focused output.
    pub fn initial_surface_scale(
        &self,
        surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    ) {
        let name = self.tree.output_name(self.tree.focused_output());
        let Some(output) = self.outputs.get(name) else {
            return;
        };
        let scale = output.current_scale();
        let transform = output.current_transform();
        with_states(surface, |states| {
            send_surface_state(surface, states, scale.integer_scale(), transform);
            with_fractional_scale(states, |f| f.set_preferred_scale(scale.fractional_scale()));
        });
    }

    /// The connector a command names: a connector, a match string or
    /// (already resolved by the core) the focused output's name.
    fn find_display(&self, name: &str) -> Option<String> {
        if self.displays.connected.contains_key(name) {
            return Some(name.to_owned());
        }
        self.displays
            .connected
            .values()
            .find(|d| d.head.match_string() == name)
            .map(|d| d.head.name.clone())
    }

    /// `output <name> <change>`: kept until `reload`.
    pub fn change_output(&mut self, name: &str, change: OutputChange) -> Result<(), String> {
        let name = self
            .find_display(name)
            .ok_or_else(|| format!("no display `{name}`; `ri3msg -t get_outputs` lists them"))?;
        if self.displays.nested && !matches!(change, OutputChange::Scale(_)) {
            return Err("in `ri3 --nested` only `scale` applies".into());
        }
        let d = &self.displays.connected[&name];
        let mut o = self
            .displays
            .overrides
            .get(&name)
            .cloned()
            .unwrap_or_default();
        match change {
            OutputChange::Mode(spec) => {
                outputs::choose_mode(spec, &d.head)?;
                o.mode = Some(spec);
            }
            OutputChange::Scale(n) => o.scale = Some(OutputChange::scale(n)),
            OutputChange::Position(x, y) => o.position = Some((x, y)),
            OutputChange::Transform(t) => o.transform = Some(t),
            OutputChange::Enable => o.enabled = Some(true),
            OutputChange::Disable => o.enabled = Some(false),
            OutputChange::Toggle => {
                let on = d.placed.as_ref().is_none_or(|p| p.enabled);
                o.enabled = Some(!on);
            }
        }
        let mut overrides = self.displays.overrides.clone();
        overrides.insert(name.clone(), o);
        let heads: Vec<Head> = self
            .displays
            .connected
            .values()
            .map(|d| d.head.clone())
            .collect();
        // Only problems this change brings refuse it.
        let before = self.plan_displays(&self.config.outputs).problems;
        let plan = outputs::plan(&self.config.outputs, &overrides, &heads);
        if let Some(p) = plan.problems.iter().find(|p| !before.contains(p)) {
            return Err(p.clone());
        }
        self.displays.overrides = overrides;
        self.apply_displays();
        Ok(())
    }

    /// Checks `[output]` of a new config against the connected displays,
    /// as `reload` does: any problem rejects it.
    pub fn check_displays(&self, rules: &[ri3_core::config::OutputRule]) -> Result<(), String> {
        let heads: Vec<Head> = self
            .displays
            .connected
            .values()
            .map(|d| d.head.clone())
            .collect();
        let plan = outputs::plan(rules, &Overrides::new(), &heads);
        match plan.problems.first() {
            Some(p) if !self.displays.nested => Err(p.clone()),
            _ => Ok(()),
        }
    }

    /// What `get_outputs` adds to the tree's outputs.
    pub fn output_info(&self) -> Vec<OutputInfo> {
        self.displays
            .connected
            .values()
            .map(|d| {
                let placed = d.placed.as_ref();
                OutputInfo {
                    name: d.head.name.clone(),
                    make: d.head.make.clone(),
                    model: d.head.model.clone(),
                    serial: d.head.serial.clone(),
                    match_string: d.head.match_string(),
                    enabled: placed.is_none_or(|p| p.enabled),
                    primary: placed.is_some_and(|p| p.primary),
                    scale: placed.map_or(1.0, |p| p.scale),
                    transform: placed.map(|p| p.transform).unwrap_or_default(),
                    current_mode: placed.filter(|p| p.enabled).map(|p| p.mode),
                    modes: d.head.modes.clone(),
                    preferred: d.head.preferred_mode(),
                }
            })
            .collect()
    }

    pub fn input_info(&self) -> Vec<InputInfo> {
        self.input_devices.info()
    }
}

/// `RI3_HEADLESS_OUTPUTS`: `"A=1920x1080,B=2560x1440"`.
pub fn parse_headless(spec: &str) -> Result<Vec<(String, Rect)>, String> {
    spec.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|item| {
            let (name, size) = item
                .split_once('=')
                .ok_or_else(|| format!("`{item}`: use <name>=<width>x<height>"))?;
            let (w, h) = size
                .split_once('x')
                .ok_or_else(|| format!("`{item}`: use <name>=<width>x<height>"))?;
            let (w, h) = (
                w.trim()
                    .parse::<i32>()
                    .map_err(|e| format!("`{item}`: {e}"))?,
                h.trim()
                    .parse::<i32>()
                    .map_err(|e| format!("`{item}`: {e}"))?,
            );
            if w <= 0 || h <= 0 {
                return Err(format!("`{item}`: the size must be positive"));
            }
            Ok((name.trim().to_owned(), Rect::new(0, 0, w, h)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_outputs() {
        assert_eq!(
            parse_headless("A=1920x1080, B=800x600").unwrap(),
            [
                ("A".to_owned(), Rect::new(0, 0, 1920, 1080)),
                ("B".to_owned(), Rect::new(0, 0, 800, 600))
            ]
        );
        assert!(parse_headless("A").is_err());
        assert!(parse_headless("A=0x5").is_err());
    }
}
