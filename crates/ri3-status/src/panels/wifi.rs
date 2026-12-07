//! The Wi-Fi quick panel (`spec/wifi.md#quick-panel`): the on/off
//! switch, the current connection, up to 8 networks, connecting with an
//! inline password field, disconnecting, scanning and failure reasons.
//! Without airplane mode and *All settings…*, which come later.

use iced::widget::{Column, button, container, row, text, toggler};
use iced::{Background, Border, Element, Length};
use ri3_core::theme::Theme;

use super::{Key, Metrics, color, height, label, row as panel_row, selected_row, separator};
use ri3_services::wifi::{Link, Network, Request, State, band, bars_text, link_text, rows};

#[derive(Clone, Debug)]
pub enum Msg {
    Enable(bool),
    /// A click on a network's row.
    Row(String),
    Scan,
    /// *All settings…*: the Wi-Fi page of the settings window.
    AllSettings,
}

/// The panel's own state; the networks are in [`State`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    /// The row the keyboard is on.
    pub selected: usize,
    /// The password field: the network and what is typed so far.
    pub password: Option<(String, String)>,
    /// The current network, asked to confirm a disconnect.
    pub confirm: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub requests: Vec<Request>,
    pub close: bool,
}

impl Outcome {
    fn request(r: Request) -> Self {
        Self {
            requests: vec![r],
            close: false,
        }
    }
}

fn is_current(state: &State, ssid: &str) -> bool {
    state.link != Link::Disconnected && state.current.as_ref().is_some_and(|c| c.ssid == ssid)
}

impl Panel {
    /// Stays open while connecting or while the password field has text.
    pub fn busy(&self, state: &State) -> bool {
        state.connecting.is_some() || self.password.as_ref().is_some_and(|(_, p)| !p.is_empty())
    }

    /// A click on, or `Enter` on, a network's row.
    fn act(&mut self, ssid: &str, state: &State) -> Outcome {
        let Some(network) = state.networks.iter().find(|n| n.ssid == ssid) else {
            return Outcome::default();
        };
        if is_current(state, ssid) {
            if self.confirm.as_deref() == Some(ssid) {
                self.confirm = None;
                return Outcome::request(Request::Disconnect);
            }
            self.confirm = Some(ssid.to_owned());
            return Outcome::default();
        }
        self.confirm = None;
        if network.saved || !network.secured {
            self.password = None;
            return Outcome::request(Request::Connect {
                ssid: ssid.to_owned(),
                password: None,
            });
        }
        if self.password.as_ref().is_none_or(|(s, _)| s != ssid) {
            self.password = Some((ssid.to_owned(), String::new()));
        }
        Outcome::default()
    }

    pub fn update(&mut self, msg: Msg, state: &State) -> Vec<Request> {
        match msg {
            Msg::Enable(on) => vec![Request::Enable(on)],
            Msg::Scan => vec![Request::Scan],
            Msg::AllSettings => Vec::new(),
            Msg::Row(ssid) => {
                if let Some(i) = rows(state).iter().position(|n| n.ssid == ssid) {
                    self.selected = i;
                }
                self.act(&ssid, state).requests
            }
        }
    }

    pub fn key(&mut self, key: &Key, state: &State) -> Outcome {
        // The password field takes typing first.
        if let Some((ssid, typed)) = &mut self.password {
            match key {
                Key::Text(t) => {
                    typed.push_str(t);
                    return Outcome::default();
                }
                Key::Backspace => {
                    typed.pop();
                    return Outcome::default();
                }
                Key::Escape => {
                    self.password = None;
                    return Outcome::default();
                }
                Key::Enter if !typed.is_empty() => {
                    let r = Request::Connect {
                        ssid: ssid.clone(),
                        password: Some(std::mem::take(typed)),
                    };
                    self.password = None;
                    return Outcome::request(r);
                }
                _ => {}
            }
        }
        let list = rows(state);
        match key {
            Key::Escape if self.confirm.is_some() => {
                self.confirm = None;
                Outcome::default()
            }
            Key::Escape => Outcome {
                close: true,
                ..Outcome::default()
            },
            Key::Up | Key::Tab { back: true } => {
                self.selected = self.selected.saturating_sub(1);
                self.confirm = None;
                Outcome::default()
            }
            Key::Down | Key::Tab { back: false } => {
                self.selected = (self.selected + 1).min(list.len().saturating_sub(1));
                self.confirm = None;
                Outcome::default()
            }
            Key::Enter => match list.get(self.selected) {
                Some(n) => {
                    let ssid = n.ssid.clone();
                    self.act(&ssid, state)
                }
                None => Outcome::default(),
            },
            _ => Outcome::default(),
        }
    }

    pub fn height(&self, state: &State, theme: &Theme, m: &Metrics) -> u32 {
        let (_, rows, seps) = self.content(state, theme, m);
        height(rows, seps, m)
    }

    pub fn view<'a>(&self, state: &'a State, theme: &Theme, m: &Metrics) -> Element<'a, Msg> {
        let (items, _, _) = self.content(state, theme, m);
        Column::with_children(items).width(Length::Fill).into()
    }

    fn content<'a>(
        &self,
        state: &'a State,
        theme: &Theme,
        m: &Metrics,
    ) -> (Vec<Element<'a, Msg>>, usize, usize) {
        let mut items: Vec<Element<'a, Msg>> = Vec::new();
        let (mut count, mut seps) = (0, 0);
        let mut push = |items: &mut Vec<Element<'a, Msg>>, e: Element<'a, Msg>| {
            items.push(e);
            count += 1;
        };
        if !state.available {
            push(
                &mut items,
                panel_row(m, label(m, "No Wi-Fi adapter", theme.text_muted)),
            );
            return (items, count, seps);
        }
        // The switch.
        let switch = toggler(state.enabled)
            .on_toggle(Msg::Enable)
            .size(m.size * 1.4);
        push(
            &mut items,
            panel_row(
                m,
                row![label(m, "Wi-Fi", theme.text).width(Length::Fill), switch]
                    .align_y(iced::alignment::Vertical::Center),
            ),
        );
        if !state.enabled {
            return (items, count, seps);
        }
        // The current connection.
        let (name, strength) = match &state.current {
            Some(c) => (c.ssid.as_str(), c.strength),
            None => ("Not connected", 0),
        };
        let link = if state.current.is_some() || state.link != Link::Disconnected {
            link_text(state)
        } else {
            ""
        };
        let link_color = match state.link {
            Link::Connected if state.internet => theme.success,
            Link::Connected => theme.warning,
            _ => theme.text_muted,
        };
        push(
            &mut items,
            panel_row(
                m,
                row![
                    label(m, bars_text(strength), theme.text).width(Length::Fixed(m.size * 3.0)),
                    label(m, name, theme.text).width(Length::Fill),
                    label(m, link, link_color),
                ]
                .spacing(8),
            ),
        );
        if let Some(c) = &state.current
            && state.link == Link::Connected
        {
            let details: Vec<&str> = [c.address.as_deref(), band(c.frequency)]
                .into_iter()
                .flatten()
                .collect();
            let small = text(details.join(" · "))
                .font(m.font)
                .size(m.small())
                .color(color(theme.text_muted));
            push(
                &mut items,
                panel_row(
                    m,
                    row![
                        iced::widget::Space::new().width(Length::Fixed(m.size * 3.0)),
                        small
                    ],
                ),
            );
        }
        items.push(separator(theme));
        seps += 1;
        // The networks.
        let list = rows(state);
        if list.is_empty() {
            push(
                &mut items,
                panel_row(m, label(m, "No networks found", theme.text_muted)),
            );
        }
        let selected = self.selected.min(list.len().saturating_sub(1));
        for (i, n) in list.iter().enumerate() {
            push(
                &mut items,
                self.network_row(state, theme, m, n, i == selected),
            );
            let extra = self.extra_line(state, theme, m, n);
            if let Some(e) = extra {
                push(&mut items, e);
            }
        }
        items.push(separator(theme));
        seps += 1;
        let hover = color(theme.surface);
        let scan = button(label(m, "⟳ Scan", theme.accent))
            .padding([2, 6])
            .on_press(Msg::Scan)
            .style(move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered)
                    .then_some(Background::Color(hover)),
                border: Border::default().rounded(4),
                ..button::Style::default()
            });
        let all = button(label(m, "All settings…", theme.accent))
            .padding([2, 6])
            .on_press(Msg::AllSettings)
            .style(move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered)
                    .then_some(Background::Color(hover)),
                border: Border::default().rounded(4),
                ..button::Style::default()
            });
        push(
            &mut items,
            panel_row(
                m,
                row![scan, iced::widget::Space::new().width(Length::Fill), all],
            ),
        );
        (items, count, seps)
    }

    fn network_row<'a>(
        &self,
        state: &State,
        theme: &Theme,
        m: &Metrics,
        n: &'a Network,
        selected: bool,
    ) -> Element<'a, Msg> {
        let mark = if state.connecting.as_deref() == Some(n.ssid.as_str()) {
            "…"
        } else if is_current(state, &n.ssid) {
            "✓"
        } else if n.secured && !n.saved {
            "🔒"
        } else {
            ""
        };
        let mark_color = if is_current(state, &n.ssid) {
            theme.success
        } else {
            theme.text_muted
        };
        let content = row![
            label(m, bars_text(n.strength), theme.text).width(Length::Fixed(m.size * 3.0)),
            label(m, n.ssid.as_str(), theme.text).width(Length::Fill),
            label(m, mark, mark_color),
        ]
        .spacing(8);
        let press = button(content)
            .padding(0)
            .width(Length::Fill)
            .on_press(Msg::Row(n.ssid.clone()))
            .style(|_, _| button::Style::default());
        selected_row(m, theme, selected, press)
    }

    /// The line under a network: its password field, a disconnect
    /// question, or why connecting failed.
    fn extra_line<'a>(
        &self,
        state: &State,
        theme: &Theme,
        m: &Metrics,
        n: &Network,
    ) -> Option<Element<'a, Msg>> {
        let indent = || iced::widget::Space::new().width(Length::Fixed(m.size * 3.0));
        if let Some((ssid, typed)) = &self.password
            && *ssid == n.ssid
        {
            let shown = if typed.is_empty() {
                label(m, "Password, then Enter", theme.text_muted)
            } else {
                label(m, "•".repeat(typed.chars().count()), theme.text)
            };
            let (bg, edge) = (color(theme.surface), color(theme.accent));
            let field = container(shown)
                .padding([2, 6])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg)),
                    border: Border {
                        color: edge,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..container::Style::default()
                });
            return Some(panel_row(m, row![indent(), field]));
        }
        if self.confirm.as_deref() == Some(n.ssid.as_str()) {
            let ask = label(m, "Disconnect? Click again", theme.warning);
            return Some(panel_row(m, row![indent(), ask]));
        }
        if let Some((ssid, failure)) = &state.failure
            && *ssid == n.ssid
        {
            return Some(panel_row(
                m,
                row![indent(), label(m, failure.message(), theme.urgent)],
            ));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ri3_services::wifi::Current;

    fn state() -> State {
        let net = |ssid: &str, strength, secured, saved| Network {
            ssid: ssid.into(),
            strength,
            secured,
            saved,
            frequency: 5180,
            ..Network::default()
        };
        State {
            available: true,
            enabled: true,
            link: Link::Connected,
            internet: true,
            current: Some(Current {
                ssid: "home".into(),
                strength: 90,
                frequency: 5180,
                address: Some("192.168.1.23".into()),
                ..Current::default()
            }),
            networks: vec![
                net("home", 90, true, true),
                net("office", 70, true, false),
                net("cafe", 40, false, false),
            ],
            ..State::default()
        }
    }

    fn connect(ssid: &str, password: Option<&str>) -> Request {
        Request::Connect {
            ssid: ssid.into(),
            password: password.map(str::to_owned),
        }
    }

    #[test]
    fn open_networks_connect_and_secured_ones_ask_for_a_password() {
        let s = state();
        let mut p = Panel::default();
        assert_eq!(
            p.update(Msg::Row("cafe".into()), &s),
            [connect("cafe", None)]
        );
        assert!(p.update(Msg::Row("office".into()), &s).is_empty());
        assert_eq!(p.password, Some(("office".into(), String::new())));
        assert!(!p.busy(&s));
        for c in ["s", "3", "c"] {
            p.key(&Key::Text(c.into()), &s);
        }
        p.key(&Key::Backspace, &s);
        assert!(p.busy(&s));
        assert_eq!(
            p.key(&Key::Enter, &s).requests,
            [connect("office", Some("s3"))]
        );
        assert_eq!(p.password, None);
    }

    #[test]
    fn escape_cancels_the_field_then_closes() {
        let s = state();
        let mut p = Panel::default();
        p.update(Msg::Row("office".into()), &s);
        assert!(!p.key(&Key::Escape, &s).close);
        assert_eq!(p.password, None);
        assert!(p.key(&Key::Escape, &s).close);
    }

    #[test]
    fn disconnecting_needs_a_confirmation() {
        let s = state();
        let mut p = Panel::default();
        assert!(p.update(Msg::Row("home".into()), &s).is_empty());
        assert_eq!(p.confirm.as_deref(), Some("home"));
        assert_eq!(p.update(Msg::Row("home".into()), &s), [Request::Disconnect]);
    }

    #[test]
    fn arrows_move_and_enter_acts() {
        let s = state();
        let mut p = Panel::default();
        p.key(&Key::Down, &s);
        p.key(&Key::Down, &s);
        p.key(&Key::Down, &s);
        assert_eq!(p.selected, 2);
        assert_eq!(p.key(&Key::Enter, &s).requests, [connect("cafe", None)]);
        p.key(&Key::Up, &s);
        p.key(&Key::Enter, &s);
        assert_eq!(p.password.as_ref().unwrap().0, "office");
    }

    #[test]
    fn busy_while_connecting() {
        let mut s = state();
        let p = Panel::default();
        assert!(!p.busy(&s));
        s.connecting = Some("office".into());
        assert!(p.busy(&s));
    }
}
