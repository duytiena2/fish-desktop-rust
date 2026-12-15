//! Ambient wildlife creatures:
//! - `BottomCrab`: scurries along the taskbar floor between seaweeds and occasionally waves claws
//! - `Plankton`: subtle drifting water motes giving a sense of ocean current and night glow

#![cfg_attr(not(windows), allow(dead_code))]

/// Bottom-dwelling crab walking along the bottom of each monitor viewport.
#[derive(Debug, Clone)]
pub struct BottomCrab {
    pub x: f32,
    pub base_y: f32,
    pub vx: f32,
    pub min_x: f32,
    pub max_x: f32,
    pub state_timer: f32,
    pub paused: bool,
    pub anim_timer: f32,
    pub anim_frame: usize,
}

impl BottomCrab {
    pub fn sprite(&self) -> &'static [&'static str] {
        if self.paused {
            if (self.anim_frame & 1) == 0 {
                &["╲╭◉◉╮╱", "╱╰══╯╲"]
            } else {
                &["╱╭◉◉╮╲", "╱╰══╯╲"]
            }
        } else if (self.anim_frame & 1) == 0 {
            &["╲╭◉◉╮╱", "╱╰══╯╲"]
        } else {
            &["╱╭◉◉╮╲", "╲╰══╯╱"]
        }
    }
}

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
