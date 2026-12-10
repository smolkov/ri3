//! `wlr-layer-shell`: panels, launchers and backgrounds such as waybar
//! and fuzzel. They sit on an output in one of four layers; panels with an
//! exclusive zone shrink the area for tiled windows.

use ri3_core::geometry::Rect;
use smithay::backend::renderer::utils::with_renderer_surface_state;
use smithay::delegate_layer_shell;
use smithay::desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output};
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point};
use smithay::wayland::compositor::with_states;
use smithay::wayland::shell::wlr_layer::{
    KeyboardInteractivity, Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData,
    WlrLayerShellHandler, WlrLayerShellState,
};
use tracing::{debug, warn};

use crate::state::Ri3;

impl WlrLayerShellHandler for Ri3 {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let output = match ri3_core::layer::bar_output(&namespace) {
            // A bar goes on its own output or nowhere: on a new output
            // it may not know the `wl_output` yet.
            Some(name) => self.outputs.get(name).cloned(),
            None => output
                .as_ref()
                .and_then(Output::from_resource)
                .or_else(|| self.focused_output()),
        };
        let Some(output) = output else {
            // No output to put it on.
            surface.send_close();
            return;
        };
        debug!("layer surface `{namespace}` on {}", output.name());
        let layer = LayerSurface::new(surface, namespace);
        if let Err(e) = layer_map_for_output(&output).map_layer(&layer) {
            warn!("layer surface: {e}");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        for output in self.outputs.values() {
            let mut map = layer_map_for_output(output);
            let found = map
                .layers()
                .find(|l| l.layer_surface() == &surface)
                .cloned();
            if let Some(layer) = found {
                map.unmap_layer(&layer);
            }
        }
        if self.layer_focus.as_ref() == Some(surface.wl_surface()) {
            self.layer_focus = None;
        }
        self.arrange_layers();
    }
}

delegate_layer_shell!(Ri3);

/// Marks a layer surface that has been mapped once.
struct Mapped;

/// Layers drawn above windows, from the top down.
pub const ABOVE_WINDOWS: [Layer; 2] = [Layer::Overlay, Layer::Top];
/// Layers drawn below windows, from the top down.
pub const BELOW_WINDOWS: [Layer; 2] = [Layer::Bottom, Layer::Background];

impl Ri3 {
    /// The Smithay output the tree has focused.
    pub fn focused_output(&self) -> Option<Output> {
        let node = self.tree.focused_output();
        self.outputs.get(self.tree.output_name(node)).cloned()
    }

    /// Handles a commit if `surface` is a layer surface; true if it was.
    pub fn layer_commit(&mut self, surface: &WlSurface) -> bool {
        let output = self.outputs.values().find(|o| {
            layer_map_for_output(o)
                .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                .is_some()
        });
        let Some(output) = output.cloned() else {
            return false;
        };
        let initial_sent = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .and_then(|d| d.lock().ok().map(|d| d.initial_configure_sent))
                .unwrap_or(true)
        });
        let has_buffer =
            with_renderer_surface_state(surface, |s| s.buffer().is_some()).unwrap_or(false);
        // The first commit with a buffer maps it: an on-demand surface on
        // the top or overlay layer (a quick panel) takes the keyboard then,
        // so panels opened by a command work without the mouse.
        if has_buffer && with_states(surface, |s| s.data_map.insert_if_missing(|| Mapped)) {
            let map = layer_map_for_output(&output);
            if let Some(layer) = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                && layer.cached_state().keyboard_interactivity == KeyboardInteractivity::OnDemand
                && ABOVE_WINDOWS.contains(&layer.layer())
            {
                debug!("layer surface `{}` takes the keyboard", layer.namespace());
                self.layer_focus = Some(surface.clone());
            }
        }
        {
            let mut map = layer_map_for_output(&output);
            map.arrange();
            if !initial_sent
                && let Some(layer) = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
            {
                layer.layer_surface().send_configure();
            }
        }
        self.arrange_layers();
        true
    }

    /// Re-arranges the layers of every output, gives the tree the area
    /// panels leave, and applies the result.
    pub fn arrange_layers(&mut self) {
        for (name, output) in &self.outputs {
            let Some(node) = self.tree.output_by_name(name) else {
                continue;
            };
            let zone = {
                let mut map = layer_map_for_output(output);
                map.arrange();
                map.non_exclusive_zone()
            };
            let origin = self.tree.output_rect(node);
            let usable = Rect::new(
                origin.x + zone.loc.x,
                origin.y + zone.loc.y,
                zone.size.w,
                zone.size.h,
            );
            self.tree.set_output_usable(node, Some(usable));
        }
        self.relayout();
    }

    /// The layer surface that takes the keyboard: the topmost exclusive
    /// one on the overlay or top layer, else one the user clicked.
    pub fn layer_keyboard_focus(&self) -> Option<WlSurface> {
        for output in self.outputs.values() {
            let map = layer_map_for_output(output);
            for layer in [Layer::Overlay, Layer::Top] {
                if let Some(l) = map.layers_on(layer).rev().find(|l| {
                    l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                }) {
                    return Some(l.wl_surface().clone());
                }
            }
        }
        self.layer_focus.clone()
    }

    /// The layer surface (or its popup) under `pos` on the given layers,
    /// with the surface's position in global coordinates. Also returns
    /// the layer's own surface, for click focus.
    pub fn layer_surface_under(
        &self,
        pos: Point<f64, Logical>,
        layers: &[Layer],
    ) -> Option<(WlSurface, Point<f64, Logical>, LayerSurface)> {
        let output = self.space.output_under(pos).next()?;
        let origin = self.space.output_geometry(output)?.loc;
        let map = layer_map_for_output(output);
        let local = pos - origin.to_f64();
        for &layer in layers {
            for l in map.layers_on(layer).rev() {
                let Some(geo) = map.layer_geometry(l) else {
                    continue;
                };
                if let Some((surface, p)) =
                    l.surface_under(local - geo.loc.to_f64(), WindowSurfaceType::ALL)
                {
                    let global = (p + geo.loc + origin).to_f64();
                    return Some((surface, global, l.clone()));
                }
            }
        }
        None
    }

    /// Focus after a click on a layer surface: it takes the keyboard if
    /// it wants it on demand. A click on a bar or panel above windows
    /// that never takes the keyboard leaves the focus where it is, so a
    /// quick panel stays open while its bar is used; one on a wallpaper
    /// is a click outside, like one on the empty desktop.
    pub fn click_layer(&mut self, layer: &LayerSurface) {
        if layer.cached_state().keyboard_interactivity == KeyboardInteractivity::None {
            if ABOVE_WINDOWS.contains(&layer.layer()) {
                return;
            }
            self.layer_focus = None;
        } else {
            self.layer_focus = Some(layer.wl_surface().clone());
        }
        self.relayout();
    }

    /// The namespace of the layer surface that has the keyboard.
    pub fn keyboard_layer_namespace(&self) -> Option<String> {
        let keyboard = self.seat.get_keyboard()?;
        let focus = keyboard.current_focus()?.surface()?;
        self.outputs.values().find_map(|o| {
            layer_map_for_output(o)
                .layer_for_surface(&focus, WindowSurfaceType::TOPLEVEL)
                .map(|l| l.namespace().to_owned())
        })
    }
}
