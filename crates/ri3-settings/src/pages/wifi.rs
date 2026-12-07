//! The Wi-Fi page (`spec/settings.md`, RFC 0009): the adapter, the
//! current connection, every network in range, hidden and enterprise
//! networks, and the saved networks. NetworkManager keeps all of it; the
//! page writes nothing to the config.

use std::time::{Duration, Instant};

use iced::widget::{Column, button, column, container, pick_list, row, text, text_input, toggler};
use iced::{Alignment, Element, Length};
use ri3_services::wifi::{
    Eap, Join, Link, Metered, Network, Request, Saved, Security, State, band, bars_text, link_text,
    sorted,
};

use super::{LABEL, NOTE, heading, warning};

/// How often the page scans while it is shown.
pub const SCAN_EVERY: Duration = Duration::from_secs(30);

/// Saved networks get a search field above this many.
const SEARCH_FROM: usize = 10;

/// How a hidden network is secured, as the form offers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    None,
    Personal,
    Enterprise,
}

impl Kind {
    const ALL: [Self; 3] = [Self::None, Self::Personal, Self::Enterprise];
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::None => "None",
            Self::Personal => "WPA/WPA2/WPA3 Personal",
            Self::Enterprise => "Enterprise",
        })
    }
}

/// The fields of a network being joined: in a row for a network in
/// range, or the *Hidden network…* form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    pub ssid: String,
    pub hidden: bool,
    pub kind: Kind,
    pub password: String,
    pub show: bool,
    pub method: Eap,
    pub identity: String,
    pub ca_cert: String,
}

impl Form {
    /// The request, or what is missing.
    pub fn join(&self) -> Result<Join, &'static str> {
        let ssid = self.ssid.trim();
        if ssid.is_empty() {
            return Err("Enter the network name.");
        }
        let security = match self.kind {
            Kind::None => Security::Open,
            Kind::Personal if self.password.len() < 8 => {
                return Err("A WPA password has at least 8 characters.");
            }
            Kind::Personal => Security::Personal(self.password.clone()),
            Kind::Enterprise if self.identity.trim().is_empty() => {
                return Err("Enter the user name.");
            }
            Kind::Enterprise => Security::Enterprise {
                method: self.method,
                identity: self.identity.trim().to_owned(),
                password: self.password.clone(),
                ca_cert: Some(self.ca_cert.trim().to_owned()).filter(|c| !c.is_empty()),
            },
        };
        Ok(Join {
            ssid: ssid.to_owned(),
            hidden: self.hidden,
            security,
        })
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Enable(bool),
    Adapter(String),
    Scan,
    Disconnect,
    /// A click on a network in range.
    Row(String),
    /// *Hidden network…*.
    Hidden,
    Name(String),
    Kind(Kind),
    Password(String),
    Show(bool),
    Method(Eap),
    Identity(String),
    CaCert(String),
    Connect,
    Cancel,
    Search(String),
    Autoconnect(String, bool),
    Priority(String, String),
    PriorityDone(String),
    Metered(String, Metered),
    Forget(String),
    ForgetSure,
    Tick,
}

#[derive(Debug, Default)]
pub struct Wifi {
    form: Option<Form>,
    search: String,
    /// Priorities being typed, by connection path.
    priorities: Vec<(String, String)>,
    /// The saved network asked about before it is forgotten.
    forget: Option<String>,
    last_scan: Option<Instant>,
    note: Option<&'static str>,
}

impl Wifi {
    /// The page is shown: scan now.
    pub fn shown(&mut self) -> Vec<Request> {
        self.last_scan = Some(Instant::now());
        vec![Request::Scan]
    }

    pub fn update(&mut self, message: Message, state: &State) -> Vec<Request> {
        if !matches!(message, Message::Tick) {
            self.note = None;
        }
        match message {
            Message::Enable(on) => vec![Request::Enable(on)],
            Message::Adapter(path) => vec![Request::Adapter(path), Request::Scan],
            Message::Scan => self.shown(),
            Message::Disconnect => vec![Request::Disconnect],
            Message::Row(ssid) => {
                let Some(n) = state.networks.iter().find(|n| n.ssid == ssid) else {
                    return Vec::new();
                };
                if is_current(state, &ssid) {
                    return Vec::new();
                }
                if n.saved || !n.secured {
                    self.form = None;
                    return vec![Request::Connect {
                        ssid,
                        password: None,
                    }];
                }
                if self
                    .form
                    .as_ref()
                    .is_none_or(|f| f.hidden || f.ssid != ssid)
                {
                    self.form = Some(Form {
                        ssid,
                        kind: if n.enterprise {
                            Kind::Enterprise
                        } else {
                            Kind::Personal
                        },
                        ..Form::default()
                    });
                }
                Vec::new()
            }
            Message::Hidden => {
                self.form = Some(Form {
                    hidden: true,
                    kind: Kind::Personal,
                    ..Form::default()
                });
                Vec::new()
            }
            Message::Name(s) => self.edit(|f| f.ssid = s),
            Message::Kind(k) => self.edit(|f| f.kind = k),
            Message::Password(s) => self.edit(|f| f.password = s),
            Message::Show(on) => self.edit(|f| f.show = on),
            Message::Method(m) => self.edit(|f| f.method = m),
            Message::Identity(s) => self.edit(|f| f.identity = s),
            Message::CaCert(s) => self.edit(|f| f.ca_cert = s),
            Message::Connect => {
                let Some(form) = &self.form else {
                    return Vec::new();
                };
                match form.join() {
                    Ok(join) => {
                        self.form = None;
                        vec![Request::Join(join)]
                    }
                    Err(why) => {
                        self.note = Some(why);
                        Vec::new()
                    }
                }
            }
            Message::Cancel => {
                self.form = None;
                self.forget = None;
                Vec::new()
            }
            Message::Search(s) => {
                self.search = s;
                Vec::new()
            }
            Message::Autoconnect(path, on) => vec![Request::Autoconnect(path, on)],
            Message::Priority(path, typed) => {
                self.priorities.retain(|(p, _)| *p != path);
                self.priorities.push((path, typed));
                Vec::new()
            }
            Message::PriorityDone(path) => {
                let Some(i) = self.priorities.iter().position(|(p, _)| *p == path) else {
                    return Vec::new();
                };
                let (_, typed) = self.priorities.remove(i);
                match typed.trim().parse::<i32>() {
                    Ok(p) => vec![Request::Priority(path, p)],
                    Err(_) => {
                        self.note = Some("The priority is a whole number, such as 10 or -5.");
                        Vec::new()
                    }
                }
            }
            Message::Metered(path, m) => vec![Request::SetMetered(path, m)],
            Message::Forget(path) => {
                self.forget = Some(path);
                Vec::new()
            }
            Message::ForgetSure => match self.forget.take() {
                Some(path) => vec![Request::Forget(path)],
                None => Vec::new(),
            },
            Message::Tick => match self.last_scan {
                Some(t) if t.elapsed() < SCAN_EVERY => Vec::new(),
                _ if state.enabled => self.shown(),
                _ => Vec::new(),
            },
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut Form)) -> Vec<Request> {
        if let Some(form) = &mut self.form {
            f(form);
        }
        Vec::new()
    }

    pub fn view<'a>(&'a self, state: &'a State) -> Element<'a, Message> {
        let mut col = column![
            row![
                heading("Wi-Fi"),
                container(
                    toggler(state.enabled)
                        .on_toggle_maybe(state.available.then_some(Message::Enable))
                )
                .width(Length::Fill)
                .align_x(Alignment::End),
            ]
            .align_y(Alignment::Center)
        ]
        .spacing(14);
        if !state.service {
            return col
                .push(text("NetworkManager is not running.").size(LABEL))
                .push(
                    text("The Wi-Fi page needs NetworkManager; start it with `systemctl start NetworkManager`.")
                        .size(NOTE)
                        .style(text::secondary),
                )
                .into();
        }
        if !state.available {
            return col.push(text("No Wi-Fi adapter").size(LABEL)).into();
        }
        if state.adapters.len() > 1 {
            let names: Vec<String> = state.adapters.iter().map(|a| a.name.clone()).collect();
            let current = state
                .adapters
                .iter()
                .find(|a| a.path == state.adapter)
                .map(|a| a.name.clone());
            let adapters = state.adapters.clone();
            col = col.push(
                row![
                    text("Adapter").size(LABEL).width(Length::Fill),
                    pick_list(names, current, move |n| {
                        Message::Adapter(
                            adapters
                                .iter()
                                .find(|a| a.name == n)
                                .map(|a| a.path.clone())
                                .unwrap_or_default(),
                        )
                    })
                    .width(160),
                ]
                .align_y(Alignment::Center),
            );
        }
        if let Some(e) = &state.error {
            col = col.push(warning(e.clone()));
        }
        if let Some(n) = self.note {
            col = col.push(warning(n.to_owned()));
        }
        if !state.enabled {
            return col
                .push(text("Wi-Fi is off").size(LABEL))
                .push(button(text("Turn on").size(NOTE)).on_press(Message::Enable(true)))
                .into();
        }
        col = col.push(current_view(state));
        col = col.push(
            row![
                text("Networks")
                    .size(LABEL)
                    .style(text::secondary)
                    .width(Length::Fill),
                button(text("Hidden network…").size(NOTE))
                    .style(button::text)
                    .on_press(Message::Hidden),
                button(text("Scan").size(NOTE))
                    .style(button::secondary)
                    .on_press(Message::Scan),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        if let Some(f) = self.form.as_ref().filter(|f| f.hidden) {
            col = col.push(form_view(f));
        }
        let list = sorted(state);
        if list.is_empty() {
            col = col.push(text("No networks found").size(NOTE).style(text::secondary));
        }
        let mut networks = Column::new().spacing(2);
        for n in list {
            networks = networks.push(self.network_row(state, n));
            if let Some(f) = self.form.as_ref().filter(|f| !f.hidden && f.ssid == n.ssid) {
                networks = networks.push(form_view(f));
            }
        }
        col = col.push(networks);
        col.push(self.saved_view(state)).into()
    }

    fn network_row<'a>(&self, state: &State, n: &'a Network) -> Element<'a, Message> {
        let status = if state.connecting.as_deref() == Some(n.ssid.as_str()) {
            "Connecting…".to_owned()
        } else if is_current(state, &n.ssid) {
            link_text(state).to_owned()
        } else if let Some((ssid, why)) = &state.failure
            && *ssid == n.ssid
        {
            why.message().to_owned()
        } else if n.saved {
            "Saved".to_owned()
        } else {
            String::new()
        };
        let failed =
            state.failure.as_ref().is_some_and(|(s, _)| *s == n.ssid) && state.connecting.is_none();
        let lock = if n.enterprise {
            "🔒 Enterprise"
        } else if n.secured {
            "🔒"
        } else {
            ""
        };
        button(
            row![
                text(bars_text(n.strength)).size(LABEL).width(48),
                text(n.ssid.clone()).size(LABEL).width(Length::Fill),
                text(lock).size(NOTE).width(96),
                text(band(n.frequency).unwrap_or("")).size(NOTE).width(60),
                text(status)
                    .size(NOTE)
                    .style(if failed {
                        text::danger
                    } else {
                        text::secondary
                    })
                    .width(150),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .style(button::text)
        .width(Length::Fill)
        .on_press(Message::Row(n.ssid.clone()))
        .into()
    }

    fn saved_view<'a>(&'a self, state: &'a State) -> Element<'a, Message> {
        let mut col = column![text("Saved networks").size(LABEL).style(text::secondary)].spacing(6);
        if state.saved.is_empty() {
            return col
                .push(text("No saved networks").size(NOTE).style(text::secondary))
                .into();
        }
        if state.saved.len() > SEARCH_FROM {
            col = col.push(
                text_input("Search saved networks", &self.search)
                    .on_input(Message::Search)
                    .size(NOTE),
            );
        }
        let q = self.search.trim().to_lowercase();
        for s in state.saved.iter().filter(|s| {
            q.is_empty() || s.id.to_lowercase().contains(&q) || s.ssid.to_lowercase().contains(&q)
        }) {
            col = col.push(self.saved_row(s));
        }
        col.into()
    }

    fn saved_row<'a>(&'a self, s: &'a Saved) -> Element<'a, Message> {
        if self.forget.as_deref() == Some(s.path.as_str()) {
            return container(
                row![
                    text(format!("Forget {}? Its password is removed too.", s.id))
                        .size(NOTE)
                        .width(Length::Fill),
                    button(text("Forget").size(NOTE))
                        .style(button::danger)
                        .on_press(Message::ForgetSure),
                    button(text("Cancel").size(NOTE))
                        .style(button::secondary)
                        .on_press(Message::Cancel),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(6)
            .style(container::rounded_box)
            .into();
        }
        let priority = self
            .priorities
            .iter()
            .find(|(p, _)| *p == s.path)
            .map_or_else(|| s.priority.to_string(), |(_, t)| t.clone());
        let path = s.path.clone();
        let path2 = s.path.clone();
        let path3 = s.path.clone();
        row![
            column![
                text(s.id.clone()).size(LABEL),
                text(last_used(s.timestamp))
                    .size(NOTE)
                    .style(text::secondary),
            ]
            .width(Length::Fill),
            column![
                text("Connect automatically").size(NOTE),
                toggler(s.autoconnect).on_toggle(move |on| Message::Autoconnect(path.clone(), on)),
            ]
            .spacing(2),
            column![
                text("Priority").size(NOTE),
                text_input("0", &priority)
                    .on_input(move |t| Message::Priority(path2.clone(), t))
                    .on_submit(Message::PriorityDone(s.path.clone()))
                    .size(NOTE)
                    .width(60),
            ]
            .spacing(2),
            column![
                text("Metered").size(NOTE),
                pick_list(Metered::ALL, Some(s.metered), move |m| {
                    Message::Metered(path3.clone(), m)
                })
                .text_size(NOTE)
                .width(110),
            ]
            .spacing(2),
            button(text("Forget").size(NOTE))
                .style(button::text)
                .on_press(Message::Forget(s.path.clone())),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    }
}

fn is_current(state: &State, ssid: &str) -> bool {
    state.link != Link::Disconnected && state.current.as_ref().is_some_and(|c| c.ssid == ssid)
}

fn current_view(state: &State) -> Element<'_, Message> {
    let Some(c) = state
        .current
        .as_ref()
        .filter(|_| state.link != Link::Disconnected)
    else {
        return text("Not connected")
            .size(LABEL)
            .style(text::secondary)
            .into();
    };
    let security = if c.enterprise {
        "WPA Enterprise"
    } else if c.secured {
        "WPA Personal"
    } else {
        "Open"
    };
    let mut details: Vec<String> = vec![bars_text(c.strength)];
    details.extend(band(c.frequency).map(str::to_owned));
    details.push(security.to_owned());
    details.extend(c.address.clone());
    if c.bitrate > 0 {
        details.push(format!("{} Mbit/s", c.bitrate / 1000));
    }
    container(
        row![
            column![
                text(c.ssid.clone()).size(LABEL),
                text(link_text(state)).size(NOTE),
                text(details.join(" · ")).size(NOTE).style(text::secondary),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(text("Disconnect").size(NOTE))
                .style(button::secondary)
                .on_press(Message::Disconnect),
        ]
        .align_y(Alignment::Center),
    )
    .padding(10)
    .style(container::rounded_box)
    .into()
}

/// The fields to join a network; in its row, or for a hidden one.
fn form_view(f: &Form) -> Element<'_, Message> {
    let mut col = Column::new().spacing(6);
    if f.hidden {
        col = col
            .push(text("Hidden network").size(LABEL))
            .push(
                text_input("Network name", &f.ssid)
                    .on_input(Message::Name)
                    .size(NOTE),
            )
            .push(
                row![
                    text("Security").size(NOTE).width(90),
                    pick_list(Kind::ALL, Some(f.kind), Message::Kind)
                        .text_size(NOTE)
                        .width(220),
                ]
                .align_y(Alignment::Center),
            );
    }
    if f.kind == Kind::Enterprise {
        col = col
            .push(
                row![
                    text("Method").size(NOTE).width(90),
                    pick_list(Eap::ALL, Some(f.method), Message::Method)
                        .text_size(NOTE)
                        .width(110),
                ]
                .align_y(Alignment::Center),
            )
            .push(
                text_input("User name", &f.identity)
                    .on_input(Message::Identity)
                    .size(NOTE),
            );
    }
    if f.kind != Kind::None {
        col = col.push(
            row![
                text_input("Password", &f.password)
                    .on_input(Message::Password)
                    .on_submit(Message::Connect)
                    .secure(!f.show)
                    .size(NOTE)
                    .width(Length::Fill),
                toggler(f.show)
                    .label("Show")
                    .text_size(NOTE)
                    .on_toggle(Message::Show),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    if f.kind == Kind::Enterprise {
        col = col.push(
            text_input(
                "CA certificate file (optional), such as /etc/ssl/certs/ca.pem",
                &f.ca_cert,
            )
            .on_input(Message::CaCert)
            .size(NOTE),
        );
    }
    col = col.push(
        row![
            button(text("Connect").size(NOTE)).on_press(Message::Connect),
            button(text("Cancel").size(NOTE))
                .style(button::secondary)
                .on_press(Message::Cancel),
        ]
        .spacing(8),
    );
    container(col)
        .padding(10)
        .style(container::rounded_box)
        .into()
}

/// "Last used 3 days ago" from seconds since 1970.
fn last_used(timestamp: u64) -> String {
    if timestamp == 0 {
        return "Never used".to_owned();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let ago = now.saturating_sub(timestamp);
    let (n, unit) = match ago {
        0..3_600 => return "Last used within the hour".to_owned(),
        3_600..86_400 => (ago / 3_600, "hour"),
        86_400..2_592_000 => (ago / 86_400, "day"),
        _ => (ago / 2_592_000, "month"),
    };
    format!("Last used {n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let net = |ssid: &str, secured, enterprise, saved| Network {
            ssid: ssid.into(),
            strength: 70,
            secured,
            enterprise,
            saved,
            frequency: 5180,
        };
        State {
            available: true,
            service: true,
            enabled: true,
            networks: vec![
                net("home", true, false, true),
                net("cafe", false, false, false),
                net("neighbour", true, false, false),
                net("corp", true, true, false),
            ],
            ..State::default()
        }
    }

    #[test]
    fn rows_connect_or_ask() {
        let s = state();
        let mut w = Wifi::default();
        assert_eq!(
            w.update(Message::Row("home".into()), &s),
            vec![Request::Connect {
                ssid: "home".into(),
                password: None
            }]
        );
        assert_eq!(
            w.update(Message::Row("cafe".into()), &s),
            vec![Request::Connect {
                ssid: "cafe".into(),
                password: None
            }]
        );
        // A secured network not saved: the password field.
        assert!(w.update(Message::Row("neighbour".into()), &s).is_empty());
        w.update(Message::Password("short".into()), &s);
        assert!(w.update(Message::Connect, &s).is_empty());
        assert!(w.note.is_some());
        w.update(Message::Password("long enough".into()), &s);
        assert_eq!(
            w.update(Message::Connect, &s),
            vec![Request::Join(Join {
                ssid: "neighbour".into(),
                hidden: false,
                security: Security::Personal("long enough".into()),
            })]
        );
        // Enterprise asks for the user name.
        w.update(Message::Row("corp".into()), &s);
        assert_eq!(w.form.as_ref().map(|f| f.kind), Some(Kind::Enterprise));
        w.update(Message::Password("pw".into()), &s);
        assert!(w.update(Message::Connect, &s).is_empty());
        w.update(Message::Identity("ann".into()), &s);
        let r = w.update(Message::Connect, &s);
        assert!(
            matches!(&r[..], [Request::Join(Join { security: Security::Enterprise { identity, .. }, .. })] if identity == "ann")
        );
    }

    #[test]
    fn hidden_networks() {
        let s = state();
        let mut w = Wifi::default();
        w.update(Message::Hidden, &s);
        assert!(w.update(Message::Connect, &s).is_empty(), "no name");
        w.update(Message::Name("attic".into()), &s);
        w.update(Message::Kind(Kind::None), &s);
        assert_eq!(
            w.update(Message::Connect, &s),
            vec![Request::Join(Join {
                ssid: "attic".into(),
                hidden: true,
                security: Security::Open,
            })]
        );
    }

    #[test]
    fn saved_networks_and_scans() {
        let s = state();
        let mut w = Wifi::default();
        w.update(Message::Priority("/c/1".into(), "x".into()), &s);
        assert!(
            w.update(Message::PriorityDone("/c/1".into()), &s)
                .is_empty()
        );
        w.update(Message::Priority("/c/1".into(), " 10".into()), &s);
        assert_eq!(
            w.update(Message::PriorityDone("/c/1".into()), &s),
            vec![Request::Priority("/c/1".into(), 10)]
        );
        assert!(w.update(Message::Forget("/c/1".into()), &s).is_empty());
        assert_eq!(
            w.update(Message::ForgetSure, &s),
            vec![Request::Forget("/c/1".into())]
        );
        // The first tick scans; the next ones wait 30 seconds.
        assert_eq!(w.update(Message::Tick, &s), vec![Request::Scan]);
        assert!(w.update(Message::Tick, &s).is_empty());
        assert_eq!(last_used(0), "Never used");
    }
}
