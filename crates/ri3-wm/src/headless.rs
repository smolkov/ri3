//! The headless backend (`--headless`): one virtual output and no
//! drawing. Clients still get frame callbacks, so they keep working. Used
//! by the smoke test.

use std::time::Duration;

use ri3_core::geometry::Rect;
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use crate::backend::Backend;
use crate::state::Ri3;

pub const OUTPUT_NAME: &str = "headless";
const FRAME: Duration = Duration::from_millis(16);

pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let size = (1920, 1080);
    let mode = Mode {
        size: size.into(),
        refresh: 60_000,
    };
    let output = Output::new(
        OUTPUT_NAME.into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "ri3".into(),
            model: "headless".into(),
        },
    );
    output.create_global::<Ri3>(&state.display_handle);
    output.change_current_state(Some(mode), None, None, Some((0, 0).into()));
    output.set_preferred(mode);
    state.backend = Backend::Headless;
    state.add_output(output.clone(), Rect::new(0, 0, size.0, size.1));

    handle
        .insert_source(Timer::from_duration(FRAME), move |_, (), state| {
            let time = state.start_time.elapsed();
            if let Some(node) = state.tree.output_by_name(OUTPUT_NAME) {
                for frame in state.tree.layout(node).frames {
                    if let Some(window) = state.windows.get(&frame.window) {
                        window.send_frame(&output, time, Some(Duration::ZERO), |_, _| {
                            Some(output.clone())
                        });
                    }
                }
            }
            state.space.refresh();
            state.popups.cleanup();
            TimeoutAction::ToDuration(FRAME)
        })
        .map_err(|e| format!("frame timer: {e}"))?;
    Ok(())
}
