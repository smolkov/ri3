//! Screenshots (RFC 0022, `spec/screenshots.md`): drawing outputs off
//! screen and reading the pixels, selecting an area on a frozen image,
//! and the clipboard or a file as the destination.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ri3_core::geometry::Rect;
use ri3_core::notice::{Level, Notice};
use ri3_core::screenshot::{self as core, Destination, Screenshot, Spot, Target};
use ri3_core::theme::Rgba;
use smithay::backend::allocator::Fourcc;
use smithay::backend::input::ButtonState;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::memory::{
    MemoryRenderBuffer, MemoryRenderBufferRenderElement,
};
use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
use smithay::backend::renderer::gles::GlesTexture;
use smithay::backend::renderer::{
    Bind, Color32F, ExportMem, ImportAll, ImportMem, Offscreen, Renderer, Texture,
};
use smithay::input::pointer::{CursorImageStatus, MotionEvent};
use smithay::output::Output;
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::channel::{self, Sender};
use smithay::reexports::rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use smithay::utils::{Logical, Physical, Point, Rectangle, SERIAL_COUNTER, Scale, Size, Transform};
use smithay::wayland::selection::SelectionTarget;
use smithay::wayland::selection::data_device::set_data_device_selection;
use tracing::{debug, info, warn};

use crate::backend::Backend;
use crate::render::text::TitleText;
use crate::render::{OutputElement, border_strips, color, physical};
use crate::state::Ri3;

/// What the clipboard offers a screenshot as.
const MIME: &str = "image/png";
/// The command panel's surface, left out of a screenshot it asked for.
const PANEL: &str = "ri3-commands";
/// Button codes, from `linux/input-event-codes.h`.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
/// How dark everything but the area is.
const DIM: Color32F = Color32F::new(0.0, 0.0, 0.0, 0.5);
/// The size label, in logical pixels.
const LABEL_HEIGHT: i32 = 22;
const LABEL_PADDING: i32 = 6;
const LABEL_GAP: i32 = 4;

/// Who holds a selection `ri3` offers to Wayland clients.
#[derive(Clone)]
pub enum SelectionData {
    /// An X11 program.
    X11,
    /// `ri3`: a screenshot, as PNG.
    Screenshot(Arc<[u8]>),
}

/// A picture: rows of red, green, blue and alpha bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Image {
    /// `None` when the pixels are not `width` × `height`.
    fn new(width: usize, height: usize, rgba: Vec<u8>) -> Option<Self> {
        let len = width.checked_mul(height)?.checked_mul(4)?;
        (len > 0 && rgba.len() == len).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    /// A picture of one colour.
    fn filled(size: (i32, i32), c: Rgba) -> Option<Self> {
        let (w, h) = (usize::try_from(size.0).ok()?, usize::try_from(size.1).ok()?);
        let pixels = std::iter::repeat_n([c.0, c.1, c.2, 255], w.checked_mul(h)?);
        Self::new(w, h, pixels.flatten().collect())
    }

    fn size(&self) -> (i32, i32) {
        (
            i32::try_from(self.width).unwrap_or(i32::MAX),
            i32::try_from(self.height).unwrap_or(i32::MAX),
        )
    }

    /// The part inside `rect`; `None` when there is none.
    fn crop(&self, rect: Rect) -> Option<Self> {
        let r = core::cut(rect, self.size())?;
        let (x, w) = (usize::try_from(r.x).ok()?, usize::try_from(r.width).ok()?);
        let (y, h) = (usize::try_from(r.y).ok()?, usize::try_from(r.height).ok()?);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for row in self.rgba.chunks_exact(self.width * 4).skip(y).take(h) {
            rgba.extend_from_slice(row.get(x * 4..(x + w) * 4)?);
        }
        Self::new(w, h, rgba)
    }

    /// The picture as a PNG, without alpha: a screen is opaque.
    fn png(&self) -> Result<Vec<u8>, String> {
        let fail = |e: png::EncodingError| format!("cannot encode it: {e}");
        let size = |n: usize| u32::try_from(n).map_err(|_| "it is too large".to_owned());
        let mut rgb = Vec::with_capacity(self.width * self.height * 3);
        for p in self.rgba.chunks_exact(4) {
            if let [r, g, b, _] = *p {
                rgb.extend_from_slice(&[r, g, b]);
            }
        }
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, size(self.width)?, size(self.height)?);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(fail)?;
        writer.write_image_data(&rgb).map_err(fail)?;
        writer.finish().map_err(fail)?;
        Ok(out)
    }
}

/// Writes `png` into `dir` under the first of `names` that is free.
fn save(
    dir: &Path,
    names: impl IntoIterator<Item = String>,
    png: &[u8],
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for name in names {
        let path = dir.join(name);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);
        let mut file = match file {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if let Err(e) = file.write_all(png) {
            let _ = std::fs::remove_file(&path);
            return Err(format!("{}: {e}", path.display()));
        }
        return Ok(path);
    }
    Err(format!(
        "{}: too many files of the same name",
        dir.display()
    ))
}

/// Where files go now.
fn directory(files: &core::Files) -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or("HOME is not set")?;
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|c| !c.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from);
    let user_dirs = std::fs::read_to_string(config.join("user-dirs.dirs")).ok();
    Ok(files.directory(&home, user_dirs.as_deref()))
}

/// `path` with the home directory as `~`.
fn short(path: &Path) -> String {
    std::env::var_os("HOME")
        .and_then(|h| path.strip_prefix(h).ok().map(|p| Path::new("~").join(p)))
        .unwrap_or_else(|| path.to_owned())
        .display()
        .to_string()
}

/// Writes a screenshot to a program that pastes it, in a thread: the
/// program may read slowly, or never.
pub fn send(png: Arc<[u8]>, fd: OwnedFd) {
    let started = std::thread::Builder::new()
        .name("paste".into())
        .spawn(move || {
            // Pipes for X11 programs do not block; here they may.
            if let Ok(flags) = fcntl_getfl(&fd) {
                let _ = fcntl_setfl(&fd, flags - OFlags::NONBLOCK);
            }
            if let Err(e) = std::fs::File::from(fd).write_all(&png) {
                debug!("paste: {e}");
            }
        });
    if let Err(e) = started {
        warn!("paste: {e}");
    }
}

// ---- state --------------------------------------------------------------------

/// What became of a picture, from the thread that encoded it.
struct Done {
    /// For the clipboard.
    png: Option<Arc<[u8]>>,
    saved: Option<PathBuf>,
    /// What failed, and why.
    error: Option<String>,
}

#[derive(Default)]
pub struct Screenshots {
    selecting: Option<Selecting>,
    /// Buttons pressed while selecting; their release goes nowhere else.
    buttons: HashSet<u32>,
    /// A layer surface left out while a picture is taken.
    hidden_layer: Option<&'static str>,
    done: Option<Sender<Done>>,
}

impl Screenshots {
    pub fn is_selecting(&self) -> bool {
        self.selecting.is_some()
    }

    pub fn hidden_layer(&self) -> Option<&'static str> {
        self.hidden_layer
    }
}

/// An area is being selected.
struct Selecting {
    destination: Destination,
    outputs: Vec<Frozen>,
    /// The output a drag began on, and where.
    drag: Option<(String, Spot)>,
}

/// One output as it was when selecting began.
struct Frozen {
    name: String,
    /// Its place among the outputs, in logical pixels.
    origin: Point<i32, Logical>,
    scale: f64,
    image: Image,
    buffer: MemoryRenderBuffer,
    /// Its windows, topmost first, in physical pixels.
    windows: Vec<Rect>,
    /// The border's and the dark parts' four strips each.
    solids: [SolidColorBuffer; 8],
    /// The size label: its text and picture.
    label: Option<(String, (i32, i32), MemoryRenderBuffer)>,
}

impl Frozen {
    /// `pos` on this output, in logical pixels.
    fn spot(&self, pos: Point<f64, Logical>) -> Spot {
        let p = pos - self.origin.to_f64();
        (p.x, p.y)
    }

    /// The area from `from` to `to`, or what a click there takes.
    fn area(&self, from: Spot, to: Spot) -> Rect {
        let size = self.image.size();
        if core::is_click(from, to) {
            core::window_at(&self.windows, from, self.scale, size)
        } else {
            core::area(from, to, self.scale, size)
        }
    }
}

impl Selecting {
    /// The bright area of `output`, the pointer being at `pos`, which is
    /// on the output `under`.
    fn bright(
        &self,
        output: &Frozen,
        pos: Point<f64, Logical>,
        under: Option<&str>,
    ) -> Option<Rect> {
        let to = output.spot(pos);
        match &self.drag {
            Some((name, from)) => (*name == output.name).then(|| output.area(*from, to)),
            None => (under == Some(&output.name)).then(|| output.area(to, to)),
        }
    }
}

/// The colours of the selection.
#[derive(Clone, Copy)]
struct Colours {
    border: Rgba,
    text: Rgba,
    background: Rgba,
}

pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (tx, rx) = channel::channel::<Done>();
    handle
        .insert_source(rx, |event, (), state| {
            if let channel::Event::Msg(done) = event {
                state.screenshot_done(done);
            }
        })
        .map_err(|e| format!("screenshot channel: {e}"))?;
    state.screenshots.done = Some(tx);
    Ok(())
}

// ---- taking -------------------------------------------------------------------

/// The size of `output` in physical pixels, as it is looked at.
fn pixel_size(output: &Output) -> Option<(i32, i32)> {
    let size = output
        .current_transform()
        .transform_size(output.current_mode()?.size);
    (size.w > 0 && size.h > 0).then_some((size.w, size.h))
}

/// Draws `output` off screen, without the pointer, and reads it.
pub fn draw<R>(state: &mut Ri3, renderer: &mut R, output: &Output) -> Result<Image, String>
where
    R: Renderer + ImportAll + ImportMem + ExportMem + Offscreen<GlesTexture> + Bind<GlesTexture>,
    R::TextureId: Texture + Clone + Send + 'static,
{
    let gone = || format!("no output {}", output.name());
    let node = state.tree.output_by_name(&output.name()).ok_or_else(gone)?;
    let layout = state.tree.layout(node);
    let (w, h) = pixel_size(output).ok_or_else(gone)?;
    let elements = state.output_elements(renderer, output, &layout);
    let mut texture: GlesTexture = renderer
        .create_buffer(Fourcc::Abgr8888, Size::from((w, h)))
        .map_err(|e| e.to_string())?;
    let mapping = {
        let mut target = renderer.bind(&mut texture).map_err(|e| e.to_string())?;
        OutputDamageTracker::new(
            (w, h),
            output.current_scale().fractional_scale(),
            Transform::Normal,
        )
        .render_output(
            renderer,
            &mut target,
            0,
            &elements,
            color(state.theme.palette.background),
        )
        .map_err(|e| e.to_string())?;
        renderer
            .copy_framebuffer(
                &target,
                Rectangle::from_size(Size::from((w, h))),
                Fourcc::Abgr8888,
            )
            .map_err(|e| e.to_string())?
    };
    let pixels = renderer.map_texture(&mapping).map_err(|e| e.to_string())?;
    let size = |n: i32| usize::try_from(n).unwrap_or(0);
    Image::new(size(w), size(h), pixels.to_vec())
        .ok_or_else(|| "the picture has the wrong size".to_owned())
}

impl Ri3 {
    /// `screenshot …`.
    pub fn screenshot(&mut self, s: Screenshot) -> Result<(), String> {
        self.try_screenshot(s)
            .map_err(|e| format!("`screenshot`: {e}"))
    }

    fn try_screenshot(&mut self, s: Screenshot) -> Result<(), String> {
        if self.lock.is_locked() {
            return Err("session is locked".into());
        }
        if self.screenshots.is_selecting() {
            return Err("a screenshot is already being selected".into());
        }
        if s.target == Target::Area {
            return self.begin_selecting(s.destination);
        }
        let output = self
            .focused_output()
            .ok_or("cannot read the screen: no output")?;
        let rect = if s.target == Target::Window {
            let rect = self
                .window_rects(&output, self.tree.keyboard_focus())
                .into_iter()
                .next()
                .ok_or("no window is focused")?;
            Some(rect)
        } else {
            None
        };
        let image = self
            .capture(std::slice::from_ref(&output))?
            .into_iter()
            .next()
            .ok_or("cannot read the screen: no picture")?;
        let image = match rect {
            Some(r) => image.crop(r).ok_or("the window is not on the screen")?,
            None => image,
        };
        self.deliver(image, s.destination);
        Ok(())
    }

    /// The windows shown on `output`, topmost first, without their
    /// borders, in its physical pixels; `only` that one.
    fn window_rects(&self, output: &Output, only: Option<ri3_core::tree::WindowId>) -> Vec<Rect> {
        let Some(node) = self.tree.output_by_name(&output.name()) else {
            return Vec::new();
        };
        let origin = self
            .space
            .output_geometry(output)
            .map(|g| g.loc)
            .unwrap_or_default();
        let scale = output.current_scale().fractional_scale();
        self.tree
            .layout(node)
            .frames
            .iter()
            .rev()
            .filter(|f| only.is_none_or(|id| f.window == id))
            .map(|f| physical(f.content.translate(-origin.x, -origin.y), scale))
            .collect()
    }

    /// Pictures of `outputs`, in their order.
    fn capture(&mut self, outputs: &[Output]) -> Result<Vec<Image>, String> {
        // The panel that asked for it may still be on the screen. It
        // asks over IPC; with a key, the user wants what is there.
        self.screenshots.hidden_layer = self.ipc.is_handling().then_some(PANEL);
        let mut backend = std::mem::take(&mut self.backend);
        let images = match &mut backend {
            Backend::None => Err("no screen".to_owned()),
            // No renderer: an empty desktop, for tests.
            Backend::Headless => outputs
                .iter()
                .map(|o| {
                    pixel_size(o)
                        .and_then(|s| Image::filled(s, self.theme.palette.background))
                        .ok_or_else(|| format!("no output {}", o.name()))
                })
                .collect(),
            Backend::Winit(w) => outputs
                .iter()
                .map(|o| draw(self, w.backend.renderer(), o))
                .collect(),
            Backend::Tty(t) => t.capture(self, outputs),
        };
        self.backend = backend;
        self.screenshots.hidden_layer = None;
        self.backend.request_redraw();
        images.map_err(|e| format!("cannot read the screen: {e}"))
    }

    /// Encodes `image` and brings it to `destination`, in a thread.
    fn deliver(&mut self, image: Image, destination: Destination) {
        let Some(tx) = self.screenshots.done.clone() else {
            return;
        };
        let files = self.config.screenshot.clone();
        let work = move || {
            let mut done = Done {
                png: None,
                saved: None,
                error: None,
            };
            match image.png() {
                Ok(png) => {
                    if destination.file() {
                        let saved =
                            directory(&files).and_then(|d| save(&d, files.file_names(), &png));
                        match saved {
                            Ok(path) => done.saved = Some(path),
                            Err(e) => done.error = Some(e),
                        }
                    }
                    if destination.clipboard() {
                        done.png = Some(png.into());
                    }
                }
                Err(e) => done.error = Some(e),
            }
            // Fails only while ri3 exits.
            let _ = tx.send(done);
        };
        let started = std::thread::Builder::new()
            .name("screenshot".into())
            .spawn(work);
        if let Err(e) = started {
            self.notice(&Notice::new(
                Level::Error,
                format!("Screenshot failed\n{e}"),
            ));
        }
    }

    fn screenshot_done(&mut self, done: Done) {
        let copied = done.png.is_some();
        if let Some(png) = done.png {
            set_data_device_selection(
                &self.display_handle,
                &self.seat,
                vec![MIME.to_owned()],
                SelectionData::Screenshot(png),
            );
            self.wayland_selection_to_x11(SelectionTarget::Clipboard, Some(vec![MIME.to_owned()]));
        }
        let notice = match (&done.error, &done.saved) {
            (Some(e), _) if copied => Notice::new(
                Level::Error,
                format!("Screenshot copied, but not saved\n{e}"),
            ),
            (Some(e), _) => Notice::new(Level::Error, format!("Screenshot failed\n{e}")),
            (None, Some(path)) => {
                let what = if copied { "copied and saved" } else { "saved" };
                Notice::new(Level::Info, format!("Screenshot {what}\n{}", short(path)))
            }
            (None, None) => Notice::new(Level::Info, "Screenshot copied"),
        };
        self.notice(&notice);
    }
}

// ---- selecting ----------------------------------------------------------------

impl Ri3 {
    fn begin_selecting(&mut self, destination: Destination) -> Result<(), String> {
        let outputs: Vec<Output> = self.outputs.values().cloned().collect();
        let images = self.capture(&outputs)?;
        let outputs = outputs
            .iter()
            .zip(images)
            .map(|(o, image)| Frozen {
                name: o.name(),
                origin: self
                    .space
                    .output_geometry(o)
                    .map(|g| g.loc)
                    .unwrap_or_default(),
                scale: o.current_scale().fractional_scale(),
                buffer: MemoryRenderBuffer::from_slice(
                    &image.rgba,
                    Fourcc::Abgr8888,
                    image.size(),
                    1,
                    Transform::Normal,
                    Some(vec![Rectangle::from_size(image.size().into())]),
                ),
                windows: self.window_rects(o, None),
                image,
                solids: Default::default(),
                label: None,
            })
            .collect();
        info!("screenshot: selecting an area");
        self.screenshots.selecting = Some(Selecting {
            destination,
            outputs,
            drag: None,
        });
        // No window has the pointer any more.
        if let Some(pointer) = self.seat.get_pointer() {
            let time = self.millis();
            pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
            self.select_motion(pointer.current_location(), time);
        }
        self.cursor.status = CursorImageStatus::default_named();
        Ok(())
    }

    fn millis(&self) -> u32 {
        u32::try_from(self.start_time.elapsed().as_millis()).unwrap_or(u32::MAX)
    }

    fn pointer_pos(&self) -> Point<f64, Logical> {
        self.seat
            .get_pointer()
            .map(|p| p.current_location())
            .unwrap_or_default()
    }

    fn output_name_at(&self, pos: Point<f64, Logical>) -> Option<String> {
        self.space.output_under(pos).next().map(Output::name)
    }

    /// Ends the selection; the window under the pointer gets it back.
    fn end_selecting(&mut self) -> Option<Selecting> {
        let selecting = self.screenshots.selecting.take()?;
        let (pos, time) = (self.pointer_pos(), self.millis());
        self.pointer_motion(pos, time);
        Some(selecting)
    }

    /// Ends the selection, if there is one, without a picture.
    pub fn cancel_screenshot(&mut self) {
        if self.end_selecting().is_some() {
            info!("screenshot: cancelled");
        }
    }

    /// The pointer moved while selecting.
    pub fn select_motion(&mut self, pos: Point<f64, Logical>, time: u32) {
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location: pos,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
        self.backend.request_redraw();
    }

    /// A pointer button; true if it belongs to the selection.
    pub fn select_button(&mut self, code: u32, state: ButtonState) -> bool {
        if state == ButtonState::Released {
            if !self.screenshots.buttons.remove(&code) {
                return false;
            }
            if code == BTN_LEFT {
                self.finish_drag();
            }
            return true;
        }
        if !self.screenshots.is_selecting() {
            return false;
        }
        self.screenshots.buttons.insert(code);
        match code {
            BTN_LEFT => {
                let pos = self.pointer_pos();
                let name = self.output_name_at(pos);
                if let Some(s) = &mut self.screenshots.selecting
                    && let Some(f) = s.outputs.iter().find(|f| Some(&f.name) == name.as_ref())
                {
                    s.drag = Some((f.name.clone(), f.spot(pos)));
                }
                self.backend.request_redraw();
            }
            BTN_RIGHT => self.cancel_screenshot(),
            _ => {}
        }
        true
    }

    /// The left button went up: that is the picture.
    fn finish_drag(&mut self) {
        let pos = self.pointer_pos();
        if self
            .screenshots
            .selecting
            .as_ref()
            .is_none_or(|s| s.drag.is_none())
        {
            return;
        }
        let Some(selecting) = self.end_selecting() else {
            return;
        };
        let image = selecting.drag.as_ref().and_then(|(name, from)| {
            let f = selecting.outputs.iter().find(|f| f.name == *name)?;
            f.image.crop(f.area(*from, f.spot(pos)))
        });
        if let Some(image) = image {
            self.deliver(image, selecting.destination);
        }
    }

    /// `Enter`: the whole output the pointer is on.
    pub fn select_output(&mut self) {
        let name = self.output_name_at(self.pointer_pos());
        let Some(selecting) = self.end_selecting() else {
            return;
        };
        let frozen = selecting
            .outputs
            .into_iter()
            .find(|f| Some(&f.name) == name.as_ref());
        if let Some(f) = frozen {
            self.deliver(f.image, selecting.destination);
        }
    }

    /// What `output` shows while an area is selected; `None` when none is.
    pub fn selection_elements<R>(
        &mut self,
        renderer: &mut R,
        output: &Output,
    ) -> Option<Vec<OutputElement<R>>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut selecting = self.screenshots.selecting.take()?;
        let pos = self.pointer_pos();
        let under = self.output_name_at(pos);
        let palette = &self.theme.palette;
        let colours = Colours {
            border: palette.accent,
            text: palette.text,
            background: palette.background,
        };
        let name = output.name();
        let bright = selecting
            .outputs
            .iter()
            .find(|f| f.name == name)
            .map(|f| selecting.bright(f, pos, under.as_deref()));
        let elements = bright.and_then(|bright| {
            let f = selecting.outputs.iter_mut().find(|f| f.name == name)?;
            Some(f.elements(renderer, bright, colours, &mut self.titles))
        });
        self.screenshots.selecting = Some(selecting);
        elements
    }
}

impl Frozen {
    /// Topmost first: the size, the border, the dark parts, the image.
    fn elements<R>(
        &mut self,
        renderer: &mut R,
        bright: Option<Rect>,
        colours: Colours,
        text: &mut TitleText,
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let size = self.image.size();
        let full = Rect::new(0, 0, size.0, size.1);
        let mut out = Vec::new();
        if let Some(r) = bright {
            out.extend(self.label_element(renderer, r, colours, text));
        }
        // Nothing bright: the first dark strip covers all of it.
        let area = bright.unwrap_or(Rect::new(0, size.1, size.0, 0));
        let border = (self.scale.round() as i32).max(1);
        let inner = Rect::new(
            area.x + border,
            area.y + border,
            (area.width - 2 * border).max(0),
            (area.height - 2 * border).max(0),
        );
        let frame = bright
            .map(|r| border_strips(r, inner))
            .unwrap_or([Rect::new(0, 0, 0, 0); 4]);
        let strips = frame
            .into_iter()
            .map(|r| (r, color(colours.border)))
            .chain(border_strips(full, area).into_iter().map(|r| (r, DIM)));
        for (buffer, (r, c)) in self.solids.iter_mut().zip(strips) {
            if r.width <= 0 || r.height <= 0 {
                continue;
            }
            buffer.update((r.width, r.height), c);
            out.push(OutputElement::Solid(SolidColorRenderElement::from_buffer(
                buffer,
                (r.x, r.y),
                Scale::from(1.0),
                1.0,
                Kind::Unspecified,
            )));
        }
        out.extend(memory_element(
            renderer,
            &self.buffer,
            (0, 0),
            size,
            self.scale,
        ));
        out
    }

    /// The size of `area`, below its right end, or in it at the bottom.
    fn label_element<R>(
        &mut self,
        renderer: &mut R,
        area: Rect,
        colours: Colours,
        text: &mut TitleText,
    ) -> Option<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let px = |v: i32| (f64::from(v) * self.scale).round() as i32;
        let line = format!("{} × {}", area.width, area.height);
        if self.label.as_ref().is_none_or(|(l, ..)| *l != line) {
            let height = px(LABEL_HEIGHT);
            let chars = i32::try_from(line.chars().count()).unwrap_or(0);
            // Digits are about 0.36 of the height wide.
            let width = chars * height * 2 / 5 + 2 * px(LABEL_PADDING);
            let buffer = text.label(
                &line,
                (width, height),
                px(LABEL_PADDING),
                colours.text,
                colours.background,
            );
            self.label = Some((line, (width, height), buffer));
        }
        let (_, (w, h), buffer) = self.label.as_ref()?;
        let (width, height) = self.image.size();
        let gap = px(LABEL_GAP);
        let x = (area.right() - w).clamp(0, (width - w).max(0));
        let below = area.bottom() + gap;
        let y = if below + h <= height {
            below
        } else {
            (area.bottom() - h - gap).max(0)
        };
        memory_element(renderer, buffer, (x, y), (*w, *h), self.scale)
    }
}

/// `buffer`, of `size` pixels, at `loc`, drawn pixel for pixel.
fn memory_element<R>(
    renderer: &mut R,
    buffer: &MemoryRenderBuffer,
    loc: (i32, i32),
    size: (i32, i32),
    scale: f64,
) -> Option<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let logical = |v: i32| (f64::from(v) / scale).round() as i32;
    match MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        Point::<f64, Physical>::from((f64::from(loc.0), f64::from(loc.1))),
        buffer,
        None,
        Some(Rectangle::from_size(
            (f64::from(size.0), f64::from(size.1)).into(),
        )),
        Some((logical(size.0), logical(size.1)).into()),
        Kind::Unspecified,
    ) {
        Ok(e) => Some(OutputElement::Memory(e)),
        Err(e) => {
            warn!("screenshot: {e:?}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3 × 2 pixels, each with its own colour.
    fn image() -> Image {
        let rgba = (0..6u8).flat_map(|i| [i, i + 10, i + 20, 0]).collect();
        Image::new(3, 2, rgba).unwrap()
    }

    fn reds(i: &Image) -> Vec<u8> {
        i.rgba.chunks_exact(4).map(|p| p[0]).collect()
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ri3-shot-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn pictures_are_cut() {
        let i = image();
        assert_eq!(reds(&i.crop(Rect::new(1, 0, 2, 2)).unwrap()), [1, 2, 4, 5]);
        assert_eq!(reds(&i.crop(Rect::new(2, 1, 9, 9)).unwrap()), [5]);
        assert_eq!(reds(&i.crop(Rect::new(-1, -1, 2, 2)).unwrap()), [0]);
        assert_eq!(i.crop(Rect::new(3, 0, 1, 1)), None);
        assert_eq!(Image::new(3, 2, vec![0; 5]), None);
    }

    #[test]
    fn png_holds_the_pixels() {
        let png = image().png().unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut rgb = vec![0; 18];
        let info = reader.next_frame(&mut rgb).unwrap();
        assert_eq!((info.width, info.height), (3, 2));
        assert_eq!(info.color_type, png::ColorType::Rgb);
        assert_eq!(rgb[..6], [0, 10, 20, 1, 11, 21]);
        assert_eq!(rgb[15..], [5, 15, 25]);
    }

    #[test]
    fn files_never_replace_others() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("names");
        let names = || ["a.png", "a-2.png"].map(str::to_owned);
        let first = save(&d.join("new/dir"), names(), b"1").unwrap();
        let mode = std::fs::metadata(&first).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let second = save(&d.join("new/dir"), names(), b"2").unwrap();
        assert_eq!(second, d.join("new/dir/a-2.png"));
        assert!(
            save(&d.join("new/dir"), names(), b"3")
                .unwrap_err()
                .contains("too many")
        );
        assert_eq!(std::fs::read(first).unwrap(), b"1");
        // A file where the directory should be.
        let e = save(&second, names(), b"4").unwrap_err();
        assert!(e.contains("a-2.png"), "{e}");
        assert_eq!(std::fs::read(second).unwrap(), b"2");
        let _ = std::fs::remove_dir_all(d);
    }
}
