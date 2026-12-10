//! The compositor's state, and how tree changes reach Wayland clients.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command as Process;
use std::sync::Arc;
use std::time::Instant;

use ri3_core::command::{self, Command, Effect, UiAction};
use ri3_core::config::{Config, ConfigError, DEFAULT_MODE};
use ri3_core::geometry::Rect;
use ri3_core::idle::IdleTimer;
use ri3_core::ipc::{Event, EventKind, SOCKET_ENV};
use ri3_core::keys::Key;
use ri3_core::notice::Notice;
use ri3_core::rules::{self, NewWindow};
use ri3_core::tree::{NodeId, Placement, Tree, WindowId, WindowInfo};
use smithay::desktop::{PopupManager, Space, Window, layer_map_for_output};
use smithay::input::keyboard::{Keycode, XkbConfig, xkb};
use smithay::input::{Seat, SeatState};
use smithay::output::Output;
use smithay::reexports::calloop::LoopSignal;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::DisplayHandle;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Size};
use smithay::wayland::compositor::with_states;
use smithay::wayland::compositor::{CompositorClientState, CompositorState};
use smithay::wayland::fractional_scale::FractionalScaleManagerState;
use smithay::wayland::idle_inhibit::IdleInhibitManagerState;
use smithay::wayland::output::OutputManagerState;
use smithay::wayland::seat::WaylandFocus;
use smithay::wayland::selection::data_device::DataDeviceState;
use smithay::wayland::selection::primary_selection::PrimarySelectionState;
use smithay::wayland::selection::{ext_data_control, wlr_data_control};
use smithay::wayland::shell::wlr_layer::WlrLayerShellState;
use smithay::wayland::shell::xdg::decoration::XdgDecorationState;
use smithay::wayland::shell::xdg::dialog::XdgDialogState;
use smithay::wayland::shell::xdg::{
    SurfaceCachedState, ToplevelSurface, XdgShellState, XdgToplevelSurfaceData,
};
use smithay::wayland::shm::ShmState;
use smithay::wayland::viewporter::ViewporterState;
use smithay::wayland::xdg_foreign::XdgForeignState;
use smithay::wayland::xwayland_shell::XWaylandShellState;
use tracing::{info, warn};

use crate::backend::Backend;
use crate::focus::KeyboardFocus;
use crate::render::Decorations;
use crate::render::cursor::Cursor;
use crate::render::text::TitleText;

/// Per-client data Smithay needs.
#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

pub struct Ri3 {
    pub display_handle: DisplayHandle,
    pub loop_signal: LoopSignal,
    pub socket_name: OsString,
    pub start_time: Instant,
    pub backend: Backend,

    // Wayland protocol state.
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,
    pub dmabufs: crate::dmabuf::Dmabufs,
    /// Not read, but owns the `xdg-output` global, so it must live.
    #[allow(dead_code)]
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Ri3>,
    pub data_device_state: DataDeviceState,
    /// `zwp_primary_selection_device_manager_v1`: middle-click paste.
    pub primary_selection_state: PrimarySelectionState,
    /// Clipboard tools (`wl-copy`, `wl-paste`, clipboard managers) read
    /// and set the selections without a window of their own.
    pub ext_data_control_state: ext_data_control::DataControlState,
    pub wlr_data_control_state: wlr_data_control::DataControlState,
    pub layer_shell_state: WlrLayerShellState,
    /// Not read, but owns the `xdg-decoration` global, so it must live.
    #[allow(dead_code)]
    pub xdg_decoration_state: XdgDecorationState,
    /// Not read, but owns the `wp_viewporter` global, which iced-based
    /// UIs such as the bar need.
    #[allow(dead_code)]
    pub viewporter_state: ViewporterState,
    /// Not read, but owns the `wp_fractional_scale_manager_v1` global.
    #[allow(dead_code)]
    pub fractional_scale_state: FractionalScaleManagerState,
    /// `zxdg_exporter_v2` and `zxdg_importer_v2`: a dialog of another
    /// connection (GTK dialogs of Electron apps, portal file choosers)
    /// names its parent window with them.
    pub xdg_foreign_state: XdgForeignState,
    /// Not read, but owns the `xdg_wm_dialog_v1` global: modal dialogs.
    #[allow(dead_code)]
    pub xdg_dialog_state: XdgDialogState,
    /// A layer surface the user clicked that takes the keyboard on demand.
    pub layer_focus: Option<WlSurface>,
    pub popups: PopupManager,
    pub seat: Seat<Ri3>,
    /// Where visible windows are, for pointer hit tests and output
    /// enter/leave. The tree decides; this follows it.
    pub space: Space<Window>,

    // ri3.
    pub tree: Tree,
    pub config: Config,
    pub config_path: Option<PathBuf>,
    pub mode: String,
    pub windows: HashMap<WindowId, Window>,
    next_window: u64,
    /// Xwayland and its window manager (RFC 0018).
    pub xwayland: crate::xwayland::Xwayland,
    /// This session owns the screen and passes its environment to the
    /// systemd user session (not nested, not headless).
    pub exports_env: bool,
    /// Windows that asked to be fullscreen before they were placed.
    pub fullscreen_wanted: HashSet<WindowId>,
    /// The fixed size a Wayland window has or last had; see
    /// [`Ri3::recheck_fixed_size`].
    pub fixed_sizes: HashMap<WindowId, (i32, i32)>,
    /// Smithay outputs by name.
    pub outputs: HashMap<String, Output>,
    pub decorations: Decorations,
    pub titles: TitleText,
    pub cursor: Cursor,
    /// Keys whose press ran a binding: their release is not sent to clients.
    pub suppressed_keys: HashSet<Keycode>,
    /// Release bindings waiting for their key to go up.
    pub pending_release: HashMap<Keycode, Vec<Command>>,
    pub ipc: crate::ipc::IpcServer,
    pub placements: ri3_core::startup::Placements,
    pub bar: crate::bar::BarProcess,
    pub runner: crate::runner::RunnerProcess,
    pub settings: crate::settings::SettingsProcess,
    /// The next key combination goes to `ri3-settings` as a `keys` event.
    pub recording_keys: bool,
    pub lock: crate::lock::SessionLock,
    pub screenshots: crate::screenshot::Screenshots,
    pub idle: crate::idle::Idle,
    pub logind: crate::logind::Logind,
    pub displays: crate::displays::Displays,
    pub input_devices: crate::devices::InputDevices,
    /// The theme everything is drawn with.
    pub theme: ri3_core::theme::Resolved,
    /// A theme applied by `theme <name>` until the next `reload`.
    pub session_theme: Option<String>,
    /// Text the last command printed, for the IPC reply.
    pub command_output: Option<String>,
    /// `ri3`'s notices waiting for `ri3-status`.
    pub held_notices: crate::notices::Held,
    /// Where startup programs that cannot start are reported.
    pub startup_failures: Option<smithay::reexports::calloop::channel::Sender<(String, String)>>,
}

impl Ri3 {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        display_handle: DisplayHandle,
        loop_signal: LoopSignal,
        socket_name: OsString,
        config: Config,
        config_path: Option<PathBuf>,
    ) -> Result<Self, String> {
        let dh = &display_handle;
        let compositor_state = CompositorState::new::<Self>(dh);
        let xdg_shell_state = XdgShellState::new::<Self>(dh);
        let shm_state = ShmState::new::<Self>(dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(dh);
        let data_device_state = DataDeviceState::new::<Self>(dh);
        let primary_selection_state = PrimarySelectionState::new::<Self>(dh);
        let ext_data_control_state = ext_data_control::DataControlState::new::<Self, _>(
            dh,
            Some(&primary_selection_state),
            |_| true,
        );
        let wlr_data_control_state = wlr_data_control::DataControlState::new::<Self, _>(
            dh,
            Some(&primary_selection_state),
            |_| true,
        );
        let layer_shell_state = WlrLayerShellState::new::<Self>(dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(dh);
        let viewporter_state = ViewporterState::new::<Self>(dh);
        let fractional_scale_state = FractionalScaleManagerState::new::<Self>(dh);
        let xdg_foreign_state = XdgForeignState::new::<Self>(dh);
        let xdg_dialog_state = XdgDialogState::new::<Self>(dh);
        let lock = crate::lock::SessionLock::new(dh);
        let xwayland = crate::xwayland::Xwayland::new(XWaylandShellState::new::<Self>(dh));
        let idle = crate::idle::Idle::new(
            IdleTimer::new(config.idle, Instant::now()),
            IdleInhibitManagerState::new::<Self>(dh),
        );
        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(dh, "seat0");
        let k = &config.keyboard;
        seat.add_keyboard(
            xkb_config(&config),
            i32::try_from(k.repeat_delay).unwrap_or(300),
            i32::try_from(k.repeat_rate).unwrap_or(30),
        )
        .map_err(|e| format!("keyboard layout `{}`: {e}", k.layout))?;
        seat.add_pointer();
        let theme = config
            .theme
            .resolve(
                None,
                config_path
                    .as_deref()
                    .and_then(ri3_core::theme::dir)
                    .as_deref(),
            )
            .unwrap_or_else(|e| {
                warn!("theme: {e}");
                ri3_core::theme::Resolved::default()
            });
        let mut tree_options = config.tree.clone();
        tree_options.border_width = i32::try_from(theme.windows.border_width).unwrap_or(2);

        Ok(Self {
            display_handle,
            loop_signal,
            socket_name,
            start_time: Instant::now(),
            backend: Backend::None,
            compositor_state,
            xdg_shell_state,
            shm_state,
            dmabufs: crate::dmabuf::Dmabufs::new(),
            output_manager_state,
            seat_state,
            data_device_state,
            primary_selection_state,
            ext_data_control_state,
            wlr_data_control_state,
            layer_shell_state,
            xdg_decoration_state,
            viewporter_state,
            fractional_scale_state,
            xdg_foreign_state,
            xdg_dialog_state,
            layer_focus: None,
            popups: PopupManager::default(),
            seat,
            space: Space::default(),
            tree: Tree::new(tree_options),
            config,
            config_path,
            mode: DEFAULT_MODE.to_owned(),
            windows: HashMap::new(),
            next_window: 1,
            fullscreen_wanted: HashSet::new(),
            fixed_sizes: HashMap::new(),
            xwayland,
            exports_env: false,
            outputs: HashMap::new(),
            decorations: Decorations::default(),
            titles: TitleText::default(),
            cursor: Cursor::default(),
            suppressed_keys: HashSet::new(),
            pending_release: HashMap::new(),
            ipc: crate::ipc::IpcServer::default(),
            placements: ri3_core::startup::Placements::default(),
            bar: crate::bar::BarProcess::default(),
            runner: crate::runner::RunnerProcess::default(),
            settings: crate::settings::SettingsProcess::default(),
            recording_keys: false,
            lock,
            screenshots: crate::screenshot::Screenshots::default(),
            idle,
            logind: crate::logind::Logind::default(),
            displays: crate::displays::Displays::default(),
            input_devices: crate::devices::InputDevices::default(),
            theme,
            session_theme: None,
            command_output: None,
            held_notices: crate::notices::Held::default(),
            startup_failures: None,
        })
    }

    // ---- windows -------------------------------------------------------

    /// A new toplevel. It goes into the tree at its first commit, in
    /// [`Ri3::map_toplevel`], when its app id, title, parent and size are
    /// known, so window rules can match them.
    pub fn add_toplevel(&mut self, toplevel: ToplevelSurface) {
        let id = self.new_window_id();
        let window = Window::new_wayland_window(toplevel);
        window.user_data().insert_if_missing(|| id);
        self.windows.insert(id, window);
    }

    /// A fresh window id.
    pub fn new_window_id(&mut self) -> WindowId {
        let id = WindowId(self.next_window);
        self.next_window += 1;
        id
    }

    /// Puts window `id` into the tree where the window rules, `[floating]`
    /// and `[[startup]]` say. Does nothing if it is there already.
    pub fn map_toplevel(&mut self, id: WindowId) {
        if self.tree.window_node(id).is_some() {
            return;
        }
        let Some(toplevel) = self.windows.get(&id).and_then(|w| w.toplevel()).cloned() else {
            return;
        };
        let launch = self.startup_launch(toplevel.wl_surface());
        let (info, placement) = self.placement_of(&toplevel, launch);
        if let Some(size) = placement.preferred {
            self.fixed_sizes.insert(id, size);
        }
        info!(
            "window {} `{}`: {}{}",
            id.0,
            info.app_id,
            if placement.floating {
                "floating"
            } else {
                "tiled"
            },
            placement
                .workspace
                .map(|n| format!(", workspace {n}"))
                .unwrap_or_default()
        );
        self.place_window(id, info, &placement);
    }

    /// Puts a new window into the tree as `placement` says; one that
    /// asked to be fullscreen before opens fullscreen.
    pub fn place_window(&mut self, id: WindowId, info: WindowInfo, placement: &Placement) {
        self.tree.add_window_placed(id, info, placement);
        if self.fullscreen_wanted.remove(&id)
            && let Err(e) = self.tree.set_window_fullscreen(id, true)
        {
            warn!("window {}: {e}", id.0);
        }
        self.relayout();
    }

    /// A window's own request to be fullscreen or to leave it
    /// (`spec/window-management.md`). One not placed yet opens
    /// fullscreen. Returns whether the tree changed; if not, the caller
    /// still answers the request.
    pub fn request_fullscreen(&mut self, id: WindowId, enable: bool) -> bool {
        if self.tree.window_node(id).is_none() {
            if enable {
                self.fullscreen_wanted.insert(id);
            } else {
                self.fullscreen_wanted.remove(&id);
            }
            return false;
        }
        match self.tree.set_window_fullscreen(id, enable) {
            Ok(true) => {
                info!(
                    "window {}: {} fullscreen by request",
                    id.0,
                    if enable { "enters" } else { "leaves" }
                );
                self.relayout();
                true
            }
            Ok(false) => false,
            Err(e) => {
                warn!("window {}: {e}", id.0);
                false
            }
        }
    }

    /// What a toplevel is (`[[window]]` rules see it) and where it goes.
    fn placement_of(
        &self,
        toplevel: &ToplevelSurface,
        launch: Option<rules::Launch>,
    ) -> (WindowInfo, Placement) {
        let info = toplevel_info(toplevel);
        let parent = toplevel.parent().and_then(|p| self.window_id_for(&p));
        let (min, max, modal) = with_states(toplevel.wl_surface(), |states| {
            let modal = states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|d| d.lock().ok())
                .is_some_and(|d| d.modal);
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let c = cached.current();
            (c.min_size, c.max_size, modal)
        });
        let sized = min.w > 0 && min.h > 0;
        let new = NewWindow {
            app_id: &info.app_id,
            title: &info.title,
            class: None,
            instance: None,
            parent,
            fixed_size: sized && min == max,
            modal,
            preferred: (sized && min == max).then_some((min.w, min.h)),
        };
        let mut placement = rules::placement(
            &self.config.rules,
            self.tree.options.floating.dialogs(),
            &new,
            launch,
        );
        placement.min_size = sized.then_some((min.w, min.h));
        (info, placement)
    }

    /// A placed window got a parent or became modal: a tiled window that
    /// is a dialog now floats, as it would have when it opened.
    pub fn recheck_dialog(&mut self, toplevel: &ToplevelSurface) {
        let Some(id) = self.window_id_for(toplevel.wl_surface()) else {
            return;
        };
        let Some(node) = self.tree.window_node(id) else {
            // Not placed yet: its first commit places it.
            return;
        };
        if self.tree.is_floating(node) {
            return;
        }
        let (info, placement) = self.placement_of(toplevel, None);
        self.float_if_dialog(id, &info, &placement);
    }

    /// Called at a placed window's commits. GTK 3 dialogs such as the
    /// keyring's password prompt name their fixed size only after their
    /// first configure: the window becomes a dialog then, and a floating
    /// one takes that size. It follows later sizes, but a window the user
    /// tiled meanwhile stays tiled.
    pub fn recheck_fixed_size(&mut self, id: WindowId, toplevel: &ToplevelSurface) {
        let Some(size) = fixed_size(toplevel) else {
            return;
        };
        let known = self.fixed_sizes.get(&id).copied();
        if known == Some(size) || self.tree.is_window_fullscreen(id) {
            return;
        }
        let Some(node) = self.tree.window_node(id) else {
            return;
        };
        self.fixed_sizes.insert(id, size);
        let (info, placement) = self.placement_of(toplevel, None);
        if self.tree.is_floating(node) {
            if let Err(e) = self.tree.refit_floating(id, &placement, known.is_none()) {
                warn!("window {}: {e}", id.0);
            }
            self.relayout();
        } else if known.is_none() {
            self.float_if_dialog(id, &info, &placement);
        }
    }

    /// A placed tiled window whose `placement` now floats (it turned out
    /// to be a dialog) floats, as it would have when it opened.
    pub fn float_if_dialog(&mut self, id: WindowId, info: &WindowInfo, placement: &Placement) {
        let Some(node) = self.tree.window_node(id) else {
            return;
        };
        if self.tree.is_floating(node) || !placement.floating {
            return;
        }
        info!("window {} `{}`: a dialog, floats", id.0, info.app_id);
        if let Err(e) = self.tree.float_placed(id, placement) {
            warn!("window {}: {e}", id.0);
        }
        self.relayout();
    }

    pub fn remove_toplevel(&mut self, toplevel: &ToplevelSurface) {
        if let Some(id) = self.window_id_for(toplevel.wl_surface()) {
            self.forget_window(id);
        }
    }

    /// A window closed: out of the tree and the space.
    pub fn forget_window(&mut self, id: WindowId) {
        self.fullscreen_wanted.remove(&id);
        self.fixed_sizes.remove(&id);
        if let Some(w) = self.windows.remove(&id) {
            self.space.unmap_elem(&w);
        }
        let _ = self.tree.remove_window(id);
        self.relayout();
    }

    pub fn update_toplevel_info(&mut self, toplevel: &ToplevelSurface) {
        if let Some(id) = self.window_id_for(toplevel.wl_surface()) {
            let _ = self.tree.set_window_info(id, toplevel_info(toplevel));
            self.emit_tree_events();
        }
    }

    pub fn window_id_for(&self, surface: &WlSurface) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, w)| w.wl_surface().is_some_and(|s| *s == *surface))
            .map(|(&id, _)| id)
    }

    pub fn window_id_of(window: &Window) -> Option<WindowId> {
        window.user_data().get::<WindowId>().copied()
    }

    // ---- outputs -------------------------------------------------------

    pub fn add_output(&mut self, output: Output, rect: Rect) {
        self.cancel_screenshot();
        let name = output.name();
        self.space.map_output(&output, (rect.x, rect.y));
        self.outputs.insert(name.clone(), output);
        self.tree.add_output(&name, rect);
        // Panels on it set the area for windows; this also lays out.
        self.arrange_layers();
    }

    /// Forgets an unplugged output. Its workspaces move to another one;
    /// its panels are asked to close.
    pub fn remove_output(&mut self, output: &Output) {
        self.cancel_screenshot();
        let name = output.name();
        {
            // Taken off at once: a client may never destroy a closed
            // surface, and an output turned on again has the same map.
            let mut map = layer_map_for_output(output);
            let layers: Vec<_> = map.layers().cloned().collect();
            for layer in layers {
                layer.layer_surface().send_close();
                if self.layer_focus.as_ref() == Some(layer.wl_surface()) {
                    self.layer_focus = None;
                }
                map.unmap_layer(&layer);
            }
        }
        self.space.unmap_output(output);
        self.outputs.remove(&name);
        if let Err(e) = self.tree.remove_output(&name) {
            warn!("{e}");
        }
        self.arrange_layers();
    }

    // ---- applying the tree ---------------------------------------------

    /// Makes Wayland match the tree: window sizes and states, what is
    /// visible, and keyboard focus. Call after every tree change.
    pub fn relayout(&mut self) {
        let focus = self.tree.keyboard_focus();
        let mut visible = HashSet::new();
        let mut floating_on_top = Vec::new();
        let mut x11 = Vec::new();

        for (_, layout) in self.tree.layout_all() {
            for frame in &layout.frames {
                let Some(window) = self.windows.get(&frame.window) else {
                    continue;
                };
                visible.insert(frame.window);
                let c = frame.content;
                if let Some(toplevel) = window.toplevel() {
                    toplevel.with_pending_state(|s| {
                        s.size = Some(Size::from((c.width, c.height)));
                        let tiled = !frame.floating && !frame.fullscreen;
                        for st in [
                            xdg_toplevel::State::TiledLeft,
                            xdg_toplevel::State::TiledRight,
                            xdg_toplevel::State::TiledTop,
                            xdg_toplevel::State::TiledBottom,
                        ] {
                            if tiled {
                                s.states.set(st);
                            } else {
                                s.states.unset(st);
                            }
                        }
                        if frame.fullscreen {
                            s.states.set(xdg_toplevel::State::Fullscreen);
                        } else {
                            s.states.unset(xdg_toplevel::State::Fullscreen);
                        }
                    });
                    window.set_activated(focus == Some(frame.window));
                    if toplevel.is_initial_configure_sent() {
                        toplevel.send_pending_configure();
                    }
                } else if let Some(surface) = window.x11_surface() {
                    let rect = Rectangle::new((c.x, c.y).into(), (c.width, c.height).into());
                    x11.push((
                        surface.clone(),
                        rect,
                        frame.fullscreen,
                        focus == Some(frame.window),
                    ));
                }
                // The space places a window by its geometry (without
                // client-side shadows) and subtracts the geometry's offset
                // itself, for drawing and for input alike.
                let loc: Point<i32, Logical> = Point::from((c.x, c.y));
                if frame.floating {
                    floating_on_top.push((window.clone(), loc));
                } else {
                    self.space.map_element(window.clone(), loc, false);
                }
            }
        }
        for (surface, rect, fullscreen, activated) in x11 {
            self.configure_x11(&surface, rect, fullscreen, activated);
        }
        // Floating windows go above tiled ones, in their order.
        for (window, loc) in floating_on_top {
            self.space.map_element(window, loc, false);
        }
        let hidden: Vec<Window> = self
            .windows
            .iter()
            .filter(|(id, _)| !visible.contains(id))
            .map(|(_, w)| w.clone())
            .collect();
        for w in hidden {
            self.space.unmap_elem(&w);
        }
        self.space.refresh();

        let target: Option<KeyboardFocus> = if self.lock.is_locked() {
            self.lock_keyboard_target().map(KeyboardFocus::from)
        } else {
            self.layer_keyboard_focus()
                .map(KeyboardFocus::from)
                .or_else(|| {
                    let window = focus.and_then(|id| self.windows.get(&id))?;
                    match window.x11_surface() {
                        Some(x) => Some(KeyboardFocus::X11(x.clone())),
                        None => window.toplevel().map(|t| t.wl_surface().clone().into()),
                    }
                })
        };
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        if keyboard.current_focus() != target {
            keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
        }
        self.emit_tree_events();
        self.backend.request_redraw();
    }

    // ---- commands ------------------------------------------------------

    /// Runs commands from a key binding or IPC, then applies
    /// their effects and the new tree.
    pub fn run_commands(&mut self, commands: &[Command]) -> Result<(), String> {
        let output_before = self.tree.focused_output();
        let effects = command::run_parsed(&mut self.tree, commands).map_err(|e| e.to_string())?;
        // The tree has changed already: apply every effect and the layout
        // even when one effect fails, then report the first failure.
        let mut result = Ok(());
        for effect in effects {
            if let Err(e) = self.apply_effect(effect)
                && result.is_ok()
            {
                result = Err(e);
            }
        }
        self.relayout();
        self.warp_pointer(output_before);
        result
    }

    /// `[windows] mouse-warping` (RFC 0017): after a command moved the
    /// focus to another output, the pointer goes to the middle of the
    /// focused window, or of the usable area of an empty workspace.
    fn warp_pointer(&mut self, output_before: NodeId) {
        if self.lock.is_locked() || self.layer_keyboard_focus().is_some() {
            return;
        }
        let output = self.tree.focused_output();
        if !self.tree.contains(output_before) || !self.tree.contains(output) {
            return;
        }
        let focus = self.tree.keyboard_focus();
        let target = self
            .tree
            .layout(output)
            .frames
            .iter()
            .find(|f| Some(f.window) == focus)
            .map_or_else(|| self.tree.output_usable(output), |f| f.rect);
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let at = pointer.current_location();
        if let Some((x, y)) =
            self.tree
                .options
                .mouse_warping
                .warp(output != output_before, target, (at.x, at.y))
        {
            let time = u32::try_from(self.start_time.elapsed().as_millis()).unwrap_or(u32::MAX);
            self.pointer_motion((x, y).into(), time);
        }
    }

    fn apply_effect(&mut self, effect: Effect) -> Result<(), String> {
        match effect {
            Effect::Close(id) => {
                if let Some(w) = self.windows.get(&id) {
                    if let Some(t) = w.toplevel() {
                        t.send_close();
                    } else if let Some(x) = w.x11_surface()
                        && let Err(e) = x.close()
                    {
                        warn!("window {}: close: {e}", id.0);
                    }
                }
            }
            Effect::Spawn(cmd) => {
                self.spawn(&cmd);
            }
            Effect::Exit => {
                info!("exit");
                self.stop_bar();
                self.stop_runner();
                self.loop_signal.stop();
            }
            Effect::Reload => {
                // The `reload` command, from any source, tells how it
                // went; reloads inside other commands do not.
                let result = self.reload_and_tell();
                let notice = match &result {
                    Ok(()) => Notice::reloaded(&self.config.warnings),
                    Err(e) => Notice::reload_failed(&e.to_string()),
                };
                self.notice(&notice);
                result.map_err(reload_error)?;
            }
            Effect::Notice(notice) => self.notify(&notice)?,
            Effect::Power(action) => self.power(action)?,
            Effect::Screenshot(s) => self.screenshot(s)?,
            Effect::Theme(t) => self.theme_command(&t)?,
            Effect::Mode(m) => {
                if !self.config.modes.contains_key(&m) {
                    return Err(format!("no mode named `{m}`"));
                }
                info!("mode {m}");
                self.mode.clone_from(&m);
                self.emit(&[Event::Mode { name: m }]);
            }
            Effect::Ui(action) => {
                if !self.ipc.has_subscriber(EventKind::Ui) {
                    return Err(format!("`{}`: no ri3-status is running", action.name()));
                }
                if action == UiAction::SessionDialog {
                    return self.session_dialog();
                }
                let output = self.focused_output_name();
                self.emit(&[Event::ui(action, output)]);
            }
            Effect::Runner => self.toggle_runner()?,
            Effect::Settings(page) => self.open_settings(page)?,
            Effect::KeyboardLayout(switch) => self.switch_keyboard_layout(switch)?,
            Effect::Lock => self.lock_session()?,
            Effect::Output { output, change } => self.change_output(&output, change)?,
        }
        Ok(())
    }

    /// Starts a program through `sh -c`, with this session's environment.
    /// Returns its process id.
    /// `sh -c cmd` with the session's environment: `WAYLAND_DISPLAY`,
    /// `DISPLAY` while Xwayland runs, `XDG_CURRENT_DESKTOP`,
    /// `XDG_SESSION_TYPE` and `RI3_SOCK`.
    pub fn process(&self, cmd: &str) -> Process {
        let mut p = Process::new("sh");
        p.arg("-c").arg(cmd);
        self.session_env(&mut p);
        p
    }

    /// Sets the session's environment on `p`.
    pub fn session_env(&self, p: &mut Process) {
        p.env("WAYLAND_DISPLAY", &self.socket_name)
            .env("XDG_CURRENT_DESKTOP", "ri3")
            .env("XDG_SESSION_TYPE", "wayland");
        // Only ri3's own Xwayland: never an X server of a session around.
        match self.xwayland.display {
            Some(n) => p.env("DISPLAY", format!(":{n}")),
            None => p.env_remove("DISPLAY"),
        };
        if let Some(sock) = &self.ipc.path {
            p.env(SOCKET_ENV, sock);
        }
    }

    pub fn spawn(&self, cmd: &str) -> Option<u32> {
        info!("exec {cmd}");
        match self.process(cmd).spawn() {
            // A thread reaps the child, so it does not stay a zombie.
            Ok(mut child) => {
                let pid = child.id();
                std::thread::spawn(move || child.wait());
                Some(pid)
            }
            Err(e) => {
                warn!("exec `{cmd}`: {e}");
                None
            }
        }
    }

    /// `reload`: reads the config again and tells everyone who follows
    /// it. On error the old config stays.
    pub fn reload_config(&mut self) -> Result<(), String> {
        self.reload_and_tell().map_err(reload_error)
    }

    fn reload_and_tell(&mut self) -> Result<(), ConfigError> {
        let old_bar = self.config.bar.clone();
        self.reload()?;
        self.emit(&[Event::Reload]);
        if self.config.bar != old_bar {
            self.emit(&[Event::Bar]);
            self.bar_config_changed(&old_bar);
        }
        self.reload_theme();
        Ok(())
    }

    /// Reads the config file again. On error the old config stays.
    pub fn reload(&mut self) -> Result<(), ConfigError> {
        let config = match &self.config_path {
            Some(p) => Config::load(p)?,
            None => Config::default(),
        };
        check_key_names(&config)?;
        self.check_displays(&config.outputs)
            .map_err(|message| ConfigError {
                line: None,
                message: format!("[output]: {message}"),
                ..Default::default()
            })?;
        for w in &config.warnings {
            warn!("config: {w}");
        }
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        if config.keyboard != self.config.keyboard {
            keyboard
                .set_xkb_config(self, xkb_config(&config))
                .map_err(|e| ConfigError {
                    line: None,
                    message: format!("keyboard layout `{}`: {e}", config.keyboard.layout),
                    ..Default::default()
                })?;
            keyboard.change_repeat_info(
                i32::try_from(config.keyboard.repeat_rate).unwrap_or(30),
                i32::try_from(config.keyboard.repeat_delay).unwrap_or(300),
            );
        }
        if config.idle != self.config.idle {
            self.idle.timer.set_config(config.idle, Instant::now());
        }
        self.tree.options.focus_wrap = config.tree.focus_wrap;
        self.tree.options.auto_back_and_forth = config.tree.auto_back_and_forth;
        self.tree.options.border = config.tree.border;
        self.tree.options.floating_border = config.tree.floating_border;
        self.tree.options.hide_edge_borders = config.tree.hide_edge_borders;
        self.tree.options.mouse_warping = config.tree.mouse_warping;
        self.tree.options.floating_step = config.tree.floating_step;
        self.tree.options.floating = config.tree.floating;
        self.tree
            .options
            .workspaces
            .clone_from(&config.tree.workspaces);
        if !config.modes.contains_key(&self.mode) {
            self.mode = DEFAULT_MODE.to_owned();
        }
        let outputs_changed =
            config.outputs != self.config.outputs || !self.displays.overrides.is_empty();
        let inputs_changed = config.inputs != self.config.inputs;
        self.config = config;
        if outputs_changed {
            self.displays.overrides.clear();
            self.apply_displays();
        }
        if inputs_changed {
            self.input_devices.reconfigure(&self.config.inputs);
        }
        info!("config reloaded");
        Ok(())
    }
}

/// The error of a failed `reload`, as its reply says it.
fn reload_error(e: ConfigError) -> String {
    format!("reload: {e}; the old config stays")
}

pub fn xkb_config(config: &Config) -> XkbConfig<'_> {
    let k = &config.keyboard;
    XkbConfig {
        layout: &k.layout,
        variant: &k.variant,
        options: (!k.options.is_empty()).then(|| k.options.clone()),
        ..XkbConfig::default()
    }
}

/// Rejects bindings whose key is not an XKB key name.
pub fn check_key_names(config: &Config) -> Result<(), ConfigError> {
    for bindings in config.modes.values() {
        for b in bindings {
            if let Key::Sym(name) = &b.combo.key
                && xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE).raw() == 0
            {
                return Err(ConfigError {
                    line: b.line,
                    file: b.file.clone(),
                    message: format!("unknown key `{name}` in `{}`", b.combo),
                });
            }
        }
    }
    Ok(())
}

/// The size of a toplevel that cannot be resized: its minimum and maximum
/// size are the same.
fn fixed_size(toplevel: &ToplevelSurface) -> Option<(i32, i32)> {
    with_states(toplevel.wl_surface(), |states| {
        let mut cached = states.cached_state.get::<SurfaceCachedState>();
        let c = cached.current();
        (c.min_size.w > 0 && c.min_size.h > 0 && c.min_size == c.max_size)
            .then_some((c.min_size.w, c.min_size.h))
    })
}

fn toplevel_info(toplevel: &ToplevelSurface) -> WindowInfo {
    with_states(toplevel.wl_surface(), |states| {
        let data = states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|d| d.lock().ok());
        WindowInfo {
            app_id: data
                .as_ref()
                .and_then(|d| d.app_id.clone())
                .unwrap_or_default(),
            title: data
                .as_ref()
                .and_then(|d| d.title.clone())
                .unwrap_or_default(),
        }
    })
}

/// So `insert_client` can be called with the right data.
pub fn client_data() -> Arc<ClientState> {
    Arc::new(ClientState::default())
}
