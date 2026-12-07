//! The sound quick panel (`spec/sound.md#quick-panel`): output and input
//! volume, mute, the default devices, the input level and the playing
//! apps. Without the Bluetooth row and *All settings…*, which come later.

use iced::widget::{Column, button, column, container, mouse_area, row, text};
use iced::{Background, Border, Element, Length};
use iced_audio::style::h_slider::{Appearance, RectAppearance, StyleSheet};
use iced_audio::virtual_slider::Config as SliderConfig;
use iced_audio::{Gesture, HSlider, Normal};
use ri3_core::theme::Theme;

use super::{Key, Metrics, color, height, label, row as panel_row, selected_row, separator};
use ri3_services::sound::{App, Device, Request, State, step_volume};

/// The panel lists at most this many apps.
pub const MAX_APPS: usize = 5;
/// Cells of the input level meter.
const METER_CELLS: usize = 16;

/// Whose volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Output,
    Input,
    App(u32),
}

/// Which default device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Output,
    Input,
}

/// A control the keyboard can select, in `Tab` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Volume(Target),
    Pick(Which),
}

#[derive(Clone, Debug)]
pub enum Msg {
    Gesture(Target, Gesture),
    Mute(Target),
    /// Opens or closes a device list.
    TogglePick(Which),
    Pick(Which, String),
    /// Scrolling over the panel but not over a slider.
    Scroll(f32),
    /// *Restart sound*, shown when there is no sound.
    Restart,
    /// *All settings…*: the Sound page of the settings window.
    AllSettings,
}

/// Where *Restart sound* is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Fix {
    #[default]
    Idle,
    /// The services restart, or have and the sound is not back yet.
    Running,
    /// They restarted, and there is still no sound.
    Done,
    /// The restart command failed, with its first error line.
    Failed(String),
}

/// The panel's own state; the sound itself is in [`State`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    /// The selected control, an index into [`controls`].
    pub focus: usize,
    /// The open device list.
    pub picking: Option<Which>,
    pub dragging: bool,
    /// The input level, 0 to 1.
    pub level: f32,
    pub fix: Fix,
}

/// What a key or click asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub requests: Vec<Request>,
    pub close: bool,
    /// Restart the sound services.
    pub restart: bool,
}

/// The apps the panel shows.
pub fn apps(state: &State) -> &[App] {
    &state.apps[..state.apps.len().min(MAX_APPS)]
}

/// The controls in `Tab` order.
pub fn controls(state: &State) -> Vec<Control> {
    let mut out = Vec::new();
    if state.output().is_some() {
        out.push(Control::Volume(Target::Output));
    }
    if !state.outputs.is_empty() {
        out.push(Control::Pick(Which::Output));
    }
    if state.input().is_some() {
        out.push(Control::Volume(Target::Input));
    }
    if !state.inputs.is_empty() {
        out.push(Control::Pick(Which::Input));
    }
    out.extend(
        apps(state)
            .iter()
            .map(|a| Control::Volume(Target::App(a.index))),
    );
    out
}

fn volume_of(state: &State, target: Target) -> Option<(u32, bool)> {
    match target {
        Target::Output => state.output().map(|d| (d.volume, d.muted)),
        Target::Input => state.input().map(|d| (d.volume, d.muted)),
        Target::App(i) => state
            .apps
            .iter()
            .find(|a| a.index == i)
            .map(|a| (a.volume, a.muted)),
    }
}

fn set_volume(state: &State, target: Target, volume: u32) -> Option<Request> {
    Some(match target {
        Target::Output => Request::OutputVolume(state.output()?.name.clone(), volume),
        Target::Input => Request::InputVolume(state.input()?.name.clone(), volume),
        Target::App(i) => Request::AppVolume(i, volume),
    })
}

fn toggle_mute(state: &State, target: Target) -> Option<Request> {
    let (_, muted) = volume_of(state, target)?;
    Some(match target {
        Target::Output => Request::OutputMute(state.output()?.name.clone(), !muted),
        Target::Input => Request::InputMute(state.input()?.name.clone(), !muted),
        Target::App(i) => Request::AppMute(i, !muted),
    })
}

fn step(state: &State, target: Target, step: u8, up: bool) -> Option<Request> {
    let (v, _) = volume_of(state, target)?;
    let new = step_volume(v, step, up);
    (new != v).then(|| set_volume(state, target, new)).flatten()
}

fn devices(state: &State, which: Which) -> (&[Device], &str) {
    match which {
        Which::Output => (&state.outputs, &state.default_output),
        Which::Input => (&state.inputs, &state.default_input),
    }
}

fn pick(which: Which, name: String) -> Request {
    match which {
        Which::Output => Request::DefaultOutput(name),
        Which::Input => Request::DefaultInput(name),
    }
}

/// The device before or after the default one, for the arrow keys.
fn next_device(state: &State, which: Which, forward: bool) -> Option<Request> {
    let (list, current) = devices(state, which);
    let Some(i) = list.iter().position(|d| d.name == current) else {
        // The default is none of the list: the arrows choose the first.
        return list.first().map(|d| pick(which, d.name.clone()));
    };
    if list.len() < 2 {
        return None;
    }
    let n = list.len();
    let j = if forward {
        (i + 1) % n
    } else {
        (i + n - 1) % n
    };
    Some(pick(which, list[j].name.clone()))
}

impl Panel {
    /// Stays open while a slider is dragged or the sound restarts.
    pub fn busy(&self) -> bool {
        self.dragging || self.fix == Fix::Running
    }

    /// Starts *Restart sound*, unless it runs already.
    fn restart(&mut self) -> Outcome {
        if self.fix == Fix::Running {
            return Outcome::default();
        }
        self.fix = Fix::Running;
        Outcome {
            restart: true,
            ..Outcome::default()
        }
    }

    pub fn update(&mut self, msg: Msg, state: &State, volume_step: u8) -> Outcome {
        let request = match msg {
            Msg::Restart => return self.restart(),
            Msg::AllSettings => return Outcome::default(),
            Msg::Gesture(_, Gesture::GestureStart) => {
                self.dragging = true;
                None
            }
            Msg::Gesture(_, Gesture::GestureEnd) => {
                self.dragging = false;
                None
            }
            Msg::Gesture(target, Gesture::Gesturing(n)) => {
                let v = (n.as_f32() * 100.0).round() as u32;
                volume_of(state, target)
                    .filter(|&(old, _)| old != v)
                    .and_then(|_| set_volume(state, target, v))
            }
            Msg::Mute(target) => toggle_mute(state, target),
            Msg::TogglePick(which) => {
                self.picking = (self.picking != Some(which)).then_some(which);
                None
            }
            Msg::Pick(which, name) => {
                self.picking = None;
                Some(pick(which, name))
            }
            Msg::Scroll(y) if y != 0.0 => step(state, Target::Output, volume_step, y > 0.0),
            Msg::Scroll(_) => None,
        };
        Outcome {
            requests: request.into_iter().collect(),
            ..Outcome::default()
        }
    }

    pub fn key(&mut self, key: &Key, state: &State, volume_step: u8) -> Outcome {
        if state.problem().is_some() {
            return match key {
                Key::Enter => self.restart(),
                _ => Outcome {
                    close: *key == Key::Escape,
                    ..Outcome::default()
                },
            };
        }
        let controls = controls(state);
        if controls.is_empty() {
            return Outcome {
                close: *key == Key::Escape,
                ..Outcome::default()
            };
        }
        self.focus = self.focus.min(controls.len() - 1);
        let selected = controls[self.focus];
        let request = match (key, selected) {
            (Key::Escape, _) if self.picking.is_some() => {
                self.picking = None;
                None
            }
            (Key::Escape, _) => {
                return Outcome {
                    close: true,
                    ..Outcome::default()
                };
            }
            (Key::Tab { back }, _) => {
                let n = controls.len();
                self.focus = if *back {
                    (self.focus + n - 1) % n
                } else {
                    (self.focus + 1) % n
                };
                None
            }
            (Key::Up | Key::Right, Control::Volume(t)) => step(state, t, volume_step, true),
            (Key::Down | Key::Left, Control::Volume(t)) => step(state, t, volume_step, false),
            (Key::Up | Key::Left, Control::Pick(w)) => next_device(state, w, false),
            (Key::Down | Key::Right, Control::Pick(w)) => next_device(state, w, true),
            (Key::Enter, Control::Pick(w)) => {
                self.picking = (self.picking != Some(w)).then_some(w);
                None
            }
            (Key::Text(t), Control::Volume(target)) if t == "m" => toggle_mute(state, target),
            (Key::Text(t), Control::Pick(Which::Output)) if t == "m" => {
                toggle_mute(state, Target::Output)
            }
            (Key::Text(t), Control::Pick(Which::Input)) if t == "m" => {
                toggle_mute(state, Target::Input)
            }
            _ => None,
        };
        Outcome {
            requests: request.into_iter().collect(),
            ..Outcome::default()
        }
    }

    /// The panel's height for this state.
    pub fn height(&self, state: &State, theme: &Theme, m: &Metrics, step: u8) -> u32 {
        let (_, rows, seps) = self.content(state, theme, m, step);
        height(rows, seps, m)
    }

    pub fn view<'a>(
        &self,
        state: &'a State,
        theme: &Theme,
        m: &Metrics,
        step: u8,
    ) -> Element<'a, Msg> {
        let (items, _, _) = self.content(state, theme, m, step);
        let content = Column::with_children(items).width(Length::Fill);
        mouse_area(content)
            .on_scroll(|delta| {
                Msg::Scroll(match delta {
                    iced::mouse::ScrollDelta::Lines { y, .. }
                    | iced::mouse::ScrollDelta::Pixels { y, .. } => y,
                })
            })
            .into()
    }

    /// The rows of the panel, and how many rows and separators they are.
    fn content<'a>(
        &self,
        state: &'a State,
        theme: &Theme,
        m: &Metrics,
        step: u8,
    ) -> (Vec<Element<'a, Msg>>, usize, usize) {
        let mut items: Vec<Element<'a, Msg>> = Vec::new();
        let (mut rows, mut seps) = (0, 0);
        let mut push_row = |items: &mut Vec<Element<'a, Msg>>, e: Element<'a, Msg>| {
            items.push(e);
            rows += 1;
        };
        if let Some(problem) = state.problem() {
            push_row(
                &mut items,
                panel_row(m, label(m, problem, theme.text_muted)),
            );
            let (notes, button) = match &self.fix {
                Fix::Idle => (vec![], Some("Restart sound")),
                Fix::Running => (vec![("Restarting sound…", theme.text)], None),
                Fix::Done => (
                    vec![("Still no sound after a restart", theme.warning)],
                    Some("Try again"),
                ),
                Fix::Failed(e) => (
                    vec![
                        ("Restart failed", theme.urgent),
                        (e.as_str(), theme.text_muted),
                    ],
                    Some("Try again"),
                ),
            };
            for (note, c) in notes {
                push_row(&mut items, panel_row(m, label(m, note.to_owned(), c)));
            }
            if let Some(b) = button {
                let l = label(m, format!("↻ {b}"), theme.accent);
                push_row(
                    &mut items,
                    selected_row(m, theme, true, flat(theme, l, Msg::Restart)),
                );
            }
            return (items, rows, seps);
        }
        let controls = controls(state);
        let focus = controls.get(self.focus.min(controls.len().saturating_sub(1)));
        let is = |c: Control| focus == Some(&c);
        for which in [Which::Output, Which::Input] {
            let (title, target, missing) = match which {
                Which::Output => ("Output", Target::Output, "No output device"),
                Which::Input => ("Input", Target::Input, "No microphone"),
            };
            if which == Which::Input {
                items.push(separator(theme));
                seps += 1;
            }
            push_row(&mut items, panel_row(m, label(m, title, theme.text_muted)));
            let (list, current) = devices(state, which);
            let device = list.iter().find(|d| d.name == current);
            if list.is_empty() {
                push_row(
                    &mut items,
                    panel_row(m, label(m, missing, theme.text_muted)),
                );
                continue;
            }
            if let Some(device) = device {
                let icon = match which {
                    Which::Output => "VOL",
                    Which::Input => "MIC",
                };
                push_row(
                    &mut items,
                    slider_row(
                        m,
                        theme,
                        is(Control::Volume(target)),
                        icon,
                        target,
                        device.volume,
                        device.muted,
                        step,
                    ),
                );
                if which == Which::Input {
                    push_row(&mut items, panel_row(m, meter(m, theme, self.level)));
                }
            }
            let open = self.picking == Some(which);
            let arrow = if open { "▴" } else { "▾" };
            // The default may be none of the list, such as an output's
            // monitor as the input: then the list is offered.
            let name = device.map_or(
                match which {
                    Which::Output => "Choose an output",
                    Which::Input => "Choose a microphone",
                },
                |d| d.description.as_str(),
            );
            let pick_label = label(m, format!("{arrow} {name}"), theme.text);
            push_row(
                &mut items,
                selected_row(
                    m,
                    theme,
                    is(Control::Pick(which)),
                    flat(theme, pick_label, Msg::TogglePick(which)),
                ),
            );
            if open {
                for d in list {
                    let c = if d.name == current {
                        theme.accent
                    } else {
                        theme.text
                    };
                    let l = label(m, format!("   {}", d.description), c);
                    push_row(
                        &mut items,
                        panel_row(m, flat(theme, l, Msg::Pick(which, d.name.clone()))),
                    );
                }
            }
        }
        let apps = apps(state);
        if !apps.is_empty() {
            items.push(separator(theme));
            seps += 1;
            for a in apps {
                let target = Target::App(a.index);
                push_row(
                    &mut items,
                    app_row(m, theme, is(Control::Volume(target)), a, step),
                );
            }
        }
        items.push(separator(theme));
        seps += 1;
        push_row(
            &mut items,
            panel_row(
                m,
                flat(
                    theme,
                    label(m, "All settings…", theme.accent),
                    Msg::AllSettings,
                ),
            ),
        );
        (items, rows, seps)
    }
}

/// A text button with no frame.
fn flat<'a>(theme: &Theme, content: text::Text<'a>, msg: Msg) -> Element<'a, Msg> {
    let hover = color(theme.surface);
    button(content)
        .padding([2, 0])
        .width(Length::Fill)
        .on_press(msg)
        .style(move |_, status| button::Style {
            background: matches!(status, button::Status::Hovered)
                .then_some(Background::Color(hover)),
            border: Border::default().rounded(4),
            ..button::Style::default()
        })
        .into()
}

/// The mute button: the icon text, in `accent` when on and `text-muted`
/// with a strike when muted.
fn mute_button<'a>(
    m: &Metrics,
    theme: &Theme,
    icon: &'a str,
    muted: bool,
    target: Target,
) -> Element<'a, Msg> {
    let (fg, shown) = if muted {
        (theme.text_muted, format!("{icon}×"))
    } else {
        (theme.accent, icon.to_owned())
    };
    let hover = color(theme.surface);
    button(label(m, shown, fg))
        .padding([2, 4])
        .width(Length::Fixed(m.size * 3.2))
        .on_press(Msg::Mute(target))
        .style(move |_, status| button::Style {
            background: matches!(status, button::Status::Hovered)
                .then_some(Background::Color(hover)),
            border: Border::default().rounded(4),
            ..button::Style::default()
        })
        .into()
}

fn slider<'a>(
    theme: &Theme,
    target: Target,
    volume: u32,
    muted: bool,
    step: u8,
) -> Element<'a, Msg> {
    let normal = Normal::from(volume.min(100) as f32 / 100.0);
    let config = SliderConfig {
        wheel_scalar: f32::from(step) / 100.0,
        ..SliderConfig::default()
    };
    HSlider::new(normal)
        .on_gesture(move |g| Msg::Gesture(target, g))
        .config(&config)
        .height(Length::Fixed(10.0))
        .style(Slider::new(theme, muted))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn slider_row<'a>(
    m: &Metrics,
    theme: &Theme,
    selected: bool,
    icon: &'a str,
    target: Target,
    volume: u32,
    muted: bool,
    step: u8,
) -> Element<'a, Msg> {
    let percent = label(m, format!("{volume}%"), theme.text)
        .width(Length::Fixed(m.size * 3.0))
        .align_x(iced::alignment::Horizontal::Right);
    selected_row(
        m,
        theme,
        selected,
        row![
            mute_button(m, theme, icon, muted, target),
            container(slider(theme, target, volume, muted, step))
                .width(Length::Fill)
                .center_y(Length::Fill),
            percent,
        ]
        .spacing(6)
        .align_y(iced::alignment::Vertical::Center),
    )
}

fn app_row<'a>(
    m: &Metrics,
    theme: &Theme,
    selected: bool,
    app: &'a App,
    step: u8,
) -> Element<'a, Msg> {
    let target = Target::App(app.index);
    let name = label(m, app.name.as_str(), theme.text).width(Length::Fixed(110.0));
    selected_row(
        m,
        theme,
        selected,
        row![
            name,
            container(slider(theme, target, app.volume, app.muted, step))
                .width(Length::Fill)
                .center_y(Length::Fill),
            mute_button(m, theme, "VOL", app.muted, target),
        ]
        .spacing(6)
        .align_y(iced::alignment::Vertical::Center),
    )
}

/// The cells of the level meter that are lit for `level`.
pub fn lit_cells(level: f32) -> usize {
    // Square root: quiet sound still shows.
    ((level.clamp(0.0, 1.0).sqrt() * METER_CELLS as f32).round() as usize).min(METER_CELLS)
}

fn meter<'a>(m: &Metrics, theme: &Theme, level: f32) -> Element<'a, Msg> {
    let lit = lit_cells(level);
    let cells = (0..METER_CELLS).map(|i| {
        let c = if i < lit {
            theme.success
        } else {
            theme.surface
        };
        let c = color(c);
        container(iced::widget::Space::new())
            .width(Length::Fixed(10.0))
            .height(Length::Fixed(8.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(c)),
                border: Border::default().rounded(1),
                ..container::Style::default()
            })
            .into()
    });
    let indent = iced::widget::Space::new().width(Length::Fixed(m.size * 3.2 + 6.0));
    column![row![
        indent,
        iced::widget::Row::with_children(cells).spacing(3)
    ]]
    .into()
}

/// The sliders' look: `accent` filled, `surface` empty; `text-muted`
/// when muted.
pub struct Slider {
    filled: iced::Color,
    back: iced::Color,
    handle: iced::Color,
}

impl Slider {
    fn new(theme: &Theme, muted: bool) -> Self {
        let fill = if muted {
            theme.text_muted
        } else {
            theme.accent
        };
        Self {
            filled: color(fill),
            back: color(theme.surface),
            handle: color(theme.text),
        }
    }

    fn appearance(&self) -> Appearance {
        Appearance::Rect(RectAppearance {
            back_color: self.back,
            back_border_width: 0.0,
            back_border_radius: 3.0,
            back_border_color: self.back,
            filled_color: self.filled,
            handle_color: self.handle,
            handle_width: 4,
            handle_filled_gap: 1.0,
        })
    }
}

impl StyleSheet for Slider {
    type Style = iced::Theme;

    fn idle(&self, _: &Self::Style) -> Appearance {
        self.appearance()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let dev = |name: &str, volume| Device {
            name: name.into(),
            description: name.to_uppercase(),
            volume,
            muted: false,
            ..Device::default()
        };
        State {
            connected: true,
            outputs: vec![dev("speakers", 60), dev("hdmi", 30)],
            inputs: vec![dev("mic", 45)],
            default_output: "speakers".into(),
            default_input: "mic".into(),
            apps: (1..=7)
                .map(|i| App {
                    index: i,
                    name: format!("app{i}"),
                    volume: 100,
                    muted: false,
                    ..App::default()
                })
                .collect(),
            ..State::default()
        }
    }

    #[test]
    fn controls_in_tab_order_with_five_apps() {
        let c = controls(&state());
        assert_eq!(c.len(), 4 + MAX_APPS);
        assert_eq!(c[0], Control::Volume(Target::Output));
        assert_eq!(c[3], Control::Pick(Which::Input));
        assert_eq!(c[4], Control::Volume(Target::App(1)));
        assert!(controls(&State::default()).is_empty());
        // A default input that is not a microphone (an output's monitor):
        // only the pick, to choose one.
        let mut s = state();
        s.default_input = "speakers.monitor".into();
        let c = controls(&s);
        assert!(!c.contains(&Control::Volume(Target::Input)));
        assert!(c.contains(&Control::Pick(Which::Input)));
    }

    #[test]
    fn keys_move_change_mute_and_close() {
        let s = state();
        let mut p = Panel::default();
        let k = |p: &mut Panel, key: Key| p.key(&key, &s, 5);
        assert_eq!(
            k(&mut p, Key::Up).requests,
            [Request::OutputVolume("speakers".into(), 65)]
        );
        assert_eq!(
            k(&mut p, Key::Text("m".into())).requests,
            [Request::OutputMute("speakers".into(), true)]
        );
        k(&mut p, Key::Tab { back: false });
        assert_eq!(
            k(&mut p, Key::Down).requests,
            [Request::DefaultOutput("hdmi".into())]
        );
        k(&mut p, Key::Enter);
        assert_eq!(p.picking, Some(Which::Output));
        // Escape closes the list first, then the panel.
        assert!(!k(&mut p, Key::Escape).close);
        assert!(k(&mut p, Key::Escape).close);
        // Back from the first control wraps to the last app.
        let mut p = Panel::default();
        k(&mut p, Key::Tab { back: true });
        assert_eq!(k(&mut p, Key::Left).requests, [Request::AppVolume(5, 95)]);
    }

    #[test]
    fn dragging_keeps_it_busy_and_sets_the_volume() {
        let s = state();
        let mut p = Panel::default();
        p.update(Msg::Gesture(Target::Input, Gesture::GestureStart), &s, 5);
        assert!(p.busy());
        assert_eq!(
            p.update(
                Msg::Gesture(Target::Input, Gesture::Gesturing(Normal::from(0.5))),
                &s,
                5
            )
            .requests,
            [Request::InputVolume("mic".into(), 50)]
        );
        p.update(Msg::Gesture(Target::Input, Gesture::GestureEnd), &s, 5);
        assert!(!p.busy());
        assert_eq!(
            p.update(Msg::Scroll(-1.0), &s, 5).requests,
            [Request::OutputVolume("speakers".into(), 55)]
        );
        assert_eq!(
            p.update(Msg::Pick(Which::Output, "hdmi".into()), &s, 5)
                .requests,
            [Request::DefaultOutput("hdmi".into())]
        );
    }

    #[test]
    fn restart_when_there_is_no_sound() {
        let mut s = state();
        s.outputs.clear();
        let mut p = Panel::default();
        // The button or Enter starts it once; it keeps the panel open.
        assert!(p.update(Msg::Restart, &s, 5).restart);
        assert!(p.busy());
        assert!(!p.key(&Key::Enter, &s, 5).restart);
        p.fix = Fix::Done;
        assert!(p.key(&Key::Enter, &s, 5).restart);
        assert!(p.key(&Key::Escape, &s, 5).close);
        // With sound, Enter is for the controls.
        let mut p = Panel::default();
        assert!(!p.key(&Key::Enter, &state(), 5).restart);
    }

    #[test]
    fn meter_cells() {
        assert_eq!(lit_cells(0.0), 0);
        assert_eq!(lit_cells(1.0), METER_CELLS);
        assert_eq!(lit_cells(0.25), METER_CELLS / 2);
        assert_eq!(lit_cells(7.0), METER_CELLS);
    }
}
