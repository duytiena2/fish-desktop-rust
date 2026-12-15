//! Swift miniature Minnow `><°>`.
//!
//! Personality:
//! - Tight upper-water schooling species with rapid, twitchy tail beats.
//! - Executes brief synchronized dart-and-coast surges, and scatters instantaneously from predators.

use super::{SpeciesProfile, SwimContext};

pub const LINE_COUNT: usize = 1;
pub const CHAR_WIDTH: usize = 5;

pub const PROFILE: SpeciesProfile = SpeciesProfile {
    name: "Minnow",
    base_speed: 98.0,
    chase_speed_mult: 1.95,
    panic_speed_mult: 2.55,
    is_schooling: true,
    neighbor_radius: 280.0,
    separation_radius: 40.0,
    alignment_weight: 2.15,
    cohesion_weight: 0.98,
    fear_radius: 255.0,
    flee_burst: 640.0,
    food_detect_radius: 520.0,
    food_agility: 4.8,
    depth_min: 0.10,
    depth_max: 0.46,
    wave_freq: 10.5,
    wave_amp: 3.4,
    wave_cycles: 0.65,
    wave_power: 1.5,
    burst_glide: 0.34,
    max_pitch_px: 7.0,
    turn_duration: 0.14,
    cruise_responsiveness: 1.9,
    wander_interval: (2.2, 5.2),
    reverse_chance: 0.18,
    bob_freq: (2.2, 3.1),
    bob_amp: (1.5, 3.2),
    cursor_affinity: -1.0,
    eat_words: &["*nip*", "*pip*", "yum"],
};

pub fn sprite(facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
    if eating {
        return if facing_right { &["><(O>"] } else { &["<O)><"] };
    }
    match (facing_right, frame & 3) {
        (true, 0) => &["\\<(°>"],
        (true, 1) => &["><(°>"],
        (true, 2) => &["/<(°>"],
        (true, _) => &[">-(°>"],
        (false, 0) => &["<°)>/"],
        (false, 1) => &["<°)><"],
        (false, 2) => &["<°)>\\"],
        (false, _) => &["<°)-<"],
    }
}

/// Quick darting micro-bursts synced with the fish's rhythm.
pub fn custom_steer(ctx: &SwimContext) -> (f32, f32) {
    if ctx.chasing_food || ctx.fleeing {
        return (0.0, 0.0);
    }
    let dart_wave = (ctx.time * 2.1 + ctx.bob_phase).sin();
    let forward_kick = if dart_wave > 0.72 {
        ctx.preferred_dir_x * 42.0
    } else {
        0.0
    };
    let shimmer_y = (ctx.time * 2.8 + ctx.bob_phase * 1.3).sin() * 12.0;
    (forward_kick, shimmer_y)
}
