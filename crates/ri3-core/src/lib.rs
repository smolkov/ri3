//! Core of `ri3`: the window tree, commands, config and IPC message types.
//!
//! This crate has no Wayland dependency, so all of it is tested without a
//! display. The compositor in `ri3-wm` drives it.

pub mod command;
pub mod config;
pub mod edid;
pub mod geometry;
pub mod idle;
pub mod ipc;
pub mod keys;
pub mod layer;
pub mod notice;
pub mod outputs;
pub mod restart;
pub mod rules;
pub mod screenshot;
pub mod startup;
pub mod theme;
pub mod tree;
