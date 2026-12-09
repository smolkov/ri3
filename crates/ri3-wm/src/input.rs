//! Keyboard and pointer input.

use ri3_core::command::Command;
use ri3_core::keys::{Key, Modifiers};
use ri3_core::tree::WindowId;
use smithay::backend::input::{
    AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
    KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
};
use smithay::desktop::WindowSurfaceType;
use smithay::input::keyboard::{FilterResult, KeysymHandle, ModifiersState, xkb};
use smithay::input::pointer::{AxisFrame, ButtonEvent, MotionEvent};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, SERIAL_COUNTER};
use tracing::warn;

use crate::layers::{ABOVE_WINDOWS, BELOW_WINDOWS};
use crate::state::Ri3;

/// What the keyboard filter decided.
enum KeyAction {
    Run(Vec<Command>),
    /// Swallow the key: the release of a key whose press ran a binding.
    Swallow,
    /// `Escape` or `Enter` while a screenshot is selected.
    CancelScreenshot,
    TakeScreenshot,
    /// Ctrl+Alt+F1…F12: switch to another virtual terminal.
    SwitchVt(i32),
}

/// Keysyms `XF86Switch_VT_1` to `XF86Switch_VT_12`.
const SWITCH_VT: std::ops::RangeInclusive<u32> = 0x1008_FE01..=0x1008_FE0C;

impl Ri3 {
    pub fn handle_input<I: InputBackend>(&mut self, event: InputEvent<I>) {
        let user = matches!(
            event,
            InputEvent::Keyboard { .. }
                | InputEvent::PointerMotion { .. }
                | InputEvent::PointerMotionAbsolute { .. }
                | InputEvent::PointerButton { .. }
                | InputEvent::PointerAxis { .. }
                | InputEvent::TouchDown { .. }
        );
        if user && let Some(name) = device_name(&event) {
            self.input_used(&name);
        }
        // Input that only wakes the screens goes nowhere else.
        if user && self.idle_input() {
            return;
        }
        match event {
            InputEvent::Keyboard { event } => self.on_key::<I>(&event),
            InputEvent::PointerMotionAbsolute { event } => {
                let Some(output) = self.space.outputs().next().cloned() else {
                    return;
                };
                let geo = self.space.output_geometry(&output).unwrap_or_default();
                let pos = event.position_transformed(geo.size) + geo.loc.to_f64();
                self.pointer_motion(pos, event.time_msec());
            }
            InputEvent::PointerMotion { event } => {
                let pointer = self.seat.get_pointer().expect("seat has a pointer");
                let pos = self.clamp_to_outputs(pointer.current_location() + event.delta());
                self.pointer_motion(pos, event.time_msec());
            }
            InputEvent::PointerButton { event } => self.on_button::<I>(&event),
            InputEvent::PointerAxis { event } => self.on_axis::<I>(&event),
            _ => {}
        }
    }

    fn on_key<I: InputBackend>(&mut self, event: &I::KeyboardKeyEvent) {
        let serial = SERIAL_COUNTER.next_serial();
        let time = Event::time_msec(event);
        let code = event.key_code();
        let state = event.state();
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let action = keyboard.input(self, code, state, serial, time, |ri3, mods, handle| {
            ri3.filter_key(code, state, mods, &handle)
        });
        match action {
            Some(KeyAction::Run(commands)) => {
                if let Err(e) = self.run_commands(&commands) {
                    warn!("{e}");
                }
            }
            Some(KeyAction::CancelScreenshot) => self.cancel_screenshot(),
            Some(KeyAction::TakeScreenshot) => self.select_output(),
            Some(KeyAction::SwitchVt(vt)) => self.backend.change_vt(vt),
            Some(KeyAction::Swallow) | None => {}
        }
    }

    /// Decides whether a key runs a binding or goes to the focused client.
    fn filter_key(
        &mut self,
        code: smithay::input::keyboard::Keycode,
        state: KeyState,
        mods: &ModifiersState,
        handle: &KeysymHandle<'_>,
    ) -> FilterResult<KeyAction> {
        if state == KeyState::Released {
            if let Some(commands) = self.pending_release.remove(&code) {
                self.suppressed_keys.remove(&code);
                return FilterResult::Intercept(KeyAction::Run(commands));
            }
            if self.suppressed_keys.remove(&code) {
                return FilterResult::Intercept(KeyAction::Swallow);
            }
            return FilterResult::Forward;
        }

        if let Some(&sym) = handle.modified_syms().first()
            && SWITCH_VT.contains(&sym.raw())
        {
            self.suppressed_keys.insert(code);
            let vt = sym.raw() - SWITCH_VT.start() + 1;
            return FilterResult::Intercept(KeyAction::SwitchVt(i32::try_from(vt).unwrap_or(1)));
        }

        if self.screenshots.is_selecting() {
            // No bindings, and nothing for the windows.
            self.suppressed_keys.insert(code);
            let name = handle
                .modified_syms()
                .first()
                .map(|&s| xkb::keysym_get_name(s));
            return FilterResult::Intercept(match name.as_deref() {
                Some("Escape") => KeyAction::CancelScreenshot,
                Some("Return" | "KP_Enter") => KeyAction::TakeScreenshot,
                _ => KeyAction::Swallow,
            });
        }
        if self.lock.is_locked() {
            // Locked: no bindings; the keys go to the lock screen.
            return FilterResult::Forward;
        }
        let pressed = modifiers(mods);
        if self.recording_keys {
            return self.record_key(code, pressed, handle);
        }
        let digit = match code.raw() {
            // XKB keycodes of the number row: 1 is 10, …, 9 is 18, 0 is 19.
            c @ 10..=18 => Some((c - 9) as u8),
            19 => Some(0),
            _ => None,
        };
        let sym = handle
            .raw_latin_sym_or_raw_current_sym()
            .map(|s| xkb::keysym_get_name(s).to_ascii_lowercase());
        let found = self.config.bindings(&self.mode).iter().find(|b| {
            b.combo.mods == pressed
                && match &b.combo.key {
                    Key::Digit(d) => digit == Some(*d),
                    Key::Sym(s) => sym.as_deref() == Some(s.as_str()),
                }
        });
        match found {
            Some(b) if b.combo.release => {
                self.pending_release.insert(code, b.commands.clone());
                self.suppressed_keys.insert(code);
                FilterResult::Intercept(KeyAction::Swallow)
            }
            Some(b) => {
                self.suppressed_keys.insert(code);
                FilterResult::Intercept(KeyAction::Run(b.commands.clone()))
            }
            None => FilterResult::Forward,
        }
    }

    pub fn pointer_motion(&mut self, pos: Point<f64, Logical>, time: u32) {
        if self.screenshots.is_selecting() {
            self.select_motion(pos, time);
            return;
        }
        let focus = self.surface_under(pos);
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        pointer.motion(
            self,
            focus,
            &MotionEvent {
                location: pos,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
        // From a TTY, ri3 draws the cursor itself.
        self.backend.request_redraw();
    }

    /// The nearest point to `pos` that is on an output.
    fn clamp_to_outputs(&self, pos: Point<f64, Logical>) -> Point<f64, Logical> {
        let mut best: Option<(f64, Point<f64, Logical>)> = None;
        for output in self.space.outputs() {
            let Some(geo) = self.space.output_geometry(output) else {
                continue;
            };
            let geo = geo.to_f64();
            let x = pos.x.clamp(geo.loc.x, geo.loc.x + geo.size.w - 1.0);
            let y = pos.y.clamp(geo.loc.y, geo.loc.y + geo.size.h - 1.0);
            let d = (x - pos.x).powi(2) + (y - pos.y).powi(2);
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, (x, y).into()));
            }
        }
        best.map_or(pos, |(_, p)| p)
    }

    /// The surface under the pointer: layers above windows, windows,
    /// then layers below.
    fn surface_under(&self, pos: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.lock.is_locked() {
            return self.lock_surface_under(pos);
        }
        if let Some(found) = self.override_surface_under(pos) {
            return Some(found);
        }
        if let Some((s, p, _)) = self.layer_surface_under(pos, &ABOVE_WINDOWS) {
            return Some((s, p));
        }
        let in_window = self.space.element_under(pos).and_then(|(window, loc)| {
            window
                .surface_under(pos - loc.to_f64(), WindowSurfaceType::ALL)
                .map(|(s, p)| (s, (p + loc).to_f64()))
        });
        in_window.or_else(|| {
            self.layer_surface_under(pos, &BELOW_WINDOWS)
                .map(|(s, p, _)| (s, p))
        })
    }

    /// The window whose frame (title bar and border included) is under
    /// the pointer, the topmost one first.
    fn frame_under(&self, pos: Point<f64, Logical>) -> Option<WindowId> {
        let (x, y) = (pos.x.floor() as i32, pos.y.floor() as i32);
        self.tree.layout_all().into_iter().find_map(|(_, layout)| {
            layout
                .frames
                .iter()
                .rev()
                .find(|f| {
                    let r = f.rect;
                    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
                })
                .map(|f| f.window)
        })
    }

    fn on_button<I: InputBackend>(&mut self, event: &I::PointerButtonEvent) {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let state = event.state();
        if self.select_button(event.button_code(), state) {
            return;
        }
        if state == ButtonState::Pressed && self.lock.is_locked() {
            // The keyboard follows the click to that output's lock screen.
            let pos = pointer.current_location();
            let name = self.space.output_under(pos).next().map(|o| o.name());
            if let Some(output) = name.and_then(|n| self.tree.output_by_name(&n)) {
                self.tree.focus_output(output);
                self.relayout();
            }
        } else if state == ButtonState::Pressed && !pointer.is_grabbed() {
            // Click to focus.
            let pos = pointer.current_location();
            if let Some((_, _, layer)) = self.layer_surface_under(pos, &ABOVE_WINDOWS) {
                self.click_layer(&layer);
            } else if let Some(id) = self.frame_under(pos).or_else(|| {
                self.space
                    .element_under(pos)
                    .and_then(|(w, _)| Self::window_id_of(w))
            }) {
                if self.tree.keyboard_focus() != Some(id) || self.layer_focus.is_some() {
                    self.layer_focus = None;
                    let _ = self.tree.focus_window(id);
                    self.relayout();
                }
            } else if let Some((_, _, layer)) = self.layer_surface_under(pos, &BELOW_WINDOWS) {
                self.click_layer(&layer);
            } else {
                // The empty desktop: a click outside any panel.
                self.layer_focus = None;
                let name = self.space.output_under(pos).next().map(|o| o.name());
                if let Some(output) = name.and_then(|n| self.tree.output_by_name(&n)) {
                    self.tree.focus_output(output);
                }
                self.relayout();
            }
        }
        pointer.button(
            self,
            &ButtonEvent {
                button: event.button_code(),
                state,
                serial: SERIAL_COUNTER.next_serial(),
                time: Event::time_msec(event),
            },
        );
        pointer.frame(self);
    }

    fn on_axis<I: InputBackend>(&mut self, event: &I::PointerAxisEvent) {
        if self.screenshots.is_selecting() {
            return;
        }
        let source = event.source();
        let mut frame = AxisFrame::new(Event::time_msec(event)).source(source);
        // `[input] scroll-factor`, which libinput does not have.
        let factor = self
            .input_devices
            .scroll_factor(&smithay::backend::input::Device::name(&Event::device(
                event,
            )));
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let amount = event
                .amount(axis)
                .or_else(|| event.amount_v120(axis).map(|v| v * 15.0 / 120.0))
                .map(|a| a * factor);
            if let Some(amount) = amount
                && amount != 0.0
            {
                frame = frame
                    .relative_direction(axis, event.relative_direction(axis))
                    .value(axis, amount);
                if let Some(v120) = event.amount_v120(axis) {
                    frame = frame.v120(axis, (v120 * factor) as i32);
                }
            } else if source == AxisSource::Finger {
                frame = frame.stop(axis);
            }
        }
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        pointer.axis(self, frame);
        pointer.frame(self);
    }
}

impl Ri3 {
    /// The key pressed while `ri3-settings` records: modifiers alone
    /// wait for a key; `Escape` cancels; anything else is the
    /// combination. It never runs a binding.
    fn record_key(
        &mut self,
        code: smithay::input::keyboard::Keycode,
        pressed: Modifiers,
        handle: &KeysymHandle<'_>,
    ) -> FilterResult<KeyAction> {
        let Some(sym) = handle.raw_latin_sym_or_raw_current_sym() else {
            return FilterResult::Forward;
        };
        let name = xkb::keysym_get_name(sym);
        if is_modifier_key(&name) {
            return FilterResult::Forward;
        }
        self.recording_keys = false;
        self.suppressed_keys.insert(code);
        let keys = if name == "Escape" && pressed.is_empty() {
            None
        } else {
            let key = match code.raw() {
                c @ 10..=18 => (c - 9).to_string(),
                19 => "0".to_owned(),
                _ => name,
            };
            Some(if pressed.is_empty() {
                key
            } else {
                format!("{pressed}+{key}")
            })
        };
        self.emit(&[ri3_core::ipc::Event::Keys { keys }]);
        FilterResult::Intercept(KeyAction::Swallow)
    }
}

/// Whether an XKB key name is a modifier key on its own.
fn is_modifier_key(name: &str) -> bool {
    [
        "Shift_L",
        "Shift_R",
        "Control_L",
        "Control_R",
        "Alt_L",
        "Alt_R",
        "Super_L",
        "Super_R",
        "Meta_L",
        "Meta_R",
        "Hyper_L",
        "Hyper_R",
        "ISO_Level3_Shift",
        "ISO_Level5_Shift",
        "Caps_Lock",
        "Num_Lock",
    ]
    .contains(&name)
}

/// The name of the device a user event came from.
fn device_name<I: InputBackend>(event: &InputEvent<I>) -> Option<String> {
    use smithay::backend::input::Device;
    let device = match event {
        InputEvent::Keyboard { event } => Event::device(event),
        InputEvent::PointerMotion { event } => Event::device(event),
        InputEvent::PointerMotionAbsolute { event } => Event::device(event),
        InputEvent::PointerButton { event } => Event::device(event),
        InputEvent::PointerAxis { event } => Event::device(event),
        InputEvent::TouchDown { event } => Event::device(event),
        _ => return None,
    };
    Some(device.name())
}

fn modifiers(m: &ModifiersState) -> Modifiers {
    let mut out = Modifiers::NONE;
    for (on, flag) in [
        (m.shift, Modifiers::SHIFT),
        (m.ctrl, Modifiers::CTRL),
        (m.alt, Modifiers::ALT),
        (m.logo, Modifiers::SUPER),
    ] {
        if on {
            out = out.with(flag);
        }
    }
    out
}
