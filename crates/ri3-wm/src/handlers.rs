//! Wayland protocol handlers: what happens when clients make requests.

use std::os::fd::OwnedFd;

use smithay::backend::renderer::utils::on_commit_buffer_handler;
use smithay::desktop::PopupKind;
use smithay::input::pointer::CursorImageStatus;
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::Output;
use smithay::reexports::wayland_server::Client;
use smithay::reexports::wayland_server::Resource;
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_seat::WlSeat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::Serial;
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    CompositorClientState, CompositorHandler, CompositorState, get_parent, is_sync_subsurface,
};
use smithay::wayland::output::OutputHandler;
use smithay::wayland::selection::{SelectionHandler, SelectionSource, SelectionTarget};
use smithay::wayland::seat::WaylandFocus;
use smithay::xwayland::XWaylandClientData;
use smithay::wayland::selection::primary_selection::{
    PrimarySelectionHandler, PrimarySelectionState, set_primary_focus,
};
use smithay::wayland::selection::data_device::{
    ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
    set_data_device_focus,
};
use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode;
use smithay::wayland::shell::xdg::decoration::XdgDecorationHandler;
use smithay::wayland::shell::xdg::dialog::XdgDialogHandler;
use smithay::wayland::xdg_foreign::{XdgForeignHandler, XdgForeignState};
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::{
    delegate_compositor, delegate_data_device, delegate_output, delegate_seat, delegate_shm,
    delegate_fractional_scale, delegate_primary_selection, delegate_viewporter, delegate_xdg_decoration,
    delegate_xdg_dialog, delegate_xdg_foreign, delegate_xdg_shell,
};
use tracing::warn;

use crate::focus::KeyboardFocus;
use crate::screenshot::SelectionData;
use crate::state::{ClientState, Ri3};

impl CompositorHandler for Ri3 {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        if let Some(x) = client.get_data::<XWaylandClientData>() {
            return &x.compositor_state;
        }
        &client
            .get_data::<ClientState>()
            .expect("every client has ClientState")
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        if self.lock_commit(surface) {
            return;
        }
        if self.layer_commit(surface) {
            self.backend.request_redraw();
            return;
        }
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            let found = self
                .windows
                .iter()
                .find(|(_, w)| w.wl_surface().is_some_and(|s| *s == root))
                .map(|(&id, w)| (id, w.clone()));
            if let Some((id, window)) = found {
                window.on_commit();
                // The first commit places the window, now that its app id,
                // title and parent are known, and asks for the first
                // configure, with the size it got.
                if let Some(t) = window.toplevel() {
                    if t.is_initial_configure_sent() {
                        self.recheck_fixed_size(id, t);
                    } else {
                        self.map_toplevel(id);
                        t.send_configure();
                    }
                }
            }
        }
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
            && let Err(e) = popup.send_configure()
        {
            warn!("popup configure: {e}");
        }
        self.backend.request_redraw();
    }
}

impl BufferHandler for Ri3 {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl ShmHandler for Ri3 {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl XdgShellHandler for Ri3 {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.add_toplevel(surface);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.remove_toplevel(&surface);
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.update_toplevel_info(&surface);
        self.backend.request_redraw();
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.update_toplevel_info(&surface);
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        if let Err(e) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            warn!("popup: {e}");
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        surface.send_repositioned(token);
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: WlSeat, _serial: Serial) {}

    fn fullscreen_request(&mut self, surface: ToplevelSurface, _output: Option<WlOutput>) {
        // Fullscreen on the window's own output; the output it names is
        // not followed (RFC 0018).
        self.toplevel_fullscreen(&surface, true);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.toplevel_fullscreen(&surface, false);
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        // Tiled windows fill their place already; the client still needs
        // an answer.
        answer_state_request(&surface);
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        // A parent set after the window was placed, such as one imported
        // through `xdg_foreign`, makes it a dialog.
        self.recheck_dialog(&surface);
    }
}

impl XdgDialogHandler for Ri3 {
    fn modal_changed(&mut self, toplevel: ToplevelSurface, is_modal: bool) {
        if is_modal {
            self.recheck_dialog(&toplevel);
        }
    }
}

impl XdgForeignHandler for Ri3 {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.xdg_foreign_state
    }
}

impl Ri3 {
    /// Follows a toplevel's fullscreen request. Relayout sends the new
    /// state; a request that changes nothing still gets a configure.
    fn toplevel_fullscreen(&mut self, surface: &ToplevelSurface, enable: bool) {
        let changed = self
            .window_id_for(surface.wl_surface())
            .is_some_and(|id| self.request_fullscreen(id, enable));
        if !changed {
            answer_state_request(surface);
        }
    }
}

/// Answers a maximize or fullscreen request with the state ri3 chose.
/// Before the window's first commit there is nothing to answer yet: the
/// first configure is sent when the window is placed (`commit`). Sending
/// it earlier would mark it sent, and the window would never be placed.
fn answer_state_request(surface: &ToplevelSurface) {
    if surface.is_initial_configure_sent() {
        surface.send_configure();
    }
}

/// ri3 draws borders and title bars itself, so it asks every client that
/// supports `xdg-decoration` to leave its own decorations out.
impl XdgDecorationHandler for Ri3 {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        server_side(&toplevel);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, _mode: DecorationMode) {
        server_side(&toplevel);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        server_side(&toplevel);
    }
}

fn server_side(toplevel: &ToplevelSurface) {
    toplevel.with_pending_state(|s| s.decoration_mode = Some(DecorationMode::ServerSide));
    if toplevel.is_initial_configure_sent() {
        toplevel.send_pending_configure();
    }
}

impl SeatHandler for Ri3 {
    type KeyboardFocus = KeyboardFocus;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&KeyboardFocus>) {
        let dh = &self.display_handle;
        let client = focused
            .and_then(KeyboardFocus::surface)
            .and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client.clone());
        set_primary_focus(dh, seat, client);
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor.status = image;
        self.backend.request_redraw();
    }
}

/// Selections a Wayland client sets reach X11 programs; ones X11
/// programs set are read through Xwayland, and a screenshot from `ri3`.
impl SelectionHandler for Ri3 {
    type SelectionUserData = SelectionData;

    fn new_selection(
        &mut self,
        ty: SelectionTarget,
        source: Option<SelectionSource>,
        _seat: Seat<Self>,
    ) {
        self.wayland_selection_to_x11(ty, source.map(|s| s.mime_types()));
    }

    fn send_selection(
        &mut self,
        ty: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
        _seat: Seat<Self>,
        data: &SelectionData,
    ) {
        match data {
            SelectionData::X11 => self.x11_selection_to_wayland(ty, mime_type, fd),
            SelectionData::Screenshot(png) => crate::screenshot::send(png.clone(), fd),
        }
    }
}

impl DataDeviceHandler for Ri3 {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl PrimarySelectionHandler for Ri3 {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.primary_selection_state
    }
}

impl smithay::wayland::selection::ext_data_control::DataControlHandler for Ri3 {
    fn data_control_state(
        &self,
    ) -> &smithay::wayland::selection::ext_data_control::DataControlState {
        &self.ext_data_control_state
    }
}

impl smithay::wayland::selection::wlr_data_control::DataControlHandler for Ri3 {
    fn data_control_state(
        &self,
    ) -> &smithay::wayland::selection::wlr_data_control::DataControlState {
        &self.wlr_data_control_state
    }
}

impl ClientDndGrabHandler for Ri3 {}

impl ServerDndGrabHandler for Ri3 {
    fn send(&mut self, _mime_type: String, _fd: OwnedFd, _seat: Seat<Self>) {}
}

impl OutputHandler for Ri3 {
    fn output_bound(&mut self, _output: Output, _wl_output: WlOutput) {}
}

delegate_compositor!(Ri3);
delegate_shm!(Ri3);
delegate_xdg_shell!(Ri3);
delegate_seat!(Ri3);
delegate_data_device!(Ri3);
delegate_primary_selection!(Ri3);
smithay::delegate_ext_data_control!(Ri3);
smithay::delegate_data_control!(Ri3);
delegate_output!(Ri3);
delegate_xdg_decoration!(Ri3);
delegate_xdg_dialog!(Ri3);
delegate_xdg_foreign!(Ri3);
delegate_viewporter!(Ri3);
smithay::delegate_xwayland_shell!(Ri3);

impl smithay::wayland::fractional_scale::FractionalScaleHandler for Ri3 {
    /// Tells the surface its output's scale; one not shown yet gets the
    /// focused output's.
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        self.initial_surface_scale(&surface);
        self.update_surface_scales();
    }
}

delegate_fractional_scale!(Ri3);
