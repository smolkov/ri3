//! The headless backend (`--headless`): virtual outputs and no drawing.
//! Clients still get frame callbacks, so they keep working. Used by the
//! smoke tests.
//!
//! One output `headless` of 1920x1080, or those `RI3_HEADLESS_OUTPUTS`
//! lists (`"A=1920x1080,B=2560x1440"`), each with that one mode.

use std::time::Duration;

use ri3_core::outputs::{Head, Mode};
use smithay::output::{Output, PhysicalProperties, Subpixel};
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use crate::backend::Backend;
use crate::state::Ri3;

pub const OUTPUT_NAME: &str = "headless";
pub const OUTPUTS_ENV: &str = "RI3_HEADLESS_OUTPUTS";
const FRAME: Duration = Duration::from_millis(16);

pub fn init(state: &mut Ri3, handle: &LoopHandle<'static, Ri3>) -> Result<(), String> {
    let list = match std::env::var(OUTPUTS_ENV) {
        Ok(spec) => {
            crate::displays::parse_headless(&spec).map_err(|e| format!("{OUTPUTS_ENV}: {e}"))?
        }
        Err(_) => Vec::new(),
    };
    let list = if list.is_empty() {
        vec![(
            OUTPUT_NAME.to_owned(),
            ri3_core::geometry::Rect::new(0, 0, 1920, 1080),
        )]
    } else {
        list
    };
    let heads = list
        .into_iter()
        .map(|(name, size)| {
            let mode = Mode {
                width: u32::try_from(size.width).unwrap_or(1),
                height: u32::try_from(size.height).unwrap_or(1),
                refresh: 60_000,
            };
            let output = Output::new(
                name.clone(),
                PhysicalProperties {
                    size: (0, 0).into(),
                    subpixel: Subpixel::Unknown,
                    make: "ri3".into(),
                    model: "headless".into(),
                },
            );
            let m = crate::displays::to_smithay_mode(mode);
            output.add_mode(m);
            output.set_preferred(m);
            let head = Head {
                serial: name.clone(),
                name,
                make: "ri3".into(),
                model: "headless".into(),
                modes: vec![mode],
                preferred: Some(0),
            };
            (head, output)
        })
        .collect();
    state.backend = Backend::Headless;
    state.connect_displays(heads);

    handle
        .insert_source(Timer::from_duration(FRAME), move |_, (), state| {
            let outputs: Vec<Output> = state.outputs.values().cloned().collect();
            for output in outputs {
                if let Some(node) = state.tree.output_by_name(&output.name()) {
                    let layout = state.tree.layout(node);
                    state.send_frames(&output, &layout);
                }
            }
            state.space.refresh();
            state.popups.cleanup();
            TimeoutAction::ToDuration(FRAME)
        })
        .map_err(|e| format!("frame timer: {e}"))?;
    Ok(())
}
