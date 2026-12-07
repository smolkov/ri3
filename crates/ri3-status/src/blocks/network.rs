//! `network`: the Wi-Fi state, from the Wi-Fi backend.

use super::{Level, Output};
use ri3_services::wifi::{Link, State, bars_text};

/// `▂▄▆█ HomeNet` when connected, `connecting…`, `disconnected` or
/// `Wi-Fi off` (muted). Hidden without NetworkManager or a Wi-Fi adapter.
pub fn text(state: &State) -> Option<Output> {
    if !state.available {
        return None;
    }
    let muted = |t: &str| Output {
        text: t.into(),
        level: Level::Muted,
    };
    Some(match (state.enabled, state.link, &state.current) {
        (false, _, _) => muted("Wi-Fi off"),
        (true, Link::Connected, Some(c)) => {
            Output::normal(format!("{} {}", bars_text(c.strength), c.ssid))
        }
        (true, Link::Connecting, _) => Output::normal("connecting…"),
        _ => muted("disconnected"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ri3_services::wifi::Current;

    #[test]
    fn texts() {
        let mut s = State::default();
        assert_eq!(text(&s), None);
        s.available = true;
        assert_eq!(text(&s).unwrap().text, "Wi-Fi off");
        assert_eq!(text(&s).unwrap().level, Level::Muted);
        s.enabled = true;
        assert_eq!(text(&s).unwrap().text, "disconnected");
        s.link = Link::Connecting;
        assert_eq!(text(&s), Some(Output::normal("connecting…")));
        s.link = Link::Connected;
        s.current = Some(Current {
            ssid: "HomeNet".into(),
            strength: 80,
            ..Current::default()
        });
        assert_eq!(text(&s), Some(Output::normal("▂▄▆█ HomeNet")));
    }
}
