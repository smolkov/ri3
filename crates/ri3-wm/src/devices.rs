//! Input devices and `[input]` (RFC 0007,
//! `spec/configuration.md#input-devices`): libinput settings for each
//! device as it is added and on `reload`, and the scroll factor, which
//! `ri3` applies itself.

use std::collections::{HashMap, HashSet};

use ri3_core::config::input::{
    AccelProfile, ClickMethod, DeviceKind, InputRule, InputSettings, ScrollMethod, settings_for,
};
use ri3_core::ipc::InputInfo;
use smithay::reexports::input::{self as li, DeviceCapability, DeviceConfigError};
use tracing::{debug, info};

/// The devices libinput gave, with the settings in effect.
#[derive(Default)]
pub struct InputDevices {
    devices: Vec<(li::Device, DeviceKind, InputSettings)>,
    /// `(device, key)` pairs already logged as unsupported.
    logged: HashSet<(String, &'static str)>,
    scroll: HashMap<String, f64>,
}

/// What kind of device libinput reports.
fn kind(d: &li::Device) -> DeviceKind {
    if d.has_capability(DeviceCapability::Pointer) && d.config_tap_finger_count() > 0 {
        DeviceKind::Touchpad
    } else if d.has_capability(DeviceCapability::Touch) {
        DeviceKind::Touch
    } else if d.has_capability(DeviceCapability::Pointer) {
        DeviceKind::Pointer
    } else if d.has_capability(DeviceCapability::Keyboard) {
        DeviceKind::Keyboard
    } else {
        DeviceKind::Other
    }
}

/// The `[input]` keys `d` supports, as libinput reports them.
fn supported(d: &li::Device, kind: DeviceKind) -> Vec<String> {
    let pointer = matches!(kind, DeviceKind::Pointer | DeviceKind::Touchpad);
    let tap = d.config_tap_finger_count() > 0;
    [
        (
            "enabled",
            d.config_send_events_modes()
                .contains(li::SendEventsMode::DISABLED),
        ),
        ("tap", tap),
        ("tap-drag", tap),
        ("tap-drag-lock", tap),
        ("natural-scroll", d.config_scroll_has_natural_scroll()),
        ("accel-profile", !d.config_accel_profiles().is_empty()),
        ("accel-speed", d.config_accel_is_available()),
        ("left-handed", d.config_left_handed_is_available()),
        ("middle-emulation", d.config_middle_emulation_is_available()),
        ("disable-while-typing", d.config_dwt_is_available()),
        ("click-method", !d.config_click_methods().is_empty()),
        ("scroll-method", !d.config_scroll_methods().is_empty()),
        ("scroll-factor", pointer),
    ]
    .into_iter()
    .filter(|&(_, on)| on)
    .map(|(key, _)| key.to_owned())
    .collect()
}

impl InputDevices {
    pub fn added(&mut self, mut device: li::Device, rules: &[InputRule]) {
        let kind = kind(&device);
        let settings = settings_for(rules, device.name(), kind);
        info!("input device {} ({})", device.name(), kind.name());
        self.apply(&mut device, settings);
        self.devices.push((device, kind, settings));
    }

    pub fn removed(&mut self, device: &li::Device) {
        self.devices.retain(|(d, _, _)| d != device);
        if !self
            .devices
            .iter()
            .any(|(d, _, _)| d.name() == device.name())
        {
            self.scroll.remove(device.name());
        }
    }

    /// Applies new rules to every device, as `reload` does.
    pub fn reconfigure(&mut self, rules: &[InputRule]) {
        let mut devices = std::mem::take(&mut self.devices);
        for (device, kind, settings) in &mut devices {
            *settings = settings_for(rules, device.name(), *kind);
            self.apply(device, *settings);
        }
        self.devices = devices;
    }

    /// The factor scroll amounts from `device` are multiplied by.
    pub fn scroll_factor(&self, device: &str) -> f64 {
        self.scroll.get(device).copied().unwrap_or(1.0)
    }

    pub fn info(&self) -> Vec<InputInfo> {
        self.devices
            .iter()
            .map(|(d, kind, settings)| InputInfo {
                name: d.name().to_owned(),
                kind: *kind,
                settings: *settings,
                supported: supported(d, *kind),
            })
            .collect()
    }

    fn apply(&mut self, d: &mut li::Device, s: InputSettings) {
        let name = d.name().to_owned();
        let mut check = |key: &'static str, r: Result<(), DeviceConfigError>| match r {
            Ok(()) => {}
            Err(e) => {
                if self.logged.insert((name.clone(), key)) {
                    info!("input device {name}: `{key}` is not supported ({e:?}); skipped");
                }
            }
        };
        if let Some(on) = s.enabled {
            let mode = if on {
                li::SendEventsMode::ENABLED
            } else {
                li::SendEventsMode::DISABLED
            };
            check("enabled", d.config_send_events_set_mode(mode));
        }
        if let Some(v) = s.tap {
            check("tap", d.config_tap_set_enabled(v));
        }
        if let Some(v) = s.tap_drag {
            check("tap-drag", d.config_tap_set_drag_enabled(v));
        }
        if let Some(v) = s.tap_drag_lock {
            check("tap-drag-lock", d.config_tap_set_drag_lock_enabled(v));
        }
        if let Some(v) = s.natural_scroll {
            check(
                "natural-scroll",
                d.config_scroll_set_natural_scroll_enabled(v),
            );
        }
        if let Some(p) = s.accel_profile {
            let p = match p {
                AccelProfile::Adaptive => li::AccelProfile::Adaptive,
                AccelProfile::Flat => li::AccelProfile::Flat,
            };
            check("accel-profile", d.config_accel_set_profile(p));
        }
        if let Some(v) = s.accel_speed {
            check("accel-speed", d.config_accel_set_speed(v));
        }
        if let Some(v) = s.left_handed {
            check("left-handed", d.config_left_handed_set(v));
        }
        if let Some(v) = s.middle_emulation {
            check("middle-emulation", d.config_middle_emulation_set_enabled(v));
        }
        if let Some(v) = s.disable_while_typing {
            check("disable-while-typing", d.config_dwt_set_enabled(v));
        }
        if let Some(m) = s.click_method {
            let m = match m {
                ClickMethod::ButtonAreas => li::ClickMethod::ButtonAreas,
                ClickMethod::Clickfinger => li::ClickMethod::Clickfinger,
            };
            check("click-method", d.config_click_set_method(m));
        }
        if let Some(m) = s.scroll_method {
            let m = match m {
                ScrollMethod::TwoFinger => li::ScrollMethod::TwoFinger,
                ScrollMethod::Edge => li::ScrollMethod::Edge,
                ScrollMethod::OnButtonDown => li::ScrollMethod::OnButtonDown,
                ScrollMethod::None => li::ScrollMethod::NoScroll,
            };
            check("scroll-method", d.config_scroll_set_method(m));
        }
        match s.scroll_factor {
            Some(f) if (f - 1.0).abs() > f64::EPSILON => {
                debug!("input device {name}: scroll factor {f}");
                self.scroll.insert(name, f);
            }
            _ => {
                self.scroll.remove(&name);
            }
        }
    }
}
