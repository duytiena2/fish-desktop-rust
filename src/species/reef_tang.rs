//! Playful Reef Tang (compact 1-line Blue Tang with yellow tail for fluid bending).
//!
//! Personality:
//! - Bold, curious reef explorer patrolling lower-to-mid waters near the swaying seaweed.
//! - Weaves through gentle vertical arcs, turns briskly, and barely flinches at distant sharks.

use super::{SpeciesProfile, SwimContext};

pub const LINE_COUNT: usize = 1;
pub const CHAR_WIDTH: usize = 6;

pub const PROFILE: SpeciesProfile = SpeciesProfile {
    name: "ReefTang",
    base_speed: 60.0,
    chase_speed_mult: 1.95,
    panic_speed_mult: 2.15,
    is_schooling: false,
    neighbor_radius: 175.0,
    separation_radius: 80.0,
    alignment_weight: 0.4,
    cohesion_weight: 0.12,
    fear_radius: 118.0,
    flee_burst: 460.0,
    food_detect_radius: 580.0,
    food_agility: 3.9,
    depth_min: 0.46,
    depth_max: 0.86,
    wave_freq: 5.8,
    wave_amp: 4.5,
    wave_cycles: 0.72,
    wave_power: 1.5,
    burst_glide: 0.18,
    max_pitch_px: 10.0,
    turn_duration: 0.24,
    cruise_responsiveness: 1.35,
    wander_interval: (2.6, 6.2),
    reverse_chance: 0.34,
    bob_freq: (1.5, 2.2),
    bob_amp: (2.2, 4.8),
    cursor_affinity: -0.25,
    eat_words: &["*chomp*", "*crunch*", "nom"],
};

pub fn sprite(facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
    if eating {
        return if facing_right { &["»(((O>"] } else { &["<O)))«"] };
    }
    match (facing_right, frame & 3) {
        (true, 0) => &["\\(((o>"],
        (true, 1) => &["»(((o>"],
        (true, 2) => &["/(((o>"],
        (true, _) => &[">(((o>"],
        (false, 0) => &["<o)))/"],
        (false, 1) => &["<o)))«"],
        (false, 2) => &["<o)))\\"],
        (false, _) => &["<o)))<"],
    }
}

/// Playful reef weaving: dips and rises smoothly as if exploring coral & kelp.
pub fn custom_steer(ctx: &SwimContext) -> (f32, f32) {
    if ctx.chasing_food || ctx.fleeing {
        return (0.0, 0.0);
    }
    let weave_y = (ctx.time * 1.45 + ctx.bob_phase).sin() * 24.0;
    (0.0, weave_y)
}
