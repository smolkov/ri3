//! `network`: the wired and Wi-Fi state, from the Wi-Fi backend.

use super::{Level, Output};
use ri3_services::wifi::{Link, State, bars_text};

/// `LAN` with a cable connected; else `connecting…` while a cable comes
/// up; else the Wi-Fi state: `▂▄▆█ HomeNet` when connected,
/// `connecting…`, `disconnected` or `Wi-Fi off` (muted). Hidden without
/// NetworkManager, or without a Wi-Fi adapter and a cable.
pub fn text(state: &State) -> Option<Output> {
    let muted = |t: &str| Output {
        text: t.into(),
        level: Level::Muted,
    };
    if state.wired_with(Link::Connected).is_some() {
        return Some(Output::normal("LAN"));
    }
    let wifi_connected = state.available && state.link == Link::Connected;
    if state.wired_with(Link::Connecting).is_some() && !wifi_connected {
        return Some(Output::normal("connecting…"));
    }
    if !state.available {
        return (!state.wired.is_empty()).then(|| muted("disconnected"));
    }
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
    use ri3_services::wifi::{Current, Wired};

    fn cable(link: Link) -> Wired {
        Wired {
            interface: "enp0s31f6".into(),
            link,
            ..Wired::default()
        }
    }

    fn home() -> Option<Current> {
        Some(Current {
            ssid: "HomeNet".into(),
            strength: 80,
            ..Current::default()
        })
    }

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
        s.current = home();
        assert_eq!(text(&s), Some(Output::normal("▂▄▆█ HomeNet")));
    }

    #[test]
    fn a_connected_cable_shows_lan() {
        // Cable and Wi-Fi off.
        let mut s = State {
            available: true,
            wired: vec![cable(Link::Connected)],
            ..State::default()
        };
        assert_eq!(text(&s), Some(Output::normal("LAN")));
        // Cable and Wi-Fi connected: only `LAN`.
        s.enabled = true;
        s.link = Link::Connected;
        s.current = home();
        assert_eq!(text(&s), Some(Output::normal("LAN")));
        // Cable without a Wi-Fi adapter.
        let s = State {
            wired: vec![cable(Link::Disconnected), cable(Link::Connected)],
            ..State::default()
        };
        assert_eq!(text(&s), Some(Output::normal("LAN")));
    }

    #[test]
    fn a_cable_coming_up() {
        let mut s = State {
            available: true,
            enabled: true,
            wired: vec![cable(Link::Connecting)],
            ..State::default()
        };
        assert_eq!(text(&s), Some(Output::normal("connecting…")));
        // Wi-Fi connected wins over a cable still coming up.
        s.link = Link::Connected;
        s.current = home();
        assert_eq!(text(&s), Some(Output::normal("▂▄▆█ HomeNet")));
        // No Wi-Fi adapter.
        let s = State {
            wired: vec![cable(Link::Connecting)],
            ..State::default()
        };
        assert_eq!(text(&s), Some(Output::normal("connecting…")));
    }

    #[test]
    fn a_cable_that_is_not_connected() {
        // Wi-Fi as without the cable.
        let s = State {
            available: true,
            wired: vec![cable(Link::Disconnected)],
            ..State::default()
        };
        assert_eq!(text(&s).unwrap().text, "Wi-Fi off");
        // No Wi-Fi adapter: muted `disconnected`, not hidden.
        let s = State {
            wired: vec![cable(Link::Disconnected)],
            ..State::default()
        };
        let out = text(&s).unwrap();
        assert_eq!(out.text, "disconnected");
        assert_eq!(out.level, Level::Muted);
    }
}
