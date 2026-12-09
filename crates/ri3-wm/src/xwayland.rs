//! Xwayland: X11 programs, their windows in the tree, and the clipboard
//! and primary selection shared with Wayland programs (RFC 0018,
//! `spec/window-management.md`, "X11 windows").

use std::os::fd::OwnedFd;
use std::process::Stdio;
use std::time::Duration;

use ri3_core::rules::{self, NewWindow};
use ri3_core::tree::{Placement, WindowId, WindowInfo};
use smithay::desktop::Window;
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle};
use smithay::wayland::selection::SelectionTarget;
use smithay::wayland::selection::data_device::{
    clear_data_device_selection, current_data_device_selection_userdata,
    request_data_device_client_selection, set_data_device_selection,
};
use smithay::wayland::selection::primary_selection::{
    clear_primary_selection, current_primary_selection_userdata, request_primary_client_selection,
    set_primary_selection,
};
use smithay::wayland::xwayland_shell::{XWaylandShellHandler, XWaylandShellState};
use smithay::xwayland::xwm::{Reorder, ResizeEdge, WmWindowProperty, WmWindowType, XwmId};
use smithay::xwayland::{X11Surface, X11Wm, XWayland, XWaylandEvent, XwmHandler};
use tracing::{info, warn};

use crate::screenshot::SelectionData;
use crate::state::Ri3;

/// How long `[[startup]]` programs wait for Xwayland, so they get
/// `DISPLAY`.
const STARTUP_WAIT: Duration = Duration::from_secs(5);

pub struct Xwayland {
    pub shell_state: XWaylandShellState,
    /// The window manager, once Xwayland is ready. It is kept after
    /// Xwayland exits, so smithay always finds it (`xwm_state`).
    wm: Option<X11Wm>,
    /// The display number while Xwayland runs: `DISPLAY=:<n>`.
    pub display: Option<u32>,
    /// Override-redirect windows (menus, tooltips) shown, bottom first.
    pub overrides: Vec<X11Surface>,
    /// `[[startup]]` programs wait for Xwayland.
    startup_held: bool,
    handle: Option<LoopHandle<'static, Ri3>>,
}

impl Xwayland {
    pub fn new(shell_state: XWaylandShellState) -> Self {
        Self {
            shell_state,
            wm: None,
            display: None,
            overrides: Vec::new(),
            startup_held: false,
            handle: None,
        }
    }

    /// The window manager while Xwayland runs.
    fn wm(&mut self) -> Option<&mut X11Wm> {
        if self.display.is_some() {
            self.wm.as_mut()
        } else {
            None
        }
    }
}

/// Starts Xwayland unless `[xwayland] enabled = false`. A missing
/// `Xwayland` is logged once; the session runs without it.
pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    state.xwayland.handle = Some(handle.clone());
    if !state.config.xwayland.enabled {
        info!("xwayland: off (`[xwayland] enabled = false`)");
        return Ok(());
    }
    let (xwayland, client) = match XWayland::spawn(
        &state.display_handle,
        None,
        std::iter::empty::<(String, String)>(),
        true,
        Stdio::null(),
        Stdio::null(),
        |_| (),
    ) {
        Ok(x) => x,
        Err(e) => {
            warn!("xwayland: cannot start `Xwayland` ({e}); X11 programs will not run");
            return Ok(());
        }
    };
    let wm_handle = handle.clone();
    handle
        .insert_source(xwayland, move |event, (), state| match event {
            XWaylandEvent::Ready {
                x11_socket,
                display_number,
            } => {
                match X11Wm::start_wm(wm_handle.clone(), x11_socket, client.clone()) {
                    Ok(wm) => {
                        info!("xwayland: ready on DISPLAY=:{display_number}");
                        state.xwayland.wm = Some(wm);
                        state.xwayland.display = Some(display_number);
                        state.xwayland_ready();
                    }
                    Err(e) => warn!("xwayland: window manager: {e}"),
                }
                state.release_startup();
            }
            XWaylandEvent::Error => {
                warn!("xwayland: Xwayland exited before it was ready");
                state.release_startup();
            }
        })
        .map_err(|e| format!("xwayland source: {e}"))?;
    state.xwayland.startup_held = true;
    handle
        .insert_source(Timer::from_duration(STARTUP_WAIT), |_, (), state| {
            if state.xwayland.startup_held {
                warn!("xwayland: not ready after {STARTUP_WAIT:?}; startup programs start without DISPLAY");
            }
            state.release_startup();
            TimeoutAction::Drop
        })
        .map_err(|e| format!("xwayland timer: {e}"))?;
    Ok(())
}

impl Ri3 {
    /// Starts the `[[startup]]` programs now, unless they wait for
    /// Xwayland; then they start when it is ready.
    pub fn start_session_programs(&mut self) {
        if !self.xwayland.startup_held {
            self.run_startup();
        }
    }

    fn release_startup(&mut self) {
        if std::mem::take(&mut self.xwayland.startup_held) {
            self.run_startup();
        }
    }

    /// Xwayland is ready: `DISPLAY` reaches the session's services.
    fn xwayland_ready(&mut self) {
        if self.exports_env {
            self.export_session_env();
        }
    }

    /// The window id of an X11 window ri3 manages.
    pub fn x11_window_id(&self, surface: &X11Surface) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, w)| w.x11_surface() == Some(surface))
            .map(|(&id, _)| id)
    }

    /// Puts a mapped X11 window into the tree, as rules say.
    fn add_x11_window(&mut self, surface: X11Surface) {
        if self.x11_window_id(&surface).is_some() {
            return;
        }
        let id = self.new_window_id();
        let window = Window::new_x11_window(surface.clone());
        window.user_data().insert_if_missing(|| id);
        self.windows.insert(id, window);
        if surface.is_fullscreen() {
            self.fullscreen_wanted.insert(id);
        }
        let launch = surface.pid().and_then(|pid| self.launch_for_pid(pid));
        let (info, placement) = self.x11_placement(&surface, launch);
        info!(
            "window {} `{}` (X11): {}{}",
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

    /// What an X11 window is for `[[window]]` rules, and where it goes.
    fn x11_placement(
        &self,
        surface: &X11Surface,
        launch: Option<rules::Launch>,
    ) -> (WindowInfo, Placement) {
        let info = x11_info(surface);
        let class = surface.class();
        let instance = surface.instance();
        let parent = surface.is_transient_for().and_then(|parent| {
            self.windows
                .iter()
                .find(|(_, w)| w.x11_surface().is_some_and(|x| x.window_id() == parent))
                .map(|(&id, _)| id)
        });
        let (min, max) = (surface.min_size(), surface.max_size());
        let fixed = min.is_some_and(|m| m.w > 0 && m.h > 0) && min == max;
        let dialog_type = matches!(
            surface.window_type(),
            Some(
                WmWindowType::Dialog
                    | WmWindowType::Utility
                    | WmWindowType::Toolbar
                    | WmWindowType::Splash
            )
        );
        let size = surface.geometry().size;
        let new = NewWindow {
            app_id: &info.app_id,
            title: &info.title,
            class: Some(&class),
            instance: Some(&instance),
            parent,
            fixed_size: fixed,
            modal: surface.is_popup() || dialog_type,
            preferred: (size.w > 0 && size.h > 0).then_some((size.w, size.h)),
        };
        let mut placement = rules::placement(
            &self.config.rules,
            self.tree.options.floating.dialogs(),
            &new,
            launch,
        );
        placement.min_size = min.filter(|m| m.w > 0 && m.h > 0).map(|m| (m.w, m.h));
        (info, placement)
    }

    /// An X11 window went away: out of the tree.
    fn remove_x11_window(&mut self, surface: &X11Surface) {
        self.xwayland.overrides.retain(|o| o != surface);
        if let Some(id) = self.x11_window_id(surface) {
            self.forget_window(id);
        }
        self.backend.request_redraw();
    }

    /// Makes an X11 window match its frame: place, size, fullscreen and
    /// activation. Called from `relayout`.
    pub fn configure_x11(
        &mut self,
        surface: &X11Surface,
        rect: Rectangle<i32, Logical>,
        fullscreen: bool,
        activated: bool,
    ) {
        if surface.geometry() != rect
            && let Err(e) = surface.configure(rect)
        {
            warn!("xwayland: configure: {e}");
        }
        if surface.is_fullscreen() != fullscreen
            && let Err(e) = surface.set_fullscreen(fullscreen)
        {
            warn!("xwayland: fullscreen: {e}");
        }
        if surface.is_activated() != activated {
            if let Err(e) = surface.set_activated(activated) {
                warn!("xwayland: activate: {e}");
            }
            if activated
                && let Some(wm) = self.xwayland.wm()
                && let Err(e) = wm.raise_window(surface)
            {
                warn!("xwayland: raise: {e}");
            }
        }
    }

    /// A window's own fullscreen request; one that changes nothing is
    /// answered with the state it has.
    fn x11_fullscreen(&mut self, surface: &X11Surface, enable: bool) {
        let Some(id) = self.x11_window_id(surface) else {
            return;
        };
        if !self.request_fullscreen(id, enable)
            && let Err(e) = surface.set_fullscreen(self.tree.is_window_fullscreen(id))
        {
            warn!("xwayland: fullscreen: {e}");
        }
    }

    /// Override-redirect windows on top of everything, topmost first,
    /// with their place in global coordinates.
    pub fn override_windows(&self) -> impl Iterator<Item = (&X11Surface, Point<i32, Logical>)> {
        self.xwayland
            .overrides
            .iter()
            .rev()
            .filter(|o| o.alive())
            .map(|o| (o, o.geometry().loc))
    }

    /// The override-redirect window under `pos`, with its surface.
    pub fn override_surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        use smithay::desktop::space::SpaceElement;
        self.override_windows().find_map(|(o, loc)| {
            let local = pos - loc.to_f64();
            if !o.geometry().to_f64().contains(pos) || !o.is_in_input_region(&local) {
                return None;
            }
            o.wl_surface().map(|s| (s, loc.to_f64()))
        })
    }

    /// A Wayland client set the clipboard or the primary selection: X11
    /// programs get it too.
    pub fn wayland_selection_to_x11(
        &mut self,
        ty: SelectionTarget,
        mime_types: Option<Vec<String>>,
    ) {
        if let Some(wm) = self.xwayland.wm()
            && let Err(e) = wm.new_selection(ty, mime_types)
        {
            warn!("xwayland: selection: {e}");
        }
    }

    /// A Wayland client reads a selection an X11 program holds.
    pub fn x11_selection_to_wayland(
        &mut self,
        ty: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
    ) {
        let Some(handle) = self.xwayland.handle.clone() else {
            return;
        };
        if let Some(wm) = self.xwayland.wm()
            && let Err(e) = wm.send_selection(ty, mime_type, fd, handle)
        {
            warn!("xwayland: paste from X11: {e}");
        }
    }
}

/// An X11 window's title and class; the class is its `app_id` in IPC.
fn x11_info(surface: &X11Surface) -> WindowInfo {
    WindowInfo {
        app_id: surface.class(),
        title: surface.title(),
    }
}

impl XWaylandShellHandler for Ri3 {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xwayland.shell_state
    }

    fn surface_associated(&mut self, _xwm: XwmId, _surface: WlSurface, window: X11Surface) {
        // Now it can be drawn and take the keyboard.
        if self.x11_window_id(&window).is_some() {
            self.relayout();
        }
        self.backend.request_redraw();
    }
}

impl XwmHandler for Ri3 {
    #[allow(clippy::expect_used)]
    fn xwm_state(&mut self, _xwm: XwmId) -> &mut X11Wm {
        // smithay asks only from the window manager's own event source,
        // which exists only after `start_wm`, whose result is stored at
        // once and never taken away.
        self.xwayland
            .wm
            .as_mut()
            .expect("smithay asks for the X11Wm only after it started")
    }

    fn new_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn new_override_redirect_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn map_window_request(&mut self, _xwm: XwmId, window: X11Surface) {
        if let Err(e) = window.set_mapped(true) {
            warn!("xwayland: map: {e}");
            return;
        }
        self.add_x11_window(window);
    }

    fn mapped_override_redirect_window(&mut self, _xwm: XwmId, window: X11Surface) {
        if !self.xwayland.overrides.contains(&window) {
            self.xwayland.overrides.push(window);
        }
        self.backend.request_redraw();
    }

    fn unmapped_window(&mut self, _xwm: XwmId, window: X11Surface) {
        if !window.is_override_redirect()
            && let Err(e) = window.set_mapped(false)
        {
            warn!("xwayland: unmap: {e}");
        }
        self.remove_x11_window(&window);
    }

    fn destroyed_window(&mut self, _xwm: XwmId, window: X11Surface) {
        self.remove_x11_window(&window);
    }

    fn configure_request(
        &mut self,
        _xwm: XwmId,
        window: X11Surface,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _reorder: Option<Reorder>,
    ) {
        // A managed window keeps the place the tree gives it; it is told
        // so again. One not mapped yet gets what it asks for.
        if self.x11_window_id(&window).is_some() {
            if let Err(e) = window.configure(None) {
                warn!("xwayland: configure: {e}");
            }
            return;
        }
        let mut g = window.geometry();
        let size = |v: u32| i32::try_from(v).unwrap_or(i32::MAX).max(1);
        g.loc.x = x.unwrap_or(g.loc.x);
        g.loc.y = y.unwrap_or(g.loc.y);
        g.size.w = w.map_or(g.size.w, size);
        g.size.h = h.map_or(g.size.h, size);
        if let Err(e) = window.configure(g) {
            warn!("xwayland: configure: {e}");
        }
    }

    fn configure_notify(
        &mut self,
        _xwm: XwmId,
        window: X11Surface,
        _geometry: Rectangle<i32, Logical>,
        _above: Option<u32>,
    ) {
        if window.is_override_redirect() {
            self.backend.request_redraw();
        }
    }

    fn property_notify(&mut self, _xwm: XwmId, window: X11Surface, property: WmWindowProperty) {
        let Some(id) = self.x11_window_id(&window) else {
            return;
        };
        match property {
            WmWindowProperty::Title | WmWindowProperty::Class => {
                let _ = self.tree.set_window_info(id, x11_info(&window));
                self.emit_tree_events();
                self.backend.request_redraw();
            }
            WmWindowProperty::TransientFor | WmWindowProperty::WindowType => {
                let (info, placement) = self.x11_placement(&window, None);
                self.float_if_dialog(id, &info, &placement);
            }
            _ => {}
        }
    }

    fn fullscreen_request(&mut self, _xwm: XwmId, window: X11Surface) {
        self.x11_fullscreen(&window, true);
    }

    fn unfullscreen_request(&mut self, _xwm: XwmId, window: X11Surface) {
        self.x11_fullscreen(&window, false);
    }

    fn resize_request(
        &mut self,
        _xwm: XwmId,
        _window: X11Surface,
        _button: u32,
        _edge: ResizeEdge,
    ) {
    }

    fn move_request(&mut self, _xwm: XwmId, _window: X11Surface, _button: u32) {}

    fn allow_selection_access(&mut self, _xwm: XwmId, _selection: SelectionTarget) -> bool {
        // VirtualBox reads the clipboard without having the focus.
        true
    }

    fn send_selection(
        &mut self,
        _xwm: XwmId,
        selection: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
    ) {
        // A screenshot is ri3's own: no Wayland client to ask.
        let screenshot = match selection {
            SelectionTarget::Clipboard => current_data_device_selection_userdata(&self.seat)
                .and_then(|d| match &*d {
                    SelectionData::Screenshot(png) => Some(png.clone()),
                    SelectionData::X11 => None,
                }),
            SelectionTarget::Primary => None,
        };
        if let Some(png) = screenshot {
            crate::screenshot::send(png, fd);
            return;
        }
        let result = match selection {
            SelectionTarget::Clipboard => {
                request_data_device_client_selection(&self.seat, mime_type, fd)
                    .map_err(|e| e.to_string())
            }
            SelectionTarget::Primary => request_primary_client_selection(&self.seat, mime_type, fd)
                .map_err(|e| e.to_string()),
        };
        if let Err(e) = result {
            warn!("xwayland: paste into X11: {e}");
        }
    }

    fn new_selection(&mut self, _xwm: XwmId, selection: SelectionTarget, mime_types: Vec<String>) {
        let dh = &self.display_handle;
        match selection {
            SelectionTarget::Clipboard => {
                set_data_device_selection(dh, &self.seat, mime_types, SelectionData::X11);
            }
            SelectionTarget::Primary => {
                set_primary_selection(dh, &self.seat, mime_types, SelectionData::X11);
            }
        }
    }

    fn cleared_selection(&mut self, _xwm: XwmId, selection: SelectionTarget) {
        // Only a selection that came from X11 is cleared.
        let dh = &self.display_handle;
        match selection {
            SelectionTarget::Clipboard => {
                let from_x11 = current_data_device_selection_userdata(&self.seat)
                    .is_some_and(|d| matches!(*d, SelectionData::X11));
                if from_x11 {
                    clear_data_device_selection(dh, &self.seat);
                }
            }
            SelectionTarget::Primary => {
                if current_primary_selection_userdata(&self.seat).is_some() {
                    clear_primary_selection(dh, &self.seat);
                }
            }
        }
    }

    fn disconnected(&mut self, _xwm: XwmId) {
        warn!("xwayland: Xwayland exited; X11 programs are closed, new programs get no DISPLAY");
        self.xwayland.display = None;
        self.xwayland.overrides.clear();
        let x11: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|(_, w)| w.x11_surface().is_some())
            .map(|(&id, _)| id)
            .collect();
        for id in x11 {
            self.forget_window(id);
        }
    }
}
