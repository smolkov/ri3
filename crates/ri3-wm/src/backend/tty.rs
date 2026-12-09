//! The TTY backend: `ri3` takes over the screens with DRM/KMS, reads
//! input with libinput, and gets access to both through libseat.
//!
//! Only the primary GPU is used. Its connectors are scanned when it
//! changes, so screens can be plugged in and out. Where they go and their
//! modes come from `[output]` (`crate::displays`); this backend sets the
//! modes and turns screens off. Each screen draws when something asked
//! for a redraw, at most once per vblank.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use ri3_core::edid::{self, Identity};
use ri3_core::outputs::Head;
use smithay::backend::allocator::Fourcc;
use smithay::backend::allocator::gbm::{GbmAllocator, GbmBufferFlags, GbmDevice};
use smithay::backend::drm::compositor::FrameFlags;
use smithay::backend::drm::exporter::gbm::GbmFramebufferExporter;
use smithay::backend::drm::output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements};
use smithay::backend::drm::{DrmDevice, DrmDeviceFd, DrmEvent, DrmNode, NodeType};
use smithay::backend::libinput::{LibinputInputBackend, LibinputSessionInterface};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::multigpu::gbm::GbmGlesBackend;
use smithay::backend::renderer::multigpu::{GpuManager, MultiRenderer};
use smithay::backend::session::libseat::LibSeatSession;
use smithay::backend::session::{Event as SessionEvent, Session};
use smithay::backend::udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{LoopHandle, RegistrationToken};
use smithay::reexports::drm::control::{
    Device as _, Mode as DrmMode, ModeTypeFlags, connector, crtc,
};
use smithay::reexports::input::Libinput;
use smithay::reexports::rustix::fs::OFlags;
use smithay::utils::DeviceFd;
use tracing::{debug, error, info, warn};

use super::Backend;
use crate::render::{OutputElement, color};
use crate::state::Ri3;

type Gbm = GbmGlesBackend<GlesRenderer, DrmDeviceFd>;
type TtyRenderer<'a> = MultiRenderer<'a, 'a, Gbm, Gbm>;
type Manager = DrmOutputManager<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    (),
    DrmDeviceFd,
>;
type Surface =
    DrmOutput<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

/// How long to wait for the session to give access to the GPU.
const GPU_TIMEOUT: Duration = Duration::from_secs(10);

/// Formats tried for the screens' buffers, in order.
const COLOR_FORMATS: [Fourcc; 2] = [Fourcc::Argb8888, Fourcc::Abgr8888];

pub struct TtyData {
    handle: LoopHandle<'static, Ri3>,
    session: LibSeatSession,
    libinput: Libinput,
    gpus: GpuManager<Gbm>,
    /// The render node of the GPU that drives the screens.
    primary: DrmNode,
    gpu: Option<Gpu>,
    /// False while another VT has the screens.
    active: bool,
    failure: Option<String>,
    /// GPUs udev listed at startup, opened once the session is active.
    devices: Vec<(DevId, std::path::PathBuf)>,
    render_scheduled: std::cell::Cell<bool>,
    /// The screens are off after `[idle] screens-off`; nothing is drawn.
    screens_off: bool,
}

struct Gpu {
    dev_id: DevId,
    render_node: DrmNode,
    manager: Manager,
    token: RegistrationToken,
    screens: HashMap<crtc::Handle, Screen>,
}

/// A device number (`dev_t`), as udev gives it.
type DevId = smithay::reexports::rustix::fs::Dev;

/// One connected screen.
struct Screen {
    name: String,
    connector: connector::Handle,
    output: Output,
    surface: Surface,
    /// The modes the connector offers, as DRM gives them.
    modes: Vec<DrmMode>,
    /// The mode set now.
    mode: DrmMode,
    /// Turned off by `enabled = false`.
    off: bool,
    /// A frame is on its way to the screen; the next one waits for it.
    pending: bool,
    /// Something changed while a frame was pending.
    redraw: bool,
}

impl TtyData {
    /// Imports a client's GPU buffer on the primary GPU.
    pub fn import_dmabuf(&mut self, dmabuf: &smithay::backend::allocator::dmabuf::Dmabuf) -> bool {
        use smithay::backend::renderer::ImportDma;
        let Some(node) = self.gpu.as_ref().map(|g| g.render_node) else {
            return false;
        };
        match self.gpus.single_renderer(&node) {
            Ok(mut r) => match r.import_dmabuf(dmabuf, None) {
                Ok(_) => true,
                Err(e) => {
                    debug!("dmabuf import: {e}");
                    false
                }
            },
            Err(e) => {
                debug!("dmabuf import: {e}");
                false
            }
        }
    }

    /// Pictures of `outputs`, drawn on the primary GPU.
    pub fn capture(
        &mut self,
        state: &mut Ri3,
        outputs: &[Output],
    ) -> Result<Vec<crate::screenshot::Image>, String> {
        let node = self
            .gpu
            .as_ref()
            .map(|g| g.render_node)
            .ok_or("no GPU is open")?;
        let mut renderer = self
            .gpus
            .single_renderer(&node)
            .map_err(|e| format!("renderer: {e}"))?;
        outputs
            .iter()
            .map(|o| crate::screenshot::draw(state, &mut renderer, o))
            .collect()
    }

    pub fn schedule_render(&self) {
        if !self.render_scheduled.replace(true) {
            self.handle.insert_idle(|state| {
                with_tty(state, |t, state| {
                    t.render_scheduled.set(false);
                    t.render_all(state);
                });
            });
        }
    }

    /// Draws every screen anew, all of it.
    pub fn redraw_all(&mut self) {
        if let Some(gpu) = self.gpu.as_mut() {
            for screen in gpu.screens.values_mut().filter(|s| !s.off) {
                screen.surface.reset_buffers();
                screen.redraw = true;
            }
        }
        self.schedule_render();
    }

    /// Turns every screen off (DPMS) or on again.
    pub fn set_screens(&mut self, on: bool) {
        if self.screens_off != on {
            return;
        }
        self.screens_off = !on;
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        for screen in gpu.screens.values_mut().filter(|s| !s.off) {
            if on {
                screen.surface.reset_buffers();
                screen.pending = false;
                screen.redraw = true;
            } else if let Err(e) = screen.surface.with_compositor(|c| c.clear()) {
                warn!("screen {}: cannot turn it off: {e}", screen.name);
            }
        }
        if on {
            self.schedule_render();
        }
    }

    /// Why ri3 stopped, if the backend gave up.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub fn change_vt(&mut self, vt: i32) -> Result<(), String> {
        self.session.change_vt(vt).map_err(|e| e.to_string())
    }
}

/// Runs `f` with the TTY data taken out of the state, then puts it back;
/// does nothing with another backend.
fn with_tty(state: &mut Ri3, f: impl FnOnce(&mut TtyData, &mut Ri3)) {
    match std::mem::take(&mut state.backend) {
        Backend::Tty(mut t) => {
            f(&mut t, state);
            state.backend = Backend::Tty(t);
        }
        // Not from a TTY: the other backend stays.
        other => state.backend = other,
    }
}

pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (session, notifier) =
        LibSeatSession::new().map_err(|e| format!("session (is seatd or logind running?): {e}"))?;
    let seat = session.seat();
    info!("session on seat {seat}");

    let primary = primary_gpu(&seat)
        .ok()
        .flatten()
        .or_else(|| all_gpus(&seat).ok()?.into_iter().next())
        .and_then(|path| DrmNode::from_path(path).ok())
        .and_then(|node| {
            node.node_with_type(NodeType::Render)
                .and_then(Result::ok)
                .or(Some(node))
        })
        .ok_or("no GPU found")?;
    info!("primary GPU {primary}");

    let gpus = GpuManager::new(Gbm::default()).map_err(|e| format!("GPU manager: {e}"))?;

    let mut libinput = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    libinput
        .udev_assign_seat(&seat)
        .map_err(|()| format!("libinput: cannot use seat {seat}"))?;
    // Devices can be opened only once the session is active. If it is not
    // yet, wait for it: libinput opens its devices again on resume.
    let active = session.is_active();
    if !active {
        info!("waiting for the session to become active");
        libinput.suspend();
    }
    handle
        .insert_source(
            LibinputInputBackend::new(libinput.clone()),
            |event, (), state| {
                match &event {
                    smithay::backend::input::InputEvent::DeviceAdded { device } => {
                        let rules = state.config.inputs.clone();
                        state.input_devices.added(device.clone(), &rules);
                    }
                    smithay::backend::input::InputEvent::DeviceRemoved { device } => {
                        state.input_devices.removed(device);
                    }
                    _ => {}
                }
                state.handle_input(event);
            },
        )
        .map_err(|e| format!("libinput source: {e}"))?;

    state.backend = Backend::Tty(Box::new(TtyData {
        handle: handle.clone(),
        session,
        libinput,
        gpus,
        primary,
        gpu: None,
        active,
        failure: None,
        devices: Vec::new(),
        render_scheduled: std::cell::Cell::new(false),
        screens_off: false,
    }));
    // This is the user's session: apps follow its light or dark theme.
    crate::theme::set_color_scheme(state.theme.variant);

    handle
        .insert_source(notifier, |event, (), state| {
            with_tty(state, |t, state| match event {
                SessionEvent::PauseSession => {
                    t.pause();
                    state.cancel_screenshot();
                }
                SessionEvent::ActivateSession => t.resume(state),
            });
        })
        .map_err(|e| format!("session source: {e}"))?;

    let udev = UdevBackend::new(&seat).map_err(|e| format!("udev: {e}"))?;
    let devices: Vec<_> = udev
        .device_list()
        .map(|(id, path)| (id, path.to_owned()))
        .collect();
    with_tty(state, |t, state| {
        t.devices = devices;
        if t.active {
            t.add_devices(state);
        }
    });
    handle
        .insert_source(udev, |event, (), state| {
            with_tty(state, |t, state| match event {
                UdevEvent::Added { device_id, path } => t.device_added(state, device_id, &path),
                UdevEvent::Changed { device_id } => {
                    if t.gpu.as_ref().is_some_and(|g| g.dev_id == device_id) {
                        t.scan(state);
                    }
                }
                UdevEvent::Removed { device_id } => {
                    if t.gpu.as_ref().is_some_and(|g| g.dev_id == device_id) {
                        t.device_removed(state);
                    }
                }
            });
        })
        .map_err(|e| format!("udev source: {e}"))?;

    // Give up if the GPU cannot be opened soon, for example when ri3 is
    // started inside another graphical session.
    handle
        .insert_source(Timer::from_duration(GPU_TIMEOUT), move |_, (), state| {
            with_tty(state, |t, state| {
                if t.gpu.is_none() {
                    t.failure = Some(format!(
                        "cannot open the primary GPU {primary}; start ri3 from a TTY \
                         (inside another session use `ri3 --nested`)"
                    ));
                    state.loop_signal.stop();
                }
            });
            TimeoutAction::Drop
        })
        .map_err(|e| format!("GPU timer: {e}"))?;
    Ok(())
}

impl TtyData {
    fn device_added(&mut self, state: &mut Ri3, dev_id: DevId, path: &Path) {
        let Ok(node) = DrmNode::from_dev_id(dev_id) else {
            return;
        };
        let render_node = node
            .node_with_type(NodeType::Render)
            .and_then(Result::ok)
            .unwrap_or(node);
        if render_node != self.primary || self.gpu.is_some() {
            info!("GPU {node} is not used: only the primary GPU drives screens");
            return;
        }
        match self.open_gpu(dev_id, render_node, path) {
            Ok(gpu) => {
                let formats = self
                    .gpus
                    .single_renderer(&render_node)
                    .map(|r| {
                        smithay::backend::renderer::ImportDma::dmabuf_formats(&r)
                            .into_iter()
                            .collect()
                    })
                    .unwrap_or_default();
                state.offer_dmabuf(Some(render_node.dev_id()), formats);
                self.gpu = Some(gpu);
                self.scan(state);
            }
            Err(e) => error!("GPU {}: {e}", path.display()),
        }
    }

    fn open_gpu(
        &mut self,
        dev_id: DevId,
        render_node: DrmNode,
        path: &Path,
    ) -> Result<Gpu, String> {
        let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;
        let fd = self
            .session
            .open(path, flags)
            .map_err(|e| format!("open: {e}"))?;
        let fd = DrmDeviceFd::new(DeviceFd::from(fd));
        let (device, notifier) =
            DrmDevice::new(fd.clone(), true).map_err(|e| format!("DRM: {e}"))?;
        let gbm = GbmDevice::new(fd).map_err(|e| format!("GBM: {e}"))?;
        self.gpus
            .as_mut()
            .add_node(render_node, gbm.clone())
            .map_err(|e| format!("EGL: {e}"))?;
        let formats = {
            let mut renderer = self
                .gpus
                .single_renderer(&render_node)
                .map_err(|e| format!("renderer: {e}"))?;
            renderer
                .as_mut()
                .egl_context()
                .dmabuf_render_formats()
                .clone()
        };
        let allocator = GbmAllocator::new(
            gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        );
        let exporter = GbmFramebufferExporter::new(gbm.clone(), Some(render_node));
        let manager = Manager::new(
            device,
            allocator,
            exporter,
            Some(gbm),
            COLOR_FORMATS,
            formats,
        );
        let token = self
            .handle
            .insert_source(notifier, |event, _, state| match event {
                DrmEvent::VBlank(crtc) => with_tty(state, |t, state| t.vblank(state, crtc)),
                DrmEvent::Error(e) => error!("DRM: {e}"),
            })
            .map_err(|e| format!("DRM source: {e}"))?;
        Ok(Gpu {
            dev_id,
            render_node,
            manager,
            token,
            screens: HashMap::new(),
        })
    }

    fn device_removed(&mut self, state: &mut Ri3) {
        let Some(gpu) = self.gpu.take() else {
            return;
        };
        state.withdraw_dmabuf();
        for screen in gpu.screens.into_values() {
            remove_screen(state, screen);
        }
        self.handle.remove(gpu.token);
        self.gpus.as_mut().remove_node(&gpu.render_node);
        warn!("the primary GPU is gone");
    }

    /// Matches the screens to the connected connectors.
    fn scan(&mut self, state: &mut Ri3) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let device = gpu.manager.device();
        let Ok(resources) = device.resource_handles() else {
            warn!("DRM: cannot read the connectors");
            return;
        };
        let connected: Vec<connector::Info> = resources
            .connectors()
            .iter()
            .filter_map(|&c| device.get_connector(c, true).ok())
            .filter(|i| i.state() == connector::State::Connected && !i.modes().is_empty())
            .collect();

        let gone: Vec<crtc::Handle> = gpu
            .screens
            .iter()
            .filter(|(_, s)| !connected.iter().any(|i| i.handle() == s.connector))
            .map(|(&crtc, _)| crtc)
            .collect();
        for crtc in gone {
            if let Some(screen) = gpu.screens.remove(&crtc) {
                info!("screen {} unplugged", screen.name);
                state.disconnect_display(&screen.name);
            }
        }

        let mut added = Vec::new();
        for info in &connected {
            if gpu.screens.values().any(|s| s.connector == info.handle()) {
                continue;
            }
            let used: HashSet<crtc::Handle> = gpu
                .screens
                .keys()
                .chain(added.iter().map(|(c, _, _, _)| c))
                .copied()
                .collect();
            let crtc = info
                .encoders()
                .iter()
                .filter_map(|&e| device.get_encoder(e).ok())
                .flat_map(|e| resources.filter_crtcs(e.possible_crtcs()))
                .find(|c| !used.contains(c));
            let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
            let Some(crtc) = crtc else {
                warn!("screen {name}: no free CRTC");
                continue;
            };
            let mode = info
                .modes()
                .iter()
                .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
                .unwrap_or(&info.modes()[0]);
            let id = read_edid(device, info.handle())
                .and_then(|e| edid::parse(&e))
                .unwrap_or_else(Identity::unknown);
            added.push((crtc, name, (info.clone(), *mode), id));
        }

        let mut heads = Vec::new();
        for (crtc, name, (info, drm_mode), id) in added {
            let (w, h) = info.size().unwrap_or((0, 0));
            let output = Output::new(
                name.clone(),
                PhysicalProperties {
                    size: (i32::try_from(w).unwrap_or(0), i32::try_from(h).unwrap_or(0)).into(),
                    subpixel: Subpixel::Unknown,
                    make: id.make.clone(),
                    model: id.model.clone(),
                },
            );
            let mode = Mode::from(drm_mode);
            output.set_preferred(mode);
            output.change_current_state(Some(mode), None, None, None);
            for m in info.modes() {
                output.add_mode(Mode::from(*m));
            }

            let mut renderer = match self.gpus.single_renderer(&gpu.render_node) {
                Ok(r) => r,
                Err(e) => {
                    error!("renderer: {e}");
                    return;
                }
            };
            let elements = DrmOutputRenderElements::<TtyRenderer<'_>, OutputElement<_>>::default();
            match gpu.manager.initialize_output(
                crtc,
                drm_mode,
                &[info.handle()],
                &output,
                None,
                &mut renderer,
                &elements,
            ) {
                Ok(surface) => {
                    let (mw, mh) = drm_mode.size();
                    info!("screen {name}: {mw}x{mh}@{}", drm_mode.vrefresh());
                    let mut modes: Vec<ri3_core::outputs::Mode> = Vec::new();
                    for m in info.modes() {
                        let m = crate::displays::from_smithay_mode(Mode::from(*m));
                        if !modes.contains(&m) {
                            modes.push(m);
                        }
                    }
                    let preferred = crate::displays::from_smithay_mode(mode);
                    heads.push((
                        Head {
                            name: name.clone(),
                            make: id.make,
                            model: id.model,
                            serial: id.serial,
                            preferred: modes.iter().position(|m| *m == preferred),
                            modes,
                        },
                        output.clone(),
                    ));
                    gpu.screens.insert(
                        crtc,
                        Screen {
                            name,
                            connector: info.handle(),
                            output,
                            surface,
                            modes: info.modes().to_vec(),
                            mode: drm_mode,
                            off: false,
                            pending: false,
                            redraw: true,
                        },
                    );
                }
                Err(e) => error!("screen {name}: {e}"),
            }
        }
        if !heads.is_empty() {
            state.connect_displays(heads);
        }
        self.apply_modes(state);
        self.render_all(state);
    }

    /// Sets each screen's mode as planned, and turns screens off and on.
    pub fn apply_modes(&mut self, state: &mut Ri3) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        for screen in gpu.screens.values_mut() {
            let Some(placed) = state
                .displays
                .connected
                .get(&screen.name)
                .and_then(|d| d.placed.as_ref())
            else {
                continue;
            };
            if !placed.enabled {
                if !screen.off {
                    screen.off = true;
                    if let Err(e) = screen.surface.with_compositor(|c| c.clear()) {
                        warn!("screen {}: cannot turn it off: {e}", screen.name);
                    }
                }
                continue;
            }
            if screen.off {
                screen.off = false;
                screen.surface.reset_buffers();
                screen.pending = false;
                screen.redraw = true;
            }
            let want = placed.mode;
            let current = crate::displays::from_smithay_mode(Mode::from(screen.mode));
            if current == want {
                continue;
            }
            let Some(drm_mode) = screen
                .modes
                .iter()
                .find(|m| crate::displays::from_smithay_mode(Mode::from(**m)) == want)
                .copied()
            else {
                continue;
            };
            let mut renderer = match self.gpus.single_renderer(&gpu.render_node) {
                Ok(r) => r,
                Err(e) => {
                    error!("renderer: {e}");
                    return;
                }
            };
            let elements = DrmOutputRenderElements::<TtyRenderer<'_>, OutputElement<_>>::default();
            match screen.surface.use_mode(drm_mode, &mut renderer, &elements) {
                Ok(()) => {
                    info!("screen {}: mode {want}", screen.name);
                    screen.mode = drm_mode;
                    screen.pending = false;
                    screen.redraw = true;
                }
                Err(e) => {
                    // The driver refused: back to the mode that works.
                    warn!("screen {}: cannot set {want}: {e}", screen.name);
                    screen.output.change_current_state(
                        Some(Mode::from(screen.mode)),
                        None,
                        None,
                        None,
                    );
                }
            }
        }
        self.schedule_render();
    }

    fn pause(&mut self) {
        info!("session paused");
        self.active = false;
        self.libinput.suspend();
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.manager.pause();
        }
    }

    fn add_devices(&mut self, state: &mut Ri3) {
        for (id, path) in std::mem::take(&mut self.devices) {
            self.device_added(state, id, &path);
        }
    }

    fn resume(&mut self, state: &mut Ri3) {
        info!("session active");
        self.active = true;
        if self.libinput.resume().is_err() {
            error!("libinput: cannot resume");
        }
        if self.gpu.is_none() {
            // The first activation: open the GPU now.
            self.add_devices(state);
            return;
        }
        if let Some(gpu) = self.gpu.as_mut() {
            if let Err(e) = gpu.manager.activate(false) {
                error!("DRM: cannot take the screens back: {e}");
            }
            for screen in gpu.screens.values_mut() {
                screen.pending = false;
                screen.redraw = true;
            }
        }
        // Screens may have changed while another VT had them.
        self.scan(state);
    }

    fn vblank(&mut self, state: &mut Ri3, crtc: crtc::Handle) {
        let Some(screen) = self.gpu.as_mut().and_then(|g| g.screens.get_mut(&crtc)) else {
            return;
        };
        if let Err(e) = screen.surface.frame_submitted() {
            warn!("screen {}: {e}", screen.name);
        }
        screen.pending = false;
        if screen.redraw {
            self.render(state, crtc);
        }
    }

    fn render_all(&mut self, state: &mut Ri3) {
        let crtcs: Vec<crtc::Handle> = self
            .gpu
            .as_ref()
            .map(|g| g.screens.keys().copied().collect())
            .unwrap_or_default();
        for crtc in crtcs {
            self.render(state, crtc);
        }
    }

    /// Draws one screen, or marks it for drawing after its pending frame.
    fn render(&mut self, state: &mut Ri3, crtc: crtc::Handle) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let Some(screen) = gpu.screens.get_mut(&crtc) else {
            return;
        };
        if !self.active || screen.pending || self.screens_off || screen.off {
            screen.redraw = true;
            return;
        }
        screen.redraw = false;
        let Some(node) = state.tree.output_by_name(&screen.name) else {
            return;
        };
        let layout = state.tree.layout(node);
        let mut renderer = match self.gpus.single_renderer(&gpu.render_node) {
            Ok(r) => r,
            Err(e) => {
                error!("renderer: {e}");
                return;
            }
        };

        let mut elements = Vec::new();
        let pointer = state
            .seat
            .get_pointer()
            .map(|p| p.current_location())
            .unwrap_or_default();
        if let Some(geo) = state.space.output_geometry(&screen.output)
            && geo.to_f64().contains(pointer)
        {
            elements.extend(state.cursor.elements(
                &mut renderer,
                pointer - geo.loc.to_f64(),
                screen.output.current_scale().fractional_scale(),
            ));
        }
        elements.extend(state.output_elements(&mut renderer, &screen.output, &layout));

        let background = color(state.theme.palette.background);
        let queued = match screen.surface.render_frame(
            &mut renderer,
            &elements,
            background,
            FrameFlags::DEFAULT,
        ) {
            Ok(result) if result.is_empty => false,
            Ok(_) => match screen.surface.queue_frame(()) {
                Ok(()) => true,
                Err(e) => {
                    warn!("screen {}: queue frame: {e}", screen.name);
                    false
                }
            },
            Err(e) => {
                warn!("screen {}: render: {e}", screen.name);
                false
            }
        };
        drop(renderer);
        screen.pending = true;
        if !queued {
            // No vblank comes for an empty frame: wait about as long.
            let refresh = screen
                .output
                .current_mode()
                .map(|m| m.refresh)
                .filter(|&r| r > 0)
                .unwrap_or(60_000);
            let frame =
                Duration::from_micros(1_000_000_000 / u64::try_from(refresh).unwrap_or(60_000));
            let inserted =
                self.handle
                    .insert_source(Timer::from_duration(frame), move |_, (), state| {
                        with_tty(state, |t, state| {
                            let redraw = t
                                .gpu
                                .as_mut()
                                .and_then(|g| g.screens.get_mut(&crtc))
                                .map(|s| {
                                    s.pending = false;
                                    s.redraw
                                })
                                .unwrap_or(false);
                            if redraw {
                                t.render(state, crtc);
                            }
                        });
                        TimeoutAction::Drop
                    });
            if let Err(e) = inserted {
                warn!("frame timer: {e}");
                screen.pending = false;
            }
        }

        state.send_frames(&screen.output, &layout);
        state
            .cursor
            .send_frame(&screen.output, state.start_time.elapsed());
        state.space.refresh();
        state.popups.cleanup();
        debug!("screen {} drawn (queued {queued})", screen.name);
    }
}

fn remove_screen(state: &mut Ri3, screen: Screen) {
    state.disconnect_display(&screen.name);
}

/// Applies the planned modes, when the TTY backend runs; see
/// [`TtyData::apply_modes`].
pub fn apply_modes(state: &mut Ri3) {
    with_tty(state, |t, state| t.apply_modes(state));
}

/// The connector's EDID blob, if it has one.
fn read_edid(
    device: &impl smithay::reexports::drm::control::Device,
    conn: connector::Handle,
) -> Option<Vec<u8>> {
    let props = device.get_properties(conn).ok()?;
    let (ids, values) = props.as_props_and_values();
    for (&id, &value) in ids.iter().zip(values) {
        let info = device.get_property(id).ok()?;
        if info.name().to_bytes() == b"EDID" {
            return (value != 0)
                .then(|| device.get_property_blob(value).ok())
                .flatten();
        }
    }
    None
}
