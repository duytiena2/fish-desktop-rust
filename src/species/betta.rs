//! Flowing-veil 3-line Betta (Siamese Fighting Fish).
//!
//! Personality:
//! - Upper-tank solitary showpiece with a long silk ribbon tail (`~~~`) that billows with high
//!   amplitude and multi-phase lag.
//! - Alternates between dramatic slow-motion fin-flaring glides and swift strikes at falling food.

use super::{SpeciesProfile, SwimContext};

pub const LINE_COUNT: usize = 3;
pub const CHAR_WIDTH: usize = 8;

pub const PROFILE: SpeciesProfile = SpeciesProfile {
    name: "Betta",
    base_speed: 42.0,
    chase_speed_mult: 2.15,
    panic_speed_mult: 2.2,
    is_schooling: false,
    neighbor_radius: 170.0,
    separation_radius: 108.0, // Solitary & territorial
    alignment_weight: 0.15,
    cohesion_weight: 0.0,
    fear_radius: 125.0,
    flee_burst: 460.0,
    food_detect_radius: 620.0,
    food_agility: 4.5,
    depth_min: 0.12,
    depth_max: 0.48,
    wave_freq: 4.6,
    wave_amp: 7.4,
    wave_cycles: 1.05,
    wave_power: 1.15, // Ripples generously through the flowing veil tail
    burst_glide: 0.16,
    max_pitch_px: 12.0,
    turn_duration: 0.42,
    cruise_responsiveness: 0.95,
    wander_interval: (4.0, 9.0),
    reverse_chance: 0.26,
    bob_freq: (1.0, 1.6),
    bob_amp: (2.2, 4.5),
    cursor_affinity: 0.65,
    eat_words: &["*snap*", "*chomp*", "yum"],
};

pub fn sprite(facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
    match (facing_right, frame & 1, eating) {
        (true, 0, false) => &["  ≈▁◣", "≈≈≈(((◉▸", "  ≈▔◤"],
        (true, 0, true) => &["  ≈▁◣", "≈≈≈(((◉O", "  ≈▔◤"],
        (true, _, false) => &["  ~▁◣", "~≈~(((◉▸", "  ~▔◤"],
        (true, _, true) => &["  ~▁◣", "~≈~(((◉O", "  ~▔◤"],
        (false, 0, false) => &["   ◢▁≈", "◂◉)))≈≈≈", "   ◥▔≈"],
        (false, 0, true) => &["   ◢▁≈", "O◉)))≈≈≈", "   ◥▔≈"],
        (false, _, false) => &["   ◢▁~", "◂◉)))~≈~", "   ◥▔~"],
        (false, _, true) => &["   ◢▁~", "O◉)))~≈~", "   ◥▔~"],
    }
}

/// Dramatic Betta flare-pause followed by a silky gliding ribbon sweep.
pub fn custom_steer(ctx: &SwimContext) -> (f32, f32) {
    if ctx.chasing_food || ctx.fleeing {
        return (0.0, 0.0);
    }
    let flare = (ctx.time * 0.62 + ctx.bob_phase).sin();
    if flare > 0.72 {
        (-ctx.vx * 1.35, (ctx.swim_phase * 0.5).cos() * 10.0)
    } else {
        let silk_y = (ctx.time * 0.95 + ctx.bob_phase).sin() * 16.0;
        (0.0, silk_y)
    }
}
