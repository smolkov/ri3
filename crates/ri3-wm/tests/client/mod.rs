//! A small Wayland client for tests: a window or a panel, filled with one
//! colour, redrawn at every configure. It runs in a thread until the
//! compositor closes it or goes away.

use std::num::NonZeroU32;
use std::os::unix::net::UnixStream;
use std::path::Path;

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{wl_output, wl_shm, wl_surface};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, QueueHandle, delegate_noop};
use smithay_client_toolkit::reexports::protocols::xdg::dialog::v1::client::{
    xdg_dialog_v1::XdgDialogV1, xdg_wm_dialog_v1::XdgWmDialogV1,
};
use smithay_client_toolkit::reexports::protocols::xdg::foreign::zv2::client::{
    zxdg_exported_v2::{self, ZxdgExportedV2},
    zxdg_exporter_v2::ZxdgExporterV2,
    zxdg_imported_v2::ZxdgImportedV2,
    zxdg_importer_v2::ZxdgImporterV2,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::xdg::window::{
    Window, WindowConfigure, WindowDecorations, WindowHandler,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
    delegate_xdg_shell, delegate_xdg_window, registry_handlers,
};

pub enum Kind {
    /// A toplevel window with this app id.
    Window(&'static str),
    /// A window that asks to be maximized and fullscreen before its first
    /// commit, as GTK apps do that remember their state.
    Maximized(&'static str),
    /// A window that asks to be fullscreen after it was placed, as
    /// VirtualBox's fullscreen mode and video players do.
    FullscreenLater(&'static str),
    /// A panel along the top edge, this tall, that keeps its space.
    Panel(u32),
    /// A window `parent`, then a window `dialog` that ri3 places first and
    /// that only then says it is a dialog, as `How` says.
    LateDialog {
        parent: &'static str,
        dialog: &'static str,
        how: Late,
    },
}

/// How a window says it is a dialog after it was placed.
#[derive(Clone, Copy)]
pub enum Late {
    /// Its parent, exported and imported through `xdg_foreign`, as GTK
    /// dialogs of Electron apps and portal file choosers do.
    ForeignParent,
    /// Modal, through `xdg-dialog-v1`, as GTK 4 dialogs do.
    Modal,
    /// A fixed size of 450 × 220, as GTK 3 password prompts do.
    FixedSize,
}

enum Surface {
    Window(Window),
    Layer(LayerSurface),
}

struct Client {
    registry: RegistryState,
    outputs: OutputState,
    _compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    surface: Surface,
    size: (u32, u32),
    closed: bool,
    /// The second window of [`Kind::LateDialog`].
    dialog: Option<Window>,
    /// Configures received, of any window.
    configures: usize,
    /// The handle `xdg_foreign` exported.
    handle: Option<String>,
}

/// Connects to the compositor socket at `path` and runs the client in a
/// thread.
pub fn spawn(path: &Path, kind: Kind) {
    let stream = UnixStream::connect(path).expect("wayland socket");
    std::thread::spawn(move || run(stream, kind));
}

fn run(stream: UnixStream, kind: Kind) {
    let conn = Connection::from_socket(stream).expect("connection");
    let (globals, mut queue) = registry_queue_init(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let wl_surface = compositor.create_surface(&qh);
    let (surface, size) = match kind {
        Kind::LateDialog { parent, .. } => {
            let xdg = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
            let w = xdg.create_window(wl_surface, WindowDecorations::RequestServer, &qh);
            w.set_app_id(parent);
            w.set_title(parent);
            w.commit();
            (Surface::Window(w), (100, 100))
        }
        Kind::Window(app_id) | Kind::Maximized(app_id) | Kind::FullscreenLater(app_id) => {
            let xdg = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
            let w = xdg.create_window(wl_surface, WindowDecorations::RequestServer, &qh);
            w.set_app_id(app_id);
            w.set_title(app_id);
            if matches!(kind, Kind::Maximized(_)) {
                w.set_maximized();
                w.set_fullscreen(None);
                // The requests reach the compositor before the commit.
                conn.flush().expect("flush");
            }
            w.commit();
            (Surface::Window(w), (100, 100))
        }
        Kind::Panel(height) => {
            let shell = LayerShell::bind(&globals, &qh).expect("zwlr_layer_shell_v1");
            let l = shell.create_layer_surface(&qh, wl_surface, Layer::Top, Some("panel"), None);
            l.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
            l.set_size(0, height);
            l.set_exclusive_zone(i32::try_from(height).unwrap());
            l.commit();
            (Surface::Layer(l), (1, height))
        }
    };
    let pool = SlotPool::new(4096, &shm).expect("shm pool");
    let mut client = Client {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        _compositor: compositor,
        shm,
        pool,
        surface,
        size,
        closed: false,
        dialog: None,
        configures: 0,
        handle: None,
    };
    if let Kind::FullscreenLater(_) = kind {
        while client.configures < 1 {
            queue.blocking_dispatch(&mut client).expect("dispatch");
        }
        let Surface::Window(w) = &client.surface else {
            unreachable!()
        };
        w.set_fullscreen(None);
        conn.flush().expect("flush");
    }
    if let Kind::LateDialog { dialog, how, .. } = kind {
        // The parent shows, then the dialog, which ri3 places as it is.
        while client.configures < 1 {
            queue.blocking_dispatch(&mut client).expect("dispatch");
        }
        let xdg = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
        let surface = client._compositor.create_surface(&qh);
        let d = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
        d.set_app_id(dialog);
        d.set_title(dialog);
        d.commit();
        client.dialog = Some(d.clone());
        while client.configures < 2 {
            queue.blocking_dispatch(&mut client).expect("dispatch");
        }
        queue.roundtrip(&mut client).expect("roundtrip");
        match how {
            Late::ForeignParent => {
                let exporter: ZxdgExporterV2 = globals.bind(&qh, 1..=1, ()).expect("exporter");
                let importer: ZxdgImporterV2 = globals.bind(&qh, 1..=1, ()).expect("importer");
                let Surface::Window(p) = &client.surface else {
                    unreachable!()
                };
                let _exported = exporter.export_toplevel(p.wl_surface(), &qh, ());
                while client.handle.is_none() {
                    queue.blocking_dispatch(&mut client).expect("dispatch");
                }
                let handle = client.handle.clone().unwrap();
                let imported = importer.import_toplevel(handle, &qh, ());
                imported.set_parent_of(d.wl_surface());
                // Kept alive: destroying it would take the parent away.
                std::mem::forget(imported);
            }
            Late::Modal => {
                let wm: XdgWmDialogV1 = globals.bind(&qh, 1..=1, ()).expect("xdg_wm_dialog_v1");
                let dialog = wm.get_xdg_dialog(d.xdg_toplevel(), &qh, ());
                dialog.set_modal();
                std::mem::forget(dialog);
            }
            Late::FixedSize => {
                d.set_min_size(Some((450, 220)));
                d.set_max_size(Some((450, 220)));
                d.commit();
            }
        }
        conn.flush().expect("flush");
    }
    while !client.closed {
        if queue.blocking_dispatch(&mut client).is_err() {
            break;
        }
    }
    // Dropping the surfaces destroys them.
    drop(client);
    let _ = conn.flush();
}

impl Client {
    fn wl_surface(&self) -> &wl_surface::WlSurface {
        match &self.surface {
            Surface::Window(w) => w.wl_surface(),
            Surface::Layer(l) => l.wl_surface(),
        }
    }

    fn draw(&mut self) {
        let surface = self.wl_surface().clone();
        self.draw_on(&surface, self.size);
    }

    fn draw_on(&mut self, surface: &wl_surface::WlSurface, size: (u32, u32)) {
        let (w, h) = (size.0.max(1), size.1.max(1));
        let stride = i32::try_from(w * 4).unwrap();
        let (buffer, canvas) = self
            .pool
            .create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888)
            .expect("buffer");
        for px in canvas.chunks_exact_mut(4) {
            px.copy_from_slice(&0xff_33_66_99u32.to_le_bytes());
        }
        surface.damage_buffer(0, 0, w as i32, h as i32);
        buffer.attach_to(surface).expect("attach");
        surface.commit();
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

impl WindowHandler for Client {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.closed = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        self.configures += 1;
        let size = configure
            .new_size
            .0
            .zip(configure.new_size.1)
            .map(|(w, h)| (NonZeroU32::get(w), NonZeroU32::get(h)));
        if self.dialog.as_ref() == Some(window) {
            let surface = window.wl_surface().clone();
            self.draw_on(&surface, size.unwrap_or((100, 100)));
            return;
        }
        if let Some(size) = size {
            self.size = size;
        }
        self.draw();
    }
}

impl LayerShellHandler for Client {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.closed = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if configure.new_size.0 > 0 {
            self.size.0 = configure.new_size.0;
        }
        if configure.new_size.1 > 0 {
            self.size.1 = configure.new_size.1;
        }
        self.draw();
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

impl ShmHandler for Client {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Client {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_compositor!(Client);
delegate_output!(Client);
delegate_shm!(Client);
delegate_xdg_shell!(Client);
delegate_xdg_window!(Client);
delegate_layer!(Client);
delegate_registry!(Client);
delegate_noop!(Client: ZxdgExporterV2);
delegate_noop!(Client: ZxdgImporterV2);
delegate_noop!(Client: ignore ZxdgImportedV2);
delegate_noop!(Client: XdgWmDialogV1);
delegate_noop!(Client: XdgDialogV1);

impl Dispatch<ZxdgExportedV2, ()> for Client {
    fn event(
        client: &mut Self,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            client.handle = Some(handle);
        }
    }
}
