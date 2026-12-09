//! A Wayland test client for the clipboard: a window that, once it has
//! the focus, offers a text as the clipboard and as the primary selection,
//! and records every text clipboard it is offered.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::data_device_manager::data_device::{DataDevice, DataDeviceHandler};
use smithay_client_toolkit::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use smithay_client_toolkit::data_device_manager::data_source::{
    CopyPasteSource, DataSourceHandler,
};
use smithay_client_toolkit::data_device_manager::{DataDeviceManagerState, WritePipe};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::primary_selection::PrimarySelectionManagerState;
use smithay_client_toolkit::primary_selection::device::{
    PrimarySelectionDevice, PrimarySelectionDeviceHandler,
};
use smithay_client_toolkit::primary_selection::selection::{
    PrimarySelectionSource, PrimarySelectionSourceHandler,
};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_data_device::WlDataDevice, wl_data_device_manager::DndAction, wl_data_source::WlDataSource,
    wl_output, wl_seat::WlSeat, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle, delegate_noop};
use smithay_client_toolkit::reexports::protocols::wp::primary_selection::zv1::client::{
    zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1,
    zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::xdg::window::{
    Window, WindowConfigure, WindowDecorations, WindowHandler,
};
use smithay_client_toolkit::{
    delegate_compositor, delegate_data_device, delegate_primary_selection, delegate_registry,
    delegate_xdg_shell, delegate_xdg_window, registry_handlers,
};

const TEXT: &str = "text/plain;charset=utf-8";

/// Texts of the clipboards the client was offered, newest last.
pub type Pasted = Arc<Mutex<Vec<String>>>;

/// Opens a window `app_id` that offers `clipboard` and `primary` once it
/// is placed. Returns what it reads from clipboards offered to it.
pub fn spawn(
    path: &Path,
    app_id: &'static str,
    clipboard: &'static str,
    primary: &'static str,
) -> Pasted {
    let stream = UnixStream::connect(path).expect("wayland socket");
    let pasted = Pasted::default();
    let out = pasted.clone();
    std::thread::spawn(move || run(stream, app_id, clipboard, primary, out));
    pasted
}

struct Client {
    registry: RegistryState,
    outputs: OutputState,
    _window: Window,
    devices: DataDeviceManagerState,
    device: DataDevice,
    primary_device: PrimarySelectionDevice,
    primary_manager: PrimarySelectionManagerState,
    clipboard: &'static str,
    primary: &'static str,
    /// Kept alive: dropping a source takes the selection away.
    sources: (Option<CopyPasteSource>, Option<PrimarySelectionSource>),
    configured: bool,
    pasted: Pasted,
}

fn run(
    stream: UnixStream,
    app_id: &str,
    clipboard: &'static str,
    primary: &'static str,
    pasted: Pasted,
) {
    let conn = Connection::from_socket(stream).expect("connection");
    let (globals, mut queue) = registry_queue_init(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let xdg = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
    let seat: WlSeat = globals.bind(&qh, 1..=7, ()).expect("wl_seat");
    let devices = DataDeviceManagerState::bind(&globals, &qh).expect("wl_data_device_manager");
    let primary_manager =
        PrimarySelectionManagerState::bind(&globals, &qh).expect("zwp_primary_selection");
    let device = devices.get_data_device(&qh, &seat);
    let primary_device = primary_manager.get_selection_device(&qh, &seat);
    let window = xdg.create_window(
        compositor.create_surface(&qh),
        WindowDecorations::RequestServer,
        &qh,
    );
    window.set_app_id(app_id);
    window.set_title(app_id);
    window.commit();
    let mut client = Client {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        _window: window,
        devices,
        device,
        primary_device,
        primary_manager,
        clipboard,
        primary,
        sources: (None, None),
        configured: false,
        pasted,
    };
    while queue.blocking_dispatch(&mut client).is_ok() {}
}

impl Client {
    /// Offers both selections; the window has the focus now.
    fn offer(&mut self, qh: &QueueHandle<Self>) {
        let source = self.devices.create_copy_paste_source(qh, [TEXT]);
        source.set_selection(&self.device, 0);
        let primary = self.primary_manager.create_selection_source(qh, [TEXT]);
        primary.set_selection(&self.primary_device, 0);
        self.sources = (Some(source), Some(primary));
    }
}

fn write_text(mut pipe: WritePipe, text: &str) {
    let _ = pipe.write_all(text.as_bytes());
}

impl WindowHandler for Client {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {}

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &Window,
        _: WindowConfigure,
        _: u32,
    ) {
        if !std::mem::replace(&mut self.configured, true) {
            self.offer(qh);
        }
    }
}

impl DataDeviceHandler for Client {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataDevice,
        _: f64,
        _: f64,
        _: &wl_surface::WlSurface,
    ) {
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}
    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        let Some(offer) = self.device.data().selection_offer() else {
            return;
        };
        if !offer.with_mime_types(|m| m.iter().any(|t| t == TEXT)) {
            return;
        }
        let Ok(mut pipe) = offer.receive(TEXT.into()) else {
            return;
        };
        let pasted = self.pasted.clone();
        // Read apart from the queue: the data may come from this client.
        std::thread::spawn(move || {
            let mut text = String::new();
            if pipe.read_to_string(&mut text).is_ok() {
                pasted.lock().unwrap().push(text);
            }
        });
    }
}

impl DataOfferHandler for Client {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}

impl DataSourceHandler for Client {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: String,
        pipe: WritePipe,
    ) {
        write_text(pipe, self.clipboard);
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

impl PrimarySelectionDeviceHandler for Client {
    fn selection(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpPrimarySelectionDeviceV1,
    ) {
    }
}

impl PrimarySelectionSourceHandler for Client {
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpPrimarySelectionSourceV1,
        _: String,
        pipe: WritePipe,
    ) {
        write_text(pipe, self.primary);
    }

    fn cancelled(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpPrimarySelectionSourceV1,
    ) {
    }
}

impl CompositorHandler for Client {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Client {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ProvidesRegistryState for Client {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers!(OutputState);
}

delegate_noop!(Client: ignore WlSeat);
delegate_compositor!(Client);
smithay_client_toolkit::delegate_output!(Client);
delegate_xdg_shell!(Client);
delegate_xdg_window!(Client);
delegate_data_device!(Client);
delegate_primary_selection!(Client);
delegate_registry!(Client);
