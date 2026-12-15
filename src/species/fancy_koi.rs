//! Regal 3-line Fancy Koi.
//!
//! Personality:
//! - Calm, majestic upper-to-mid cruiser with wide sweeping arcs and deep, slow S-curve body sweeps.
//! - Almost fearless around sharks; glides steadily with very smooth wide turns.

use super::{SpeciesProfile, SwimContext};

pub const LINE_COUNT: usize = 3;
pub const CHAR_WIDTH: usize = 7;

pub const PROFILE: SpeciesProfile = SpeciesProfile {
    name: "FancyKoi",
    base_speed: 50.0,
    chase_speed_mult: 1.78,
    panic_speed_mult: 1.95,
    is_schooling: false,
    neighbor_radius: 210.0,
    separation_radius: 96.0,
    alignment_weight: 0.35,
    cohesion_weight: 0.12,
    fear_radius: 105.0,
    flee_burst: 380.0,
    food_detect_radius: 640.0,
    food_agility: 3.3,
    depth_min: 0.14,
    depth_max: 0.56,
    wave_freq: 4.2,
    wave_amp: 6.2,
    wave_cycles: 0.85,
    wave_power: 1.38,
    burst_glide: 0.12,
    max_pitch_px: 11.0,
    turn_duration: 0.38,
    cruise_responsiveness: 0.92,
    wander_interval: (5.0, 11.0),
    reverse_chance: 0.18,
    bob_freq: (0.9, 1.4),
    bob_amp: (2.0, 4.0),
    cursor_affinity: 0.88,
    eat_words: &["*gulp*", "*slurp*", "yum"],
};

pub fn sprite(facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
    match (facing_right, frame & 1, eating) {
        (true, 0, false) => &["  ▁▁◣▁", "»═(((◉▸", "  ▔▔◤▔"],
        (true, 0, true) => &["  ▁▁◣▁", "»═(((◉O", "  ▔▔◤▔"],
        (true, _, false) => &["  ▁▁◣▁", "≈═(((◉▸", "  ▔▔◤▔"],
        (true, _, true) => &["  ▁▁◣▁", "≈═(((◉O", "  ▔▔◤▔"],
        (false, 0, false) => &[" ▁◢▁▁", "◂◉)))═«", " ▔◥▔▔"],
        (false, 0, true) => &[" ▁◢▁▁", "O◉)))═«", " ▔◥▔▔"],
        (false, _, false) => &[" ▁◢▁▁", "◂◉)))═≈", " ▔◥▔▔"],
        (false, _, true) => &[" ▁◢▁▁", "O◉)))═≈", " ▔◥▔▔"],
    }
}

/// Slow majestic pond-arc gliding.
pub fn custom_steer(ctx: &SwimContext) -> (f32, f32) {
    if ctx.chasing_food || ctx.fleeing {
        return (0.0, 0.0);
    }
    let arc_y = (ctx.time * 0.55 + ctx.bob_phase).sin() * 14.0;
    (0.0, arc_y)
}
