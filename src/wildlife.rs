//! Ambient wildlife:
//! - `Plankton`: subtle drifting water motes giving a sense of ocean current and night glow

#![cfg_attr(not(windows), allow(dead_code))]

/// Drifting underwater plankton / light mote (`·`, `°`, `.`).
#[derive(Debug, Clone)]
pub struct Plankton {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub drift_phase: f32,
    pub depth_layer: u8,
    pub bright: bool,
}
