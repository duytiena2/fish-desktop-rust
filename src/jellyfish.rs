//! Modular 3D bioluminescent jellyfish variants:
//! - `MoonJelly`: serene translucent moon jellyfish with soft lavender-cyan glow
//! - `SeaNettle`: trailing-tentacle ocean nettle with warm amber-rose fringe
//! - `CrystalJelly`: nimble emerald-cyan bioluminescent bell
//! - `AbyssalComb`: deep-water stargazer jelly (`✦`) glowing vividly at night

#![allow(dead_code)]

use crate::species::Rgb;

/// Maximum trailing segments stored per jellyfish tentacle physics chain.
pub const MAX_TENTACLE_SEGMENTS: usize = 6;

/// Available jellyfish species / visual variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JellyfishVariant {
    MoonJelly,
    SeaNettle,
    CrystalJelly,
    AbyssalComb,
}

/// Swimming state passed to each jellyfish variant's `custom_steer` hook.
#[derive(Debug, Clone, Copy)]
pub struct JellyfishSteerContext {
    pub time: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub preferred_y: f32,
    pub tilt: f32,
    pub pulse_phase: f32,
    pub drift_phase: f32,
    pub pausing: bool,
}

/// Physical, rhythmic, and ecological profile for one jellyfish variant.
#[derive(Debug, Clone, Copy)]
pub struct JellyfishProfile {
    pub pulse_freq_range: (f32, f32),
    pub pulse_thrust: f32,
    pub sink_speed: f32,
    pub drift_amp: f32,
    pub tentacle_count: usize,
    pub tentacle_segments: usize,
    pub tentacle_spacing: f32,
    pub preferred_z_range: (f32, f32),
    pub sting_avoid_radius: f32,
    pub depth_band: (f32, f32),
    pub max_tilt: f32,
    pub wander_interval: (f32, f32),
    pub z_wander_chance: f32,
    pub pause_chance: f32,
    pub water_drag: f32,
    pub max_speed: f32,
    pub cursor_response: f32,
    pub tentacle_wave_freq: f32,
    pub tentacle_wave_amp: f32,
}

/// Resolved 4-part color palette for rendering a jellyfish bell and trailing tentacles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JellyfishColors {
    pub bell_outer: Rgb,
    pub bell_core: Rgb,
    pub tentacle: Rgb,
    pub spark: Rgb,
}

impl JellyfishVariant {
    pub const ALL: [JellyfishVariant; 4] = [
        JellyfishVariant::MoonJelly,
        JellyfishVariant::SeaNettle,
        JellyfishVariant::CrystalJelly,
        JellyfishVariant::AbyssalComb,
    ];

    pub fn profile(self) -> JellyfishProfile {
        match self {
            JellyfishVariant::MoonJelly => JellyfishProfile {
                pulse_freq_range: (1.35, 1.65),
                pulse_thrust: 30.0,
                sink_speed: 8.5,
                drift_amp: 12.0,
                tentacle_count: 3,
                tentacle_segments: 4,
                tentacle_spacing: 11.0,
                preferred_z_range: (0.12, 0.72),
                sting_avoid_radius: 54.0,
                depth_band: (0.10, 0.56),
                max_tilt: 0.62,
                wander_interval: (5.0, 10.5),
                z_wander_chance: 0.35,
                pause_chance: 0.30,
                water_drag: 1.55,
                max_speed: 38.0,
                cursor_response: -0.65,
                tentacle_wave_freq: 2.1,
                tentacle_wave_amp: 2.5,
            },
            JellyfishVariant::SeaNettle => JellyfishProfile {
                pulse_freq_range: (1.50, 1.85),
                pulse_thrust: 42.0,
                sink_speed: 11.0,
                drift_amp: 14.0,
                tentacle_count: 4,
                tentacle_segments: 6,
                tentacle_spacing: 9.0,
                preferred_z_range: (0.16, 0.78),
                sting_avoid_radius: 68.0,
                depth_band: (0.34, 0.86),
                max_tilt: 0.48,
                wander_interval: (4.5, 8.5),
                z_wander_chance: 0.48,
                pause_chance: 0.22,
                water_drag: 1.32,
                max_speed: 46.0,
                cursor_response: -0.35,
                tentacle_wave_freq: 2.4,
                tentacle_wave_amp: 3.3,
            },
            JellyfishVariant::CrystalJelly => JellyfishProfile {
                pulse_freq_range: (1.85, 2.25),
                pulse_thrust: 38.0,
                sink_speed: 7.2,
                drift_amp: 15.0,
                tentacle_count: 3,
                tentacle_segments: 4,
                tentacle_spacing: 10.0,
                preferred_z_range: (0.10, 0.76),
                sting_avoid_radius: 50.0,
                depth_band: (0.14, 0.72),
                max_tilt: 0.78,
                wander_interval: (2.2, 5.2),
                z_wander_chance: 0.55,
                pause_chance: 0.10,
                water_drag: 1.85,
                max_speed: 52.0,
                cursor_response: 0.45,
                tentacle_wave_freq: 3.1,
                tentacle_wave_amp: 2.2,
            },
            JellyfishVariant::AbyssalComb => JellyfishProfile {
                pulse_freq_range: (1.25, 1.55),
                pulse_thrust: 26.0,
                sink_speed: 6.5,
                drift_amp: 11.0,
                tentacle_count: 3,
                tentacle_segments: 5,
                tentacle_spacing: 10.5,
                preferred_z_range: (0.06, 0.52),
                sting_avoid_radius: 58.0,
                depth_band: (0.42, 0.90),
                max_tilt: 0.30,
                wander_interval: (6.0, 12.0),
                z_wander_chance: 0.40,
                pause_chance: 0.45,
                water_drag: 2.15,
                max_speed: 30.0,
                cursor_response: -0.90,
                tentacle_wave_freq: 1.7,
                tentacle_wave_amp: 1.8,
            },
        }
    }

    /// Species-specific organic swimming cadence and steering personality `(ax, ay)`.
    pub fn custom_steer(self, ctx: &JellyfishSteerContext) -> (f32, f32) {
        let t = ctx.time + ctx.drift_phase;
        let dy = ctx.preferred_y - ctx.y;
        match self {
            JellyfishVariant::MoonJelly => {
                // Serene figure-8 drifting through upper-mid waters
                let ax = (t * 0.42).sin() * 14.0;
                let ay = (t * 0.84).cos() * 11.0 + (dy * 0.55).clamp(-18.0, 18.0);
                (ax, ay)
            }
            JellyfishVariant::SeaNettle => {
                // Sweeping ocean-current patrol with extra upward lift when sinking deep
                let ax = (t * 0.28).sin() * 18.0 + ctx.tilt.sin() * 6.0;
                let deep_lift = if dy < -18.0 { -10.0 } else { 0.0 };
                let ay = (dy * 0.65).clamp(-24.0, 22.0) + deep_lift;
                (ax, ay)
            }
            JellyfishVariant::CrystalJelly => {
                // Nimble zig-zag bursts unless pausing mid-water
                if ctx.pausing {
                    (ctx.vx * -0.45, (dy * 0.35).clamp(-10.0, 10.0))
                } else {
                    let ax = (t * 1.15).sin() * 20.0;
                    let ay = (t * 1.65).sin() * 16.0 + (dy * 0.72).clamp(-22.0, 22.0);
                    (ax, ay)
                }
            }
            JellyfishVariant::AbyssalComb => {
                // Deep-water hover & velvet-slow vertical glide
                let hover_damp = if ctx.pausing { -ctx.vy * 1.1 } else { 0.0 };
                let ax = (t * 0.22).sin() * 8.0;
                let ay = hover_damp + (dy * 0.42).clamp(-14.0, 14.0);
                (ax, ay)
            }
        }
    }

    /// Resolve variant-specific palette adapted to the active theme (`0=MatrixGreen`, `1=AmberTerminal`, `2=OceanCyan`).
    pub fn colors(self, theme_idx: usize, default_jelly: Rgb) -> JellyfishColors {
        if theme_idx == 0 {
            // MatrixGreen: keep crisp emerald-lime terminal harmony
            return match self {
                JellyfishVariant::MoonJelly => JellyfishColors {
                    bell_outer: default_jelly,
                    bell_core: (208, 255, 176),
                    tentacle: (76, 224, 120),
                    spark: (224, 255, 200),
                },
                JellyfishVariant::SeaNettle => JellyfishColors {
                    bell_outer: (166, 255, 120),
                    bell_core: (234, 255, 168),
                    tentacle: (96, 214, 96),
                    spark: (242, 255, 186),
                },
                JellyfishVariant::CrystalJelly => JellyfishColors {
                    bell_outer: (116, 255, 184),
                    bell_core: (212, 255, 236),
                    tentacle: (68, 220, 154),
                    spark: (220, 255, 240),
                },
                JellyfishVariant::AbyssalComb => JellyfishColors {
                    bell_outer: (128, 246, 156),
                    bell_core: (236, 255, 148),
                    tentacle: (72, 198, 122),
                    spark: (244, 255, 176),
                },
            };
        }

        if theme_idx == 1 {
            // AmberTerminal: warm amber & phosphor gold tones
            return match self {
                JellyfishVariant::MoonJelly => JellyfishColors {
                    bell_outer: default_jelly,
                    bell_core: (255, 238, 176),
                    tentacle: (228, 148, 56),
                    spark: (255, 246, 204),
                },
                JellyfishVariant::SeaNettle => JellyfishColors {
                    bell_outer: (255, 168, 86),
                    bell_core: (255, 224, 132),
                    tentacle: (232, 112, 52),
                    spark: (255, 232, 158),
                },
                JellyfishVariant::CrystalJelly => JellyfishColors {
                    bell_outer: (255, 216, 128),
                    bell_core: (255, 250, 206),
                    tentacle: (218, 172, 82),
                    spark: (255, 252, 218),
                },
                JellyfishVariant::AbyssalComb => JellyfishColors {
                    bell_outer: (255, 144, 72),
                    bell_core: (255, 236, 142),
                    tentacle: (198, 102, 46),
                    spark: (255, 244, 182),
                },
            };
        }

        // OceanCyan: distinct vivid bioluminescent colors per jellyfish species
        match self {
            JellyfishVariant::MoonJelly => JellyfishColors {
                bell_outer: default_jelly,
                bell_core: (248, 226, 255),
                tentacle: (178, 122, 248),
                spark: (232, 248, 255),
            },
            JellyfishVariant::SeaNettle => JellyfishColors {
                bell_outer: (255, 152, 118),
                bell_core: (255, 224, 156),
                tentacle: (242, 108, 136),
                spark: (255, 236, 188),
            },
            JellyfishVariant::CrystalJelly => JellyfishColors {
                bell_outer: (108, 246, 234),
                bell_core: (224, 255, 252),
                tentacle: (72, 198, 228),
                spark: (210, 255, 252),
            },
            JellyfishVariant::AbyssalComb => JellyfishColors {
                bell_outer: (146, 134, 255),
                bell_core: (148, 255, 244),
                tentacle: (118, 98, 228),
                spark: (212, 255, 250),
            },
        }
    }

    /// Compact 2-line bell sprite (each row strictly 7 characters wide).
    ///
    /// `pulse_state`:
    /// - `0`: relaxing / wide bell
    /// - `1`: gliding / mid-extension
    /// - `2`: contracting / forward pulse stroke
    pub fn bell_sprite(self, pulse_state: u8) -> [&'static str; 2] {
        match (self, pulse_state.min(2)) {
            (JellyfishVariant::MoonJelly, 0) => [" .---. ", "( ° ° )"],
            (JellyfishVariant::MoonJelly, 1) => [" .---. ", "(  °  )"],
            (JellyfishVariant::MoonJelly, _) => ["  .-.  ", " ( o ) "],

            (JellyfishVariant::SeaNettle, 0) => [" .~~~. ", "( ◉ ◉ )"],
            (JellyfishVariant::SeaNettle, 1) => [" .---. ", "( · · )"],
            (JellyfishVariant::SeaNettle, _) => ["  .~.  ", " ( ◉ ) "],

            (JellyfishVariant::CrystalJelly, 0) => [" .===. ", "( o o )"],
            (JellyfishVariant::CrystalJelly, 1) => [" .---. ", "( ° ° )"],
            (JellyfishVariant::CrystalJelly, _) => ["  .=.  ", " ( ° ) "],

            (JellyfishVariant::AbyssalComb, 0) => [" .✦-✦. ", "( ✦ ✦ )"],
            (JellyfishVariant::AbyssalComb, 1) => [" .-✦-. ", "( ·✦· )"],
            (JellyfishVariant::AbyssalComb, _) => ["  .✦.  ", " ( ✦ ) "],
        }
    }
}
