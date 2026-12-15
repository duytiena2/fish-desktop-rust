//! Neon Star Tetra `><(((*>`.
//!
//! Personality:
//! - Shimmering mid-water schooler that sweeps across monitors in graceful ribbon formations.
//! - Silky medium-frequency spine wave and highly coordinated turning with schoolmates.

use super::{SpeciesProfile, SwimContext};

pub const LINE_COUNT: usize = 1;
pub const CHAR_WIDTH: usize = 7;

pub const PROFILE: SpeciesProfile = SpeciesProfile {
    name: "StarTetra",
    base_speed: 82.0,
    chase_speed_mult: 1.9,
    panic_speed_mult: 2.4,
    is_schooling: true,
    neighbor_radius: 265.0,
    separation_radius: 48.0,
    alignment_weight: 1.95,
    cohesion_weight: 0.86,
    fear_radius: 230.0,
    flee_burst: 570.0,
    food_detect_radius: 560.0,
    food_agility: 4.1,
    depth_min: 0.28,
    depth_max: 0.64,
    wave_freq: 7.8,
    wave_amp: 4.4,
    wave_cycles: 0.82,
    wave_power: 1.45,
    burst_glide: 0.20,
    max_pitch_px: 9.5,
    turn_duration: 0.18,
    cruise_responsiveness: 1.55,
    wander_interval: (3.2, 7.2),
    reverse_chance: 0.16,
    bob_freq: (1.8, 2.5),
    bob_amp: (2.0, 4.2),
    cursor_affinity: -0.82,
    eat_words: &["*nib*", "*chomp*", "yum"],
};

pub fn sprite(facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
    if eating {
        return if facing_right { &["><(((O>"] } else { &["<O)))><"] };
    }
    match (facing_right, frame & 3) {
        (true, 0) => &["\\<(((*>"],
        (true, 1) => &["><(((*>"],
        (true, 2) => &["/<(((*>"],
        (true, _) => &[">~(((*>"],
        (false, 0) => &["<*)))>/"],
        (false, 1) => &["<*)))><"],
        (false, 2) => &["<*)))>\\"],
        (false, _) => &["<*)))~<"],
    }
}

/// Gentle synchronized ribbon undulation across the tank.
pub fn custom_steer(ctx: &SwimContext) -> (f32, f32) {
    if ctx.chasing_food || ctx.fleeing {
        return (0.0, 0.0);
    }
    let ribbon_y = (ctx.time * 0.9 + ctx.x * 0.004).sin() * 16.0;
    (0.0, ribbon_y)
}
