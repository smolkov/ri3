//! The nested backend: `ri3` runs in a window of the current session.

use ri3_core::outputs::Head;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::winit::{self, WinitEvent, WinitGraphicsBackend};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::calloop::LoopHandle;
use smithay::utils::Transform;
use tracing::{error, warn};

use crate::backend::Backend;
use crate::render::color;
use crate::state::Ri3;

const OUTPUT_NAME: &str = "winit";

pub struct WinitData {
    pub backend: WinitGraphicsBackend<GlesRenderer>,
    pub output: Output,
    pub damage_tracker: OutputDamageTracker,
}

pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let (backend, events) =
        winit::init::<GlesRenderer>().map_err(|e| format!("nested window: {e}"))?;
    let size = backend.window_size();
    let mode = Mode {
        size,
        refresh: 60_000,
    };
    let output = Output::new(
        OUTPUT_NAME.into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "ri3".into(),
            model: "nested".into(),
        },
    );
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    let damage_tracker = OutputDamageTracker::from_output(&output);
    let mut backend = backend;
    let (node, formats) = {
        use smithay::backend::egl::EGLDevice;
        use smithay::backend::renderer::ImportDma;
        let renderer = backend.renderer();
        let node = EGLDevice::device_for_display(renderer.egl_context().display())
            .ok()
            .and_then(|d| d.try_get_render_node().ok().flatten())
            .map(|n| n.dev_id());
        (node, renderer.dmabuf_formats().into_iter().collect())
    };
    state.offer_dmabuf(node, formats);
    state.backend = Backend::Winit(Box::new(WinitData {
        backend,
        output: output.clone(),
        damage_tracker,
    }));
    // Only `scale` applies: the window decides the rest.
    state.displays.nested = true;
    let head = Head {
        name: OUTPUT_NAME.into(),
        make: "ri3".into(),
        model: "nested".into(),
        serial: OUTPUT_NAME.into(),
        modes: vec![crate::displays::from_smithay_mode(mode)],
        preferred: Some(0),
    };
    state.connect_displays(vec![(head, output)]);

    handle
        .insert_source(events, |event, (), state| match event {
            WinitEvent::Resized { size, .. } => {
                if let Backend::Winit(w) = &state.backend {
                    let mode = Mode {
                        size,
                        refresh: 60_000,
                    };
                    w.output.set_preferred(mode);
                    state.display_modes_changed(
                        OUTPUT_NAME,
                        vec![crate::displays::from_smithay_mode(mode)],
                    );
                }
            }
            WinitEvent::Input(event) => state.handle_input(event),
            WinitEvent::Redraw => render(state),
            WinitEvent::CloseRequested => state.loop_signal.stop(),
            WinitEvent::Focus(_) => {}
        })
        .map_err(|e| format!("nested window events: {e}"))?;
    Ok(())
}

fn render(state: &mut Ri3) {
    let Backend::Winit(mut w) = std::mem::take(&mut state.backend) else {
        return;
    };
    let Some(output_node) = state.tree.output_by_name(OUTPUT_NAME) else {
        state.backend = Backend::Winit(w);
        return;
    };
    let layout = state.tree.layout(output_node);
    let age = w.backend.buffer_age().unwrap_or(0);
    let result = match w.backend.bind() {
        Ok((renderer, mut framebuffer)) => {
            let elements = state.output_elements(renderer, &w.output, &layout);
            w.damage_tracker
                .render_output(
                    renderer,
                    &mut framebuffer,
                    age,
                    &elements,
                    color(state.theme.palette.background),
                )
                .map(|r| r.damage.cloned())
                .map_err(|e| format!("{e:?}"))
        }
        Err(e) => Err(format!("{e:?}")),
    };
    match result {
        Ok(damage) => {
            if let Err(e) = w.backend.submit(damage.as_deref()) {
                warn!("submit frame: {e:?}");
            }
        }
        Err(e) => error!("render: {e}"),
    }

    state.send_frames(&w.output, &layout);
    state.space.refresh();
    state.popups.cleanup();
    state.backend = Backend::Winit(w);
}
