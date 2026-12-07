//! `volume`: the default output's volume, from the sound backend.

use super::{Level, Output};
use ri3_services::sound::State;

/// `VOL 62%`, or `VOL muted` (muted); `VOL –` (muted) without a sound
/// server or output device, so the panel can still be opened to fix it.
pub fn text(state: &State) -> Option<Output> {
    let Some(out) = state.output().filter(|_| state.problem().is_none()) else {
        return Some(Output {
            text: "VOL –".into(),
            level: Level::Muted,
        });
    };
    Some(if out.muted {
        Output {
            text: "VOL muted".into(),
            level: Level::Muted,
        }
    } else {
        Output::normal(format!("VOL {}%", out.volume))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ri3_services::sound::Device;

    #[test]
    fn texts() {
        let none = Some(Output {
            text: "VOL –".into(),
            level: Level::Muted,
        });
        let mut s = State::default();
        assert_eq!(text(&s), none);
        s.connected = true;
        assert_eq!(text(&s), none);
        s.outputs.push(Device {
            name: "a".into(),
            volume: 62,
            ..Device::default()
        });
        s.default_output = "a".into();
        assert_eq!(text(&s), Some(Output::normal("VOL 62%")));
        s.outputs[0].muted = true;
        assert_eq!(text(&s).unwrap().level, Level::Muted);
    }
}
