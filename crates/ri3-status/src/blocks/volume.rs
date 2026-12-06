//! `volume`: the default output's volume, from the sound backend.

use super::{Level, Output};
use crate::sound::State;

/// `VOL 62%`, or `VOL muted` (muted). Hidden without a sound server.
pub fn text(state: &State) -> Option<Output> {
    if !state.connected {
        return None;
    }
    let out = state.output()?;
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
    use crate::sound::Device;

    #[test]
    fn texts() {
        let mut s = State::default();
        assert_eq!(text(&s), None);
        s.connected = true;
        assert_eq!(text(&s), None);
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
