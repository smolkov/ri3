//! Clients of the system services the status bar and the settings window
//! show: NetworkManager ([`wifi`]), BlueZ ([`bluetooth`]) and the sound
//! server ([`sound`]). Each runs on threads of its own and talks to the
//! program through channels: requests in, updates out as a stream. There
//! is no UI code here. A service that is missing is a state, never a
//! panic. See RFC 0009.

pub mod bluetooth;
pub mod sound;
pub mod wifi;
