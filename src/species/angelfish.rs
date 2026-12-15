//! Graceful 3-line Angelfish.
//!
//! Personality:
//! - Poised, calm mid-to-deep swimmer that periodically slows almost to a hover to inspect its
//!   surroundings before gliding onward.
//! - Very steady head, subtle dignified tail sway, and unhurried wide turns.

use super::{SpeciesProfile, SwimContext};

pub const LINE_COUNT: usize = 3;
pub const CHAR_WIDTH: usize = 5;

pub const PROFILE: SpeciesProfile = SpeciesProfile {
    name: "Angelfish",
    base_speed: 44.0,
    chase_speed_mult: 1.75,
    panic_speed_mult: 2.05,
    is_schooling: false,
    neighbor_radius: 185.0,
    separation_radius: 86.0,
    alignment_weight: 0.45,
    cohesion_weight: 0.14,
    fear_radius: 155.0,
    flee_burst: 440.0,
    food_detect_radius: 500.0,
    food_agility: 3.1,
    depth_min: 0.34,
    depth_max: 0.78,
    wave_freq: 3.9,
    wave_amp: 3.6,
    wave_cycles: 0.62,
    wave_power: 1.75,
    burst_glide: 0.08,
    max_pitch_px: 7.5,
    turn_duration: 0.34,
    cruise_responsiveness: 1.0,
    wander_interval: (4.5, 10.5),
    reverse_chance: 0.28,
    bob_freq: (1.0, 1.5),
    bob_amp: (2.5, 5.0),
    cursor_affinity: 0.45,
    eat_words: &["*sip*", "gulp", "yum"],
};

pub fn sprite(facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
    if eating {
        return if facing_right {
            &["  ╱", ">((O>", "  ╲"]
        } else {
            &["  ╲", "<O))<", "  ╱"]
        };
    }
    match (facing_right, frame & 3) {
        (true, 0) => &["  ╱", "\\((o>", "  ╲"],
        (true, 1) => &["  ╱", ">((o>", "  ╲"],
        (true, 2) => &["  /", "/((o>", "  \\"],
        (true, _) => &["  /", ">((o>", "  \\"],
        (false, 0) => &["  ╲", "<o))/", "  ╱"],
        (false, 1) => &["  ╲", "<o))<", "  ╱"],
        (false, 2) => &["  \\", "<o))\\", "  /"],
        (false, _) => &["  \\", "<o))<", "  /"],
    }
}

/// Signature hover-pause: periodically brakes softly to float in place, then glides on.
pub fn custom_steer(ctx: &SwimContext) -> (f32, f32) {
    if ctx.chasing_food || ctx.fleeing {
        return (0.0, 0.0);
    }
    let poise_cycle = (ctx.time * 0.45 + ctx.bob_phase).sin();
    if poise_cycle > 0.68 {
        // Gentle hydrodynamic drag so the angelfish hovers serenely
        (-ctx.vx * 1.15, -ctx.vy * 0.8)
    } else {
        let float_y = (ctx.time * 0.8 + ctx.bob_phase).cos() * 9.0;
        (0.0, float_y)
    }
}
