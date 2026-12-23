//! Core data structures, themes, lighting, presets, and entity definitions for the aquarium engine.

use std::f32::consts::PI;

use crate::jellyfish::{JellyfishVariant, MAX_TENTACLE_SEGMENTS};
use crate::sharks::SharkVariant;
use crate::species::FishSpecies;
pub use crate::species::Rgb;

pub const MAX_FISHES: usize = 80;
pub const MAX_BUBBLES: usize = 96;
pub const MAX_FOOD_PELLETS: usize = 64;
pub const MAX_EAT_POPUPS: usize = 24;
pub const MAX_BITE_PARTICLES: usize = 56;
pub const MAX_WATER_RIPPLES: usize = 16;
pub const MAX_ACTIVE_WHALES: usize = 2;
pub const DEFAULT_POMODORO_MINUTES: u32 = 45;
/// Virtual tank depth in pixels used to convert normalized `z` (`0.0..1.0`) to metric 3D distance.
pub const TANK_DEPTH_PX: f32 = 260.0;

/// Visual color theme selectable from the system tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    MatrixGreen,
    AmberTerminal,
    OceanCyan,
}

impl Theme {
    #[inline]
    pub fn index(self) -> usize {
        match self {
            Theme::MatrixGreen => 0,
            Theme::AmberTerminal => 1,
            Theme::OceanCyan => 2,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Theme::MatrixGreen => "Matrix",
            Theme::AmberTerminal => "Amber",
            Theme::OceanCyan => "Ocean",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            Theme::MatrixGreen => ThemePalette {
                jellyfish: (140, 255, 96),
                bubble: (176, 255, 208),
                food: (212, 255, 102),
                predator: (182, 255, 198),
                predator_lunge: (230, 255, 140),
                plankton: (96, 224, 138),
                whale: (128, 255, 178),
                whale_wave: (0, 196, 86),
                banner: (224, 255, 234),
                alert_ok: (148, 255, 132),
                alert_err: (255, 146, 116),
                water_haze: (12, 86, 44),
                hud: (110, 255, 160),
                caustic: (124, 255, 168),
            },
            Theme::AmberTerminal => ThemePalette {
                jellyfish: (255, 198, 112),
                bubble: (255, 232, 178),
                food: (255, 244, 164),
                predator: (255, 128, 56),
                predator_lunge: (255, 86, 48),
                plankton: (238, 196, 112),
                whale: (255, 206, 84),
                whale_wave: (214, 134, 24),
                banner: (255, 242, 196),
                alert_ok: (255, 238, 128),
                alert_err: (255, 96, 68),
                water_haze: (98, 56, 18),
                hud: (255, 196, 64),
                caustic: (255, 224, 142),
            },
            Theme::OceanCyan => ThemePalette {
                jellyfish: (224, 140, 255),
                bubble: (208, 248, 255),
                food: (255, 214, 92),
                predator: (174, 212, 242),
                predator_lunge: (255, 104, 104),
                plankton: (146, 232, 255),
                whale: (132, 232, 255),
                whale_wave: (38, 186, 232),
                banner: (234, 252, 255),
                alert_ok: (116, 255, 196),
                alert_err: (255, 112, 112),
                water_haze: (24, 78, 122),
                hud: (128, 240, 255),
                caustic: (176, 242, 255),
            },
        }
    }
}

/// Real-time day/night lighting mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayNightMode {
    Auto,
    AlwaysDay,
    AlwaysNight,
}

/// Visual density preset selectable from the system tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TankStyle {
    /// Complete reef ecosystem (schools, showcase fish, shark, jellyfish, translucent bubbles).
    FullEcosystem,
    /// Calm minimal mode featuring flowing silk-ribbon fish schools + Betta & Koi, translucent bubbles.
    ZenMinimal,
}

impl TankStyle {
    #[inline]
    pub fn includes_species(self, species: FishSpecies) -> bool {
        match self {
            TankStyle::FullEcosystem => true,
            TankStyle::ZenMinimal => matches!(
                species,
                FishSpecies::Minnow
                    | FishSpecies::StarTetra
                    | FishSpecies::Betta
                    | FishSpecies::FancyKoi
            ),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TankStyle::FullEcosystem => "full",
            TankStyle::ZenMinimal => "zen",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "full" | "ecosystem" | "default" => Some(TankStyle::FullEcosystem),
            "zen" | "minimal" | "calm" => Some(TankStyle::ZenMinimal),
            _ => None,
        }
    }
}

/// Fish population density preset selectable from the tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DensityPreset {
    Calm,
    Normal,
    Lively,
}

impl DensityPreset {
    pub fn target_fish_for_monitors(self, monitor_count: usize) -> usize {
        let base = monitor_count.max(1) * 18;
        match self {
            DensityPreset::Calm => ((base * 6) / 10).clamp(10, 32),
            DensityPreset::Normal => base.clamp(16, 48),
            DensityPreset::Lively => ((base * 15) / 10).clamp(26, 72),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DensityPreset::Calm => "low",
            DensityPreset::Normal => "medium",
            DensityPreset::Lively => "high",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "low" | "calm" | "sparse" | "few" => Some(DensityPreset::Calm),
            "medium" | "normal" | "default" => Some(DensityPreset::Normal),
            "high" | "lively" | "dense" | "many" => Some(DensityPreset::Lively),
            _ => None,
        }
    }
}

/// Resolved ambient lighting parameters for the current hour of day.
#[derive(Debug, Clone, Copy)]
pub struct DayLighting {
    pub tint: (f32, f32, f32),
    pub brightness: f32,
    pub night_glow: f32,
    pub speed_mult: f32,
}

impl DayLighting {
    pub fn for_hour(mode: DayNightMode, hour: f32) -> Self {
        let eff_hour = match mode {
            DayNightMode::AlwaysDay => 13.0,
            DayNightMode::AlwaysNight => 23.0,
            DayNightMode::Auto => hour.rem_euclid(24.0),
        };

        if (7.0..17.0).contains(&eff_hour) {
            Self {
                tint: (1.0, 1.0, 1.0),
                brightness: 1.0,
                night_glow: 0.0,
                speed_mult: 1.0,
            }
        } else if (17.0..20.0).contains(&eff_hour) {
            // Smooth warm sunset transition
            let t = ((eff_hour - 17.0) / 3.0).clamp(0.0, 1.0);
            let dusk = (t * PI).sin();
            Self {
                tint: (
                    1.0 + 0.08 * dusk - 0.14 * t,
                    1.0 - 0.08 * t,
                    1.0 - 0.18 * dusk + 0.06 * t,
                ),
                brightness: 1.0 - 0.12 * t,
                night_glow: 0.35 * t,
                speed_mult: 1.0 - 0.12 * t,
            }
        } else if (6.0..7.0).contains(&eff_hour) {
            // Smooth dawn transition from night to day
            let t = (eff_hour - 6.0).clamp(0.0, 1.0);
            Self {
                tint: (0.78 + 0.22 * t, 0.88 + 0.12 * t, 1.06 - 0.06 * t),
                brightness: 0.84 + 0.16 * t,
                night_glow: 1.0 - t,
                speed_mult: 0.84 + 0.16 * t,
            }
        } else {
            // Deep tranquil night with subtle bioluminescent eyes & fins
            Self {
                tint: (0.78, 0.88, 1.08),
                brightness: 0.84,
                night_glow: 1.0,
                speed_mult: 0.84,
            }
        }
    }

    #[inline]
    pub fn apply(self, rgb: Rgb, emissive: bool) -> Rgb {
        let glow_boost = if emissive {
            1.0 + self.night_glow * 0.26
        } else {
            self.brightness
        };
        let r = ((rgb.0 as f32) * self.tint.0 * glow_boost).clamp(0.0, 255.0) as u8;
        let g = ((rgb.1 as f32) * self.tint.1 * glow_boost).clamp(0.0, 255.0) as u8;
        let b = ((rgb.2 as f32) * self.tint.2 * glow_boost).clamp(0.0, 255.0) as u8;
        (r, g, b)
    }
}

/// Dev-companion mood parsed from incoming CLI/IPC alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertMood {
    Normal,
    Celebration,
    Error,
    Break,
}

/// Resolved color palette for a theme.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub jellyfish: Rgb,
    pub bubble: Rgb,
    pub food: Rgb,
    pub predator: Rgb,
    pub predator_lunge: Rgb,
    pub plankton: Rgb,
    pub whale: Rgb,
    pub whale_wave: Rgb,
    pub banner: Rgb,
    pub alert_ok: Rgb,
    pub alert_err: Rgb,
    pub water_haze: Rgb,
    pub hud: Rgb,
    pub caustic: Rgb,
}

/// Fast zero-dependency XorShift64 pseudo-random number generator.
#[derive(Debug, Clone)]
pub(super) struct Rng {
    state: u64,
}

impl Rng {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    pub(super) fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    pub(super) fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / 16_777_216.0)
    }

    pub(super) fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }

    pub(super) fn range_usize(&mut self, min: usize, max_exclusive: usize) -> usize {
        if max_exclusive <= min {
            return min;
        }
        min + (self.next_u64() as usize) % (max_exclusive - min)
    }
}

/// Animated swimming fish entity with fluid spine-wave, pitch, and smooth turnaround state.
#[derive(Debug, Clone)]
pub struct Fish {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub facing_right: bool,
    /// Continuous horizontal orientation in `[-1.0, 1.0]` (synced to `cos(yaw)`).
    pub turn_visual: f32,
    /// Short cooldown preventing rapid flip-flopping when hovering near food.
    pub turn_cooldown: f32,
    /// 3D horizontal heading angle `yaw` in the `(X, Z)` plane (rad):
    /// `0` = right, `-PI/2` = swimming deeper away, `PI` = left, `+PI/2` = swimming closer toward glass.
    pub yaw: f32,
    /// Smoothed vertical pitch in `[-0.65, 0.65]` (negative = climbing, positive = diving).
    pub pitch: f32,
    /// Continuous traveling-wave phase along the fish's spine (rad).
    pub swim_phase: f32,
    /// True 3D distance-constrained spine chain from head (`[0]`) to tail (`[7]`).
    pub spine_x: [f32; 8],
    pub spine_y: [f32; 8],
    pub spine_z: [f32; 8],
    /// Continuous 3D depth coordinate: `0.0` = deepest background (small/hazy), `1.0` = closest foreground glass (large/vivid).
    pub z: f32,
    /// Continuous 3D depth velocity (units/s).
    pub vz: f32,
    /// Target depth plane this fish is currently swimming toward (`0.0..=1.0`).
    pub preferred_z: f32,
    /// Meals consumed by this individual fish (unlocks cozy maturity & shiny shimmer).
    pub meals_eaten: u16,
    /// Rare shimmering pearl/gold variant.
    pub is_shiny: bool,
    pub species: FishSpecies,
    pub color_idx: usize,
    pub bob_phase: f32,
    pub bob_freq: f32,
    pub bob_amp: f32,
    pub wander_timer: f32,
    pub preferred_dir_x: f32,
    pub preferred_y: f32,
    pub anim_timer: f32,
    pub anim_frame: usize,
    pub eating_timer: f32,
    pub panic_timer: f32,
    pub bubble_cooldown: f32,
}

/// Floating ASCII text effect (`*chomp*`, `*crunch*`, `gulp`, `yum`, `*shiny!*`, `*CHOMP!*`).
#[derive(Debug, Clone)]
pub struct EatPopup {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub sway_phase: f32,
    pub text: &'static str,
    pub age: f32,
    pub max_age: f32,
    /// Optional fish index to track smoothly above the fish (used for `*shiny!*`).
    pub follow_fish: Option<usize>,
    /// Optional custom RGB color (used for dramatic crimson shark bite popups).
    pub color_override: Option<Rgb>,
}

/// Expanding translucent ASCII water ripple spawned when clicking desktop to drop food.
#[derive(Debug, Clone)]
pub struct WaterRipple {
    pub x: f32,
    pub y: f32,
    pub age: f32,
    pub max_age: f32,
}

/// Visual kind for transient ASCII particles spawned when a shark catches a fish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiteParticleKind {
    Spark,
    Splash,
    Bone,
}

/// Transient ASCII impact particle spawned when the shark catches & eats a fish.
#[derive(Debug, Clone)]
pub struct BiteParticle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub sway_phase: f32,
    pub glyph: &'static str,
    pub kind: BiteParticleKind,
    pub age: f32,
    pub max_age: f32,
    pub scale_idx: usize,
}

/// Hunting state machine for the patrolling ASCII shark predator.
#[derive(Debug, Clone, Copy)]
pub enum PredatorState {
    Patrol { scan_cooldown: f32 },
    Stalk { target_idx: usize, timer: f32 },
    Chase { target_idx: usize, timer: f32 },
    Cooldown(f32),
}

/// Multi-line ASCII predator shark that patrols, stalks, and lunges at fish schools.
#[derive(Debug, Clone)]
pub struct Predator {
    pub variant: SharkVariant,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub facing_right: bool,
    pub turn_visual: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub swim_phase: f32,
    pub spine_x: [f32; 10],
    pub spine_y: [f32; 10],
    pub spine_z: [f32; 10],
    pub z: f32,
    pub vz: f32,
    pub preferred_z: f32,
    pub enraged_timer: f32,
    pub bite_timer: f32,
    /// Appetite level in `[0.0, 1.0]`; builds up over time and drops after catching prey.
    pub hunger: f32,
    /// True when closing in for a strike so the shark opens its jaws before snapping.
    pub jaws_open: bool,
    pub preferred_dir_x: f32,
    pub preferred_y: f32,
    pub bob_phase: f32,
    pub anim_timer: f32,
    pub anim_frame: usize,
    pub bubble_cooldown: f32,
    pub state: PredatorState,
}

impl Predator {
    pub(super) fn is_stalking(&self) -> bool {
        matches!(self.state, PredatorState::Stalk { .. })
    }

    pub(super) fn is_lunging(&self) -> bool {
        matches!(self.state, PredatorState::Chase { .. })
    }

    pub(super) fn is_biting(&self) -> bool {
        self.bite_timer > 0.0
    }

    /// Physical spine length (px) matching the compact 24-column 5-line shark silhouette
    /// capped at mid font scale (`0..=2`).
    pub fn body_length(&self) -> f32 {
        (5.5 + self.z * 2.8) * 22.5 * self.variant.profile().length_scale
    }

    /// Rendered world-space center of the serrated jaws (`/VVV\` + `\^^^/`, rows 3-4 of the 5-line sprite).
    pub fn mouth_pos(&self) -> (f32, f32) {
        let len = self.body_length();
        let mouth_x = self.x + self.yaw.cos() * (len * 0.42);
        let bob_y = self.bob_phase.sin() * (3.0 + self.z * 2.5);
        // 5-line sharks render at scale 0..=2 (~10..16px cell height); rows 3-4 sit at row_offset 1.0..2.0
        // and emit_3d_spine_sprite subtracts 0.5*char_ch, placing jaw center at ~1.05*char_ch below spine center.
        let approx_ch = 10.0 + self.z.clamp(0.0, 1.0) * 6.0;
        let scale_factor =
            (0.58 + self.z * 0.52) * self.variant.profile().length_scale.clamp(0.88, 1.16);
        let pitch_y = 0.84 * self.pitch * (6.5 * scale_factor);
        let mouth_y = self.y + bob_y + 1.05 * approx_ch + pitch_y;
        (mouth_x, mouth_y)
    }

    pub(super) fn sprite_for_dir(&self, visual_right: bool) -> &'static [&'static str] {
        self.variant.sprite(
            visual_right,
            self.is_lunging(),
            self.jaws_open,
            self.is_biting(),
            self.anim_frame,
        )
    }
}

/// Pulsing, drifting 3D bioluminescent ASCII jellyfish with trailing physics tentacles.
#[derive(Debug, Clone)]
pub struct Jellyfish {
    pub variant: JellyfishVariant,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub preferred_y: f32,
    pub preferred_z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub tilt: f32,
    pub target_tilt: f32,
    pub tilt_timer: f32,
    pub pause_timer: f32,
    pub pulse_phase: f32,
    pub pulse_freq: f32,
    pub drift_phase: f32,
    pub ripple_timer: f32,
    pub trail_x: [f32; MAX_TENTACLE_SEGMENTS],
    pub trail_y: [f32; MAX_TENTACLE_SEGMENTS],
}

/// Screen-space work-area rectangle of one display contributing to the shared aquarium tank.
#[derive(Debug, Clone, Copy)]
pub struct ViewportRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl ViewportRect {
    pub fn width(self) -> f32 {
        (self.right - self.left).max(320.0)
    }

    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(240.0)
    }
}

/// Rising water bubble (`·`, `°`, `◦`, `○`).
#[derive(Debug, Clone)]
pub struct Bubble {
    pub x: f32,
    pub y: f32,
    pub vy: f32,
    pub wobble_phase: f32,
    pub age: f32,
    pub max_age: f32,
}

/// Sinking interactive fish food pellet (`*`, `.`).
#[derive(Debug, Clone)]
pub struct FoodPellet {
    pub x: f32,
    pub y: f32,
    pub vy: f32,
    pub sway_phase: f32,
    pub age: f32,
    pub settled_time: f32,
    pub eaten: bool,
}

/// Large ASCII alert whale towing a message banner `[ ><====> | <message> ]`.
#[derive(Debug, Clone)]
pub struct AlertWhale {
    pub x: f32,
    pub y: f32,
    pub speed: f32,
    pub bob_phase: f32,
    pub anim_timer: f32,
    pub anim_frame: usize,
    pub bubble_timer: f32,
    pub mood: AlertMood,
    pub banner_line: String,
    pub total_chars: usize,
}

impl AlertWhale {
    const BODY_PREFIX_LEN: usize = 20;

    pub(super) fn new(message: &str, mood: AlertMood, start_x: f32, lane_y: f32) -> Self {
        let sanitized = sanitize_alert_message(message);
        let badge = match mood {
            AlertMood::Celebration => "OK",
            AlertMood::Error => "ERR",
            AlertMood::Break => "BREAK",
            AlertMood::Normal => "><====>",
        };
        let banner_line = format!("---[ {} | {} ]", badge, sanitized);
        let total_chars = Self::BODY_PREFIX_LEN + banner_line.chars().count() + 4;
        Self {
            x: start_x,
            y: lane_y,
            speed: 145.0,
            bob_phase: 0.0,
            anim_timer: 0.0,
            anim_frame: 0,
            bubble_timer: 0.0,
            mood,
            banner_line,
            total_chars,
        }
    }
}

/// Detect developer alert mood and strip optional `ok:` / `err:` / `break:` prefix.
pub fn parse_alert_mood(raw: &str) -> (AlertMood, &str) {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = strip_prefix_ci(trimmed, &lower, &["ok:", "pass:", "success:"]) {
        return (AlertMood::Celebration, rest.trim());
    }
    if let Some(rest) = strip_prefix_ci(trimmed, &lower, &["err:", "error:", "fail:", "failed:"]) {
        return (AlertMood::Error, rest.trim());
    }
    if let Some(rest) = strip_prefix_ci(trimmed, &lower, &["break:", "pomodoro:", "rest:"]) {
        return (AlertMood::Break, rest.trim());
    }
    if lower.contains("failed") || lower.contains("error") || lower.contains("panic") {
        return (AlertMood::Error, trimmed);
    }
    if lower.contains("passed") || lower.contains("succeeded") || lower.contains("build done") {
        return (AlertMood::Celebration, trimmed);
    }
    (AlertMood::Normal, trimmed)
}

fn strip_prefix_ci<'a>(orig: &'a str, lower: &str, prefixes: &[&str]) -> Option<&'a str> {
    for p in prefixes {
        if lower.starts_with(p) {
            return Some(&orig[p.len()..]);
        }
    }
    None
}

/// Sanitize incoming IPC alert text (strip control characters, clamp length).
pub fn sanitize_alert_message(raw: &str) -> String {
    const MAX_LEN: usize = 96;
    let mut out = String::with_capacity(raw.len().min(MAX_LEN));
    let mut prev_space = false;

    for ch in raw.chars() {
        let cleaned = if ch.is_control() { ' ' } else { ch };
        if cleaned == ' ' {
            if !out.is_empty() && !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(cleaned);
            prev_space = false;
        }
        if out.chars().count() >= MAX_LEN {
            break;
        }
    }

    let trimmed = out.trim();
    if trimmed.is_empty() {
        "Alert!".to_string()
    } else if raw.trim().chars().count() > MAX_LEN {
        format!("{}...", trimmed.trim_end())
    } else {
        trimmed.to_string()
    }
}
