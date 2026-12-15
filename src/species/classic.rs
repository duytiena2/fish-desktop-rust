//! Classic iconic ASCII fish `><(((o>`.
//!
//! Personality:
//! - Agile, curious, and eagerly chases food from afar (just like the viral prism-tank fish).
//! - Pronounced S-curve spine undulation with crisp tail-kick burst & glide.
//! - Mid-water cruiser that darts up smoothly to nibble flakes with `*chomp*` / `*crunch*` / `gulp`.

use super::{SpeciesProfile, SwimContext};

pub const LINE_COUNT: usize = 1;
pub const CHAR_WIDTH: usize = 7;

pub const PROFILE: SpeciesProfile = SpeciesProfile {
    name: "Classic",
    base_speed: 68.0,
    chase_speed_mult: 2.05,
    panic_speed_mult: 2.35,
    is_schooling: false,
    neighbor_radius: 190.0,
    separation_radius: 72.0,
    alignment_weight: 0.55,
    cohesion_weight: 0.18,
    fear_radius: 170.0,
    flee_burst: 520.0,
    food_detect_radius: 680.0,
    food_agility: 4.4,
    depth_min: 0.18,
    depth_max: 0.72,
    wave_freq: 6.4,
    wave_amp: 5.2,
    wave_cycles: 0.78,
    wave_power: 1.35,
    burst_glide: 0.22,
    max_pitch_px: 10.5,
    turn_duration: 0.22,
    cruise_responsiveness: 1.45,
    wander_interval: (2.8, 7.0),
    reverse_chance: 0.24,
    bob_freq: (1.5, 2.2),
    bob_amp: (2.0, 4.5),
    cursor_affinity: 0.72,
    eat_words: &["*chomp*", "*crunch*", "gulp", "yum"],
};

pub fn sprite(facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
    if eating {
        return if facing_right { &["><(((O>"] } else { &["<O)))><"] };
    }
    match (facing_right, frame & 3) {
        (true, 0) => &["\\<(((o>"],
        (true, 1) => &["><(((o>"],
        (true, 2) => &["/<(((o>"],
        (true, _) => &[">-(((o>"],
        (false, 0) => &["<o)))>/"],
        (false, 1) => &["<o)))><"],
        (false, 2) => &["<o)))>\\"],
        (false, _) => &["<o)))-<"],
    }
}

/// Gentle playful figure-eight drift when idling.
pub fn custom_steer(ctx: &SwimContext) -> (f32, f32) {
    if ctx.chasing_food || ctx.fleeing {
        return (0.0, 0.0);
    }
    let playful_y = (ctx.time * 1.15 + ctx.bob_phase).cos() * 14.0;
    (0.0, playful_y)
}
