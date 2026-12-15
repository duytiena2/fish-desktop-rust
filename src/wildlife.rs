//! Ambient wildlife & special headliner creatures:
//! - `BottomCrab`: scurries along the taskbar floor between seaweeds and occasionally waves claws
//! - `SeaTurtle`: graceful rare visitor & Pomodoro break-reminder swimmer
//! - `Plankton`: subtle drifting water motes giving a sense of ocean current and night glow

#![cfg_attr(not(windows), allow(dead_code))]

use crate::species::Rgb;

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

/// Rare graceful sea turtle swimming across monitors (also used for gentle Pomodoro break reminders).
#[derive(Debug, Clone)]
pub struct SeaTurtle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub facing_right: bool,
    pub bob_phase: f32,
    pub flipper_timer: f32,
    pub flipper_frame: usize,
    pub bubble_timer: f32,
    pub banner: Option<String>,
}

impl SeaTurtle {
    pub fn sprite(&self) -> &'static [&'static str] {
        match (self.facing_right, self.flipper_frame & 1) {
            (true, 0) => &["   ╭▁▁▁╮", "▸─┤≈≈≈├─◉▸", "  ◤   ◣"],
            (true, _) => &["   ╭▁▁▁╮", "▸─┤≈≈≈├─◉▸", "  ╲   ╲"],
            (false, 0) => &["  ╭▁▁▁╮", "◂◉─┤≈≈≈├─◂", "  ◢   ◥"],
            (false, _) => &["  ╭▁▁▁╮", "◂◉─┤≈≈≈├─◂", "  ╱   ╱"],
        }
    }

    pub fn glyph_color(ch: char, shell: Rgb, skin: Rgb, eye: Rgb) -> Rgb {
        match ch {
            '◉' => eye,
            '╭' | '╮' | '▁' | '≈' | '┤' | '├' => shell,
            _ => skin,
        }
    }
}
