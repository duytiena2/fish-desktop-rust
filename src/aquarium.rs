//! Pure ASCII Aquarium simulation engine (zero Win32 dependencies).
//!
//! Responsibilities:
//! - Theme palettes (Matrix Green, Amber Terminal, Ocean Cyan)
//! - Multi-line & single-line animated ASCII species (fish, jellyfish, bubbles, food, alert whale)
//! - Smooth steering physics: wandering, soft boundary turnaround, sine-wave bobbing,
//!   boids-inspired schooling/avoidance, and food-seeking/consumption
//! - Zero-allocation draw emission via callback for minimal RAM & CPU overhead

#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

pub use crate::species::Rgb;
use crate::jellyfish::{JellyfishSteerContext, JellyfishVariant, MAX_TENTACLE_SEGMENTS};
use crate::sharks::{SharkMode, SharkVariant};
use crate::species::{classify_glyph_role, ColorRole, FishSpecies, SpeciesColors, SwimContext};
use crate::wildlife::Plankton;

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
                tint: (1.0 + 0.08 * dusk - 0.14 * t, 1.0 - 0.08 * t, 1.0 - 0.18 * dusk + 0.06 * t),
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
}

impl Theme {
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
            },
        }
    }
}

/// Fast zero-dependency XorShift64 pseudo-random number generator.
#[derive(Debug, Clone)]
struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    fn next_f32(&mut self) -> f32 {
        // 24 bits of mantissa precision in [0.0, 1.0)
        ((self.next_u64() >> 40) as f32) * (1.0 / 16_777_216.0)
    }

    fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }

    fn range_usize(&mut self, min: usize, max_exclusive: usize) -> usize {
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

/// Floating ASCII text effect (`*chomp*`, `*crunch*`, `gulp`, `yum`, `*shiny!*`, `*CHOMP!*`) when a fish or shark eats.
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

/// Visual kind for transient ASCII particles spawned when a shark catches a fish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiteParticleKind {
    /// Vivid radial burst sparks / crimson droplets exploding from the bite point.
    Spark,
    /// Expanding water shockwave & foam ring around the impact.
    Splash,
    /// Tiny sinking ASCII fishbone relic (`>x<`, `x-‹`) drifting gently downward.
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
    /// Stealthy approach from behind/below prey while matching 3D depth before striking.
    Stalk { target_idx: usize, timer: f32 },
    /// High-speed predictive intercept lunge with jaws opening at strike range.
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
    fn is_stalking(&self) -> bool {
        matches!(self.state, PredatorState::Stalk { .. })
    }

    fn is_lunging(&self) -> bool {
        matches!(self.state, PredatorState::Chase { .. })
    }

    fn is_biting(&self) -> bool {
        self.bite_timer > 0.0
    }

    /// Physical spine length (px) matching the compact 24-column 5-line shark silhouette
    /// capped at mid font scale (`0..=2`) so it looks sleek and proportional alongside smaller reef fish.
    pub fn body_length(&self) -> f32 {
        (5.5 + self.z * 2.8) * 22.5 * self.variant.profile().length_scale
    }

    /// Exact rendered world-space center of the serrated jaws (`/VVV\` + `\^^^/`, rows 5-6).
    pub fn mouth_pos(&self) -> (f32, f32) {
        let len = self.body_length();
        let mouth_x = self.x + self.yaw.cos() * (len * 0.42);
        let bob_y = self.bob_phase.sin() * (3.0 + self.z * 2.5);
        let approx_ch = 9.0 + self.z * 9.0;
        let scale_factor = (0.58 + self.z * 0.52)
            * self.variant.profile().length_scale.clamp(0.88, 1.16);
        let pitch_y = 0.84 * self.pitch * (8.5 * scale_factor);
        let mouth_y = self.y + bob_y + 2.35 * approx_ch + pitch_y;
        (mouth_x, mouth_y)
    }

    fn sprite_for_dir(&self, visual_right: bool) -> &'static [&'static str] {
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

    fn new(message: &str, mood: AlertMood, start_x: f32, lane_y: f32) -> Self {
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

/// Primary simulation container holding one unified aquarium spanning all active monitors.
pub struct Aquarium {
    viewports: Vec<ViewportRect>,
    world_left: f32,
    world_top: f32,
    world_right: f32,
    world_bottom: f32,
    time: f32,
    theme: Theme,
    tank_style: TankStyle,
    rng: Rng,
    fishes: Vec<Fish>,
    predators: Vec<Predator>,
    predator_enabled: bool,
    shark_mode: SharkMode,
    jellyfishes: Vec<Jellyfish>,
    jellyfish_enabled: bool,
    planktons: Vec<Plankton>,
    bubbles: Vec<Bubble>,
    foods: Vec<FoodPellet>,
    eat_popups: Vec<EatPopup>,
    bite_particles: Vec<BiteParticle>,
    respawn_queue: Vec<(FishSpecies, f32)>,
    shark_meals_eaten: u32,
    active_whales: Vec<AlertWhale>,
    pending_alerts: VecDeque<(AlertMood, String)>,
    ambient_bubble_timer: f32,
    day_night_mode: DayNightMode,
    local_hour: f32,
    cursor_interact: bool,
    desktop_cursor: Option<(f32, f32)>,
    pomodoro_enabled: bool,
    pomodoro_elapsed: f32,
    celebration_timer: f32,
    total_meals_fed: u64,
}

const MAX_FISHES: usize = 80;
const MAX_BUBBLES: usize = 96;
const MAX_FOOD_PELLETS: usize = 64;
const MAX_EAT_POPUPS: usize = 24;
const MAX_BITE_PARTICLES: usize = 56;
const MAX_ACTIVE_WHALES: usize = 2;
const POMODORO_INTERVAL_SECS: f32 = 45.0 * 60.0;
/// Virtual tank depth in pixels used to convert normalized `z` (`0.0..1.0`) to metric 3D distance.
const TANK_DEPTH_PX: f32 = 260.0;

impl Aquarium {
    #[cfg(test)]
    pub fn new(width: f32, height: f32, seed: u64) -> Self {
        Self::new_with_viewports(
            vec![ViewportRect {
                left: 0.0,
                top: 0.0,
                right: width.max(320.0),
                bottom: height.max(240.0),
            }],
            seed,
        )
    }

    pub fn new_with_viewports(viewports: Vec<ViewportRect>, seed: u64) -> Self {
        let normalized = normalize_viewports(viewports);
        let (wl, wt, wr, wb) = compute_world_bounds(&normalized);
        let mut aq = Self {
            viewports: normalized,
            world_left: wl,
            world_top: wt,
            world_right: wr,
            world_bottom: wb,
            time: 0.0,
            theme: Theme::OceanCyan,
            tank_style: TankStyle::FullEcosystem,
            rng: Rng::new(seed),
            fishes: Vec::with_capacity(48),
            predators: Vec::with_capacity(3),
            predator_enabled: true,
            shark_mode: SharkMode::Mixed,
            jellyfishes: Vec::with_capacity(6),
            jellyfish_enabled: true,
            planktons: Vec::with_capacity(32),
            bubbles: Vec::with_capacity(48),
            foods: Vec::with_capacity(32),
            eat_popups: Vec::with_capacity(MAX_EAT_POPUPS),
            bite_particles: Vec::with_capacity(MAX_BITE_PARTICLES),
            respawn_queue: Vec::with_capacity(8),
            shark_meals_eaten: 0,
            active_whales: Vec::with_capacity(MAX_ACTIVE_WHALES),
            pending_alerts: VecDeque::new(),
            ambient_bubble_timer: 0.0,
            day_night_mode: DayNightMode::Auto,
            local_hour: 13.0,
            cursor_interact: true,
            desktop_cursor: None,
            pomodoro_enabled: false,
            pomodoro_elapsed: 0.0,
            celebration_timer: 0.0,
            total_meals_fed: 0,
        };
        aq.populate_initial_scene();
        aq
    }

    /// Resize/expand/shrink the shared aquarium when monitors are toggled or reconfigured.
    pub fn reconfigure_viewports(&mut self, viewports: Vec<ViewportRect>) {
        self.viewports = normalize_viewports(viewports);
        let (wl, wt, wr, wb) = compute_world_bounds(&self.viewports);
        self.world_left = wl;
        self.world_top = wt;
        self.world_right = wr;
        self.world_bottom = wb;

        // Clamp existing entities into the updated world bounds
        for fish in &mut self.fishes {
            fish.x = fish.x.clamp(wl + 32.0, wr - 32.0);
            let (vt, vb) = vertical_bounds_in(&self.viewports, fish.x);
            fish.y = fish.y.clamp(vt + 32.0, (vb - 64.0).max(vt + 48.0));
            fish.preferred_y = fish.preferred_y.clamp(vt + 48.0, (vb - 90.0).max(vt + 64.0));
        }
        for pred in &mut self.predators {
            pred.x = pred.x.clamp(wl + 48.0, wr - 48.0);
            let (vt, vb) = vertical_bounds_in(&self.viewports, pred.x);
            pred.y = pred.y.clamp(vt + 48.0, (vb - 80.0).max(vt + 64.0));
            pred.preferred_y = pred.preferred_y.clamp(vt + 64.0, (vb - 110.0).max(vt + 80.0));
        }
        for jelly in &mut self.jellyfishes {
            let old_x = jelly.x;
            let old_y = jelly.y;
            jelly.x = jelly.x.clamp(wl + 48.0, wr - 64.0);
            let (vt, vb) = vertical_bounds_in(&self.viewports, jelly.x);
            let min_y = vt + 52.0;
            let max_y = (vb - 140.0).max(min_y + 80.0);
            jelly.y = jelly.y.clamp(min_y, max_y);
            jelly.preferred_y = jelly.preferred_y.clamp(min_y, max_y);
            let dx = jelly.x - old_x;
            let dy = jelly.y - old_y;
            if dx.abs() > 1.0 || dy.abs() > 1.0 {
                for k in 0..MAX_TENTACLE_SEGMENTS {
                    jelly.trail_x[k] = jelly.x;
                    jelly.trail_y[k] = jelly.y + (k as f32) * 8.0;
                }
            }
        }
        if self.jellyfish_enabled && self.jellyfishes.is_empty() {
            self.populate_jellyfishes();
        }
        self.rebuild_planktons();
        self.sync_population_to_tank_size();
    }

    fn total_width(&self) -> f32 {
        (self.world_right - self.world_left).max(320.0)
    }

    /// Return `(top, bottom)` valid screen Y range at world horizontal coordinate `x`.
    fn vertical_bounds_at(&self, x: f32) -> (f32, f32) {
        vertical_bounds_in(&self.viewports, x)
    }

    /// Vertical lane range visible across all monitors (for seamless whale banner crossing).
    fn whale_vertical_range(&self) -> (f32, f32) {
        let mut common_top = f32::NEG_INFINITY;
        let mut common_bottom = f32::INFINITY;
        for vp in &self.viewports {
            common_top = common_top.max(vp.top);
            common_bottom = common_bottom.min(vp.bottom);
        }
        if common_bottom - common_top >= 260.0 {
            (common_top, common_bottom)
        } else {
            (self.viewports[0].top, self.viewports[0].bottom)
        }
    }

    fn populate_initial_scene(&mut self) {
        let mon_count = self.viewports.len().max(1);

        // Spawn schools & reef fish distributed across the full 3D depth volume (`z` in `0.0..1.0`)
        for vp_idx in 0..mon_count {
            let vp = self.viewports[vp_idx];
            // Distant background Minnow school + mid-depth Tetra school (both swim through 3D Z smoothly!)
            self.spawn_school_in_viewport(vp, FishSpecies::Minnow, 7, 0.28, 0.36, 0.14);
            self.spawn_school_in_viewport(vp, FishSpecies::StarTetra, 5, 0.72, 0.56, 0.52);

            let layered_species = [
                (FishSpecies::Classic, 0.15_f32),    // starts far in background
                (FishSpecies::ReefTang, 0.30_f32),   // mid-far depth
                (FishSpecies::Angelfish, 0.52_f32),  // center depth
                (FishSpecies::Classic, 0.88_f32),    // near foreground glass
                (FishSpecies::FancyKoi, 0.92_f32),   // large foreground Kohaku Koi
                (FishSpecies::Betta, 0.94_f32),      // large foreground silk-tail Betta
            ];
            for (species, start_z) in layered_species {
                self.spawn_fish_in_viewport_z(vp, species, Some(start_z));
            }
        }

        if self.jellyfish_enabled {
            self.populate_jellyfishes();
        }

        if self.predator_enabled {
            let desired_sharks = if self.total_width() >= 3400.0 { 2 } else { 1 };
            for i in 0..desired_sharks {
                self.spawn_predator_at_ratio(if desired_sharks == 1 {
                    0.5
                } else {
                    0.25 + 0.5 * i as f32
                });
            }
        }

        self.rebuild_planktons();
    }

    fn populate_jellyfishes(&mut self) {
        self.jellyfishes.clear();
        let mon_count = self.viewports.len().max(1);
        let variant_start = self.rng.range_usize(0, JellyfishVariant::ALL.len());
        let mut spawned = 0usize;

        for vp_idx in 0..mon_count {
            let vp = self.viewports[vp_idx];
            for j in 0..2 {
                if self.jellyfishes.len() >= 4 {
                    return;
                }
                let variant =
                    JellyfishVariant::ALL[(variant_start + spawned) % JellyfishVariant::ALL.len()];
                let jprof = variant.profile();
                let x = (vp.left
                    + vp.width() * (0.24 + 0.50 * j as f32)
                    + self.rng.range_f32(-50.0, 50.0))
                .clamp(vp.left + 48.0, (vp.right - 64.0).max(vp.left + 56.0));
                let min_y = vp.top + 52.0;
                let max_y = (vp.bottom - 140.0).max(min_y + 80.0);
                let band_h = (max_y - min_y).max(40.0);
                let band_top = min_y + band_h * jprof.depth_band.0;
                let band_bot = (min_y + band_h * jprof.depth_band.1).max(band_top + 32.0);
                let y = self.rng.range_f32(band_top, band_bot);
                let preferred_y = self.rng.range_f32(band_top, band_bot);
                let z = self
                    .rng
                    .range_f32(jprof.preferred_z_range.0, jprof.preferred_z_range.1);
                let init_tilt = self
                    .rng
                    .range_f32(-jprof.max_tilt * 0.65, jprof.max_tilt * 0.65);
                let mut trail_x = [x; MAX_TENTACLE_SEGMENTS];
                let mut trail_y = [y; MAX_TENTACLE_SEGMENTS];
                let seg_gap = 6.5 + z * 3.5;
                for k in 1..MAX_TENTACLE_SEGMENTS {
                    trail_x[k] = x;
                    trail_y[k] = y + (k as f32) * seg_gap;
                }
                self.jellyfishes.push(Jellyfish {
                    variant,
                    x,
                    y,
                    z,
                    preferred_y,
                    preferred_z: z,
                    vx: self.rng.range_f32(-10.0, 10.0),
                    vy: self.rng.range_f32(-4.0, 6.0),
                    vz: 0.0,
                    tilt: init_tilt,
                    target_tilt: init_tilt,
                    tilt_timer: self
                        .rng
                        .range_f32(jprof.wander_interval.0, jprof.wander_interval.1),
                    pause_timer: 0.0,
                    pulse_phase: self.rng.range_f32(0.0, TAU),
                    pulse_freq: self
                        .rng
                        .range_f32(jprof.pulse_freq_range.0, jprof.pulse_freq_range.1),
                    drift_phase: self.rng.range_f32(0.0, TAU),
                    ripple_timer: 0.0,
                    trail_x,
                    trail_y,
                });
                spawned += 1;
            }
        }
    }

    pub fn set_jellyfish_enabled(&mut self, enabled: bool) {
        self.jellyfish_enabled = enabled;
        if enabled {
            if self.jellyfishes.is_empty() {
                self.populate_jellyfishes();
            }
        } else {
            self.jellyfishes.clear();
        }
    }

    fn sync_population_to_tank_size(&mut self) {
        let target_fish = (self.viewports.len() * 16).clamp(16, 48);
        while self.fishes.len() < target_fish {
            self.spawn_random_fish();
        }
        if self.predator_enabled {
            let desired_sharks = if self.total_width() >= 3400.0 { 2 } else { 1 };
            while self.predators.len() < desired_sharks {
                self.spawn_predator_at_ratio(0.5);
            }
            self.predators.truncate(desired_sharks);
        }
    }

    fn spawn_school_in_viewport(
        &mut self,
        vp: ViewportRect,
        species: FishSpecies,
        count: usize,
        rel_x: f32,
        rel_y: f32,
        center_z: f32,
    ) {
        let profile = species.profile();
        let facing_right = (self.rng.next_u64() & 1) == 0;
        let dir = if facing_right { 1.0 } else { -1.0 };
        let center_x = (vp.left + vp.width() * rel_x).clamp(vp.left + 90.0, vp.right - 90.0);
        let depth_ratio = rel_y.clamp(profile.depth_min, profile.depth_max);
        let center_y =
            (vp.top + vp.height() * depth_ratio).clamp(vp.top + 80.0, vp.bottom - 130.0);
        let school_color = self.rng.range_usize(0, 4);

        for _ in 0..count {
            if self.fishes.len() >= MAX_FISHES {
                break;
            }
            let speed = profile.base_speed * self.rng.range_f32(0.92, 1.12);
            let x = (center_x + self.rng.range_f32(-75.0, 75.0))
                .clamp(vp.left + 48.0, vp.right - 64.0);
            let y = (center_y + self.rng.range_f32(-48.0, 48.0))
                .clamp(vp.top + 48.0, vp.bottom - 100.0);
            let z = (center_z + self.rng.range_f32(-0.10, 0.10)).clamp(0.04, 0.96);

            let is_shiny = self.rng.next_f32() < 0.06;

            let init_yaw = if facing_right { 0.0_f32 } else { PI };
            let seg_len = fish_body_length_px(species, z) / 7.0;
            let mut spine_x = [x; 8];
            for k in 1..8 {
                spine_x[k] = x - dir * seg_len * (k as f32);
            }

            self.fishes.push(Fish {
                x,
                y,
                vx: dir * speed,
                vy: self.rng.range_f32(-6.0, 6.0),
                facing_right,
                turn_visual: dir,
                turn_cooldown: 0.0,
                yaw: init_yaw,
                pitch: 0.0,
                swim_phase: self.rng.range_f32(0.0, TAU),
                spine_x,
                spine_y: [y; 8],
                spine_z: [z; 8],
                z,
                vz: 0.0,
                preferred_z: center_z.clamp(0.08, 0.92),
                meals_eaten: 0,
                is_shiny,
                species,
                color_idx: school_color,
                bob_phase: self.rng.range_f32(0.0, TAU),
                bob_freq: self.rng.range_f32(profile.bob_freq.0, profile.bob_freq.1),
                bob_amp: self.rng.range_f32(profile.bob_amp.0, profile.bob_amp.1),
                wander_timer: self
                    .rng
                    .range_f32(profile.wander_interval.0, profile.wander_interval.1),
                preferred_dir_x: dir,
                preferred_y: center_y,
                anim_timer: 0.0,
                anim_frame: 0,
                eating_timer: 0.0,
                panic_timer: 0.0,
                bubble_cooldown: self.rng.range_f32(4.0, 14.0),
            });
        }
    }

    fn pick_next_shark_variant(&mut self) -> SharkVariant {
        match self.shark_mode {
            SharkMode::Single(v) => v,
            SharkMode::Mixed => {
                // Pick a variant not already swimming in the tank when possible
                let start = self.rng.range_usize(0, SharkVariant::ALL.len());
                for offset in 0..SharkVariant::ALL.len() {
                    let candidate = SharkVariant::ALL[(start + offset) % SharkVariant::ALL.len()];
                    if !self.predators.iter().any(|p| p.variant == candidate) {
                        return candidate;
                    }
                }
                SharkVariant::ALL[start]
            }
        }
    }

    fn spawn_predator_at_ratio(&mut self, ratio_x: f32) {
        let variant = self.pick_next_shark_variant();
        let sprof = variant.profile();
        let facing_right = (self.rng.next_u64() & 1) == 0;
        let dir = if facing_right { 1.0 } else { -1.0 };
        let x = (self.world_left + self.total_width() * ratio_x)
            .clamp(self.world_left + 120.0, self.world_right - 120.0);
        let (vt, vb) = self.vertical_bounds_at(x);
        let y = self.rng.range_f32(vt + 90.0, (vb - 160.0).max(vt + 120.0));
        let init_yaw = if facing_right { 0.0_f32 } else { PI };
        let seg_len = ((5.5 + 0.55 * 2.8) * 22.5 * sprof.length_scale) / 9.0;
        let mut spine_x = [x; 10];
        for k in 1..10 {
            spine_x[k] = x - dir * seg_len * (k as f32);
        }
        self.predators.push(Predator {
            variant,
            x,
            y,
            vx: dir * sprof.patrol_speed,
            vy: 0.0,
            facing_right,
            turn_visual: dir,
            yaw: init_yaw,
            pitch: 0.0,
            swim_phase: self.rng.range_f32(0.0, TAU),
            spine_x,
            spine_y: [y; 10],
            spine_z: [0.55; 10],
            z: 0.55,
            vz: 0.0,
            preferred_z: 0.55,
            enraged_timer: 0.0,
            bite_timer: 0.0,
            hunger: self.rng.range_f32(0.55, 0.85),
            jaws_open: false,
            preferred_dir_x: dir,
            preferred_y: y,
            bob_phase: self.rng.range_f32(0.0, TAU),
            anim_timer: 0.0,
            anim_frame: 0,
            bubble_cooldown: self.rng.range_f32(2.0, 5.0),
            state: PredatorState::Patrol {
                scan_cooldown: self.rng.range_f32(2.5, 5.5),
            },
        });
    }

    pub fn set_shark_mode(&mut self, mode: SharkMode) {
        self.shark_mode = mode;
        match mode {
            SharkMode::Single(v) => {
                for pred in &mut self.predators {
                    pred.variant = v;
                }
            }
            SharkMode::Mixed => {
                let start = self.rng.range_usize(0, SharkVariant::ALL.len());
                for (i, pred) in self.predators.iter_mut().enumerate() {
                    pred.variant = SharkVariant::ALL[(start + i) % SharkVariant::ALL.len()];
                }
            }
        }
    }

    pub fn cycle_shark_variant(&mut self) {
        if !self.predator_enabled {
            self.set_predator_enabled(true);
        }
        if self.predators.is_empty() {
            self.spawn_predator_at_ratio(0.5);
            return;
        }
        for pred in &mut self.predators {
            pred.variant = pred.variant.next();
        }
        if self.predators.len() == 1 {
            self.shark_mode = SharkMode::Single(self.predators[0].variant);
        }
    }

    pub fn spawn_extra_shark(&mut self) {
        const MAX_SHARKS: usize = 3;
        self.predator_enabled = true;
        if self.predators.len() >= MAX_SHARKS {
            // Rotate variants when already at pack cap so the user sees fresh species
            for pred in &mut self.predators {
                pred.variant = pred.variant.next();
            }
            return;
        }
        let ratio = match self.predators.len() {
            0 => 0.5,
            1 => 0.25,
            _ => 0.78,
        };
        self.spawn_predator_at_ratio(ratio);
    }

    pub fn set_predator_enabled(&mut self, enabled: bool) {
        self.predator_enabled = enabled;
        if enabled {
            let desired_sharks = if self.total_width() >= 3400.0 { 2 } else { 1 };
            while self.predators.len() < desired_sharks {
                let ratio = if desired_sharks == 1 {
                    0.5
                } else {
                    0.25 + 0.5 * self.predators.len() as f32
                };
                self.spawn_predator_at_ratio(ratio);
            }
        } else {
            self.predators.clear();
        }
    }

    fn rebuild_planktons(&mut self) {
        self.planktons.clear();
        for &vp in &self.viewports {
            // Lightweight ambient plankton motes showing gentle ocean current
            let mote_count = ((vp.width() / 120.0) as usize).clamp(8, 18);
            for _ in 0..mote_count {
                if self.planktons.len() >= 36 {
                    break;
                }
                self.planktons.push(Plankton {
                    x: self.rng.range_f32(vp.left + 12.0, vp.right - 12.0),
                    y: self.rng.range_f32(vp.top + 30.0, (vp.bottom - 50.0).max(vp.top + 60.0)),
                    vx: self.rng.range_f32(5.5, 13.5),
                    drift_phase: self.rng.range_f32(0.0, TAU),
                    depth_layer: self.rng.range_usize(0, 3) as u8,
                    bright: (self.rng.next_u64() & 3) == 0,
                });
            }
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    pub fn set_tank_style(&mut self, style: TankStyle) {
        self.tank_style = style;
    }

    pub fn set_day_night_mode(&mut self, mode: DayNightMode) {
        self.day_night_mode = mode;
    }

    pub fn set_local_hour(&mut self, hour: f32) {
        self.local_hour = hour.rem_euclid(24.0);
    }

    pub fn set_cursor_interact(&mut self, enabled: bool) {
        self.cursor_interact = enabled;
        if !enabled {
            self.desktop_cursor = None;
        }
    }

    pub fn set_desktop_cursor(&mut self, pos: Option<(f32, f32)>) {
        if self.cursor_interact {
            self.desktop_cursor = pos;
        } else {
            self.desktop_cursor = None;
        }
    }

    pub fn set_pomodoro_enabled(&mut self, enabled: bool) {
        self.pomodoro_enabled = enabled;
        self.pomodoro_elapsed = 0.0;
    }

    pub fn set_total_meals_fed(&mut self, count: u64) {
        self.total_meals_fed = count;
    }

    pub fn total_meals_fed(&self) -> u64 {
        self.total_meals_fed
    }

    fn pick_visible_species(&mut self) -> FishSpecies {
        let mut pool = [FishSpecies::Classic; 7];
        let mut len = 0usize;
        for &sp in &FishSpecies::ALL {
            if self.tank_style.includes_species(sp) {
                pool[len] = sp;
                len += 1;
            }
        }
        if len == 0 {
            FishSpecies::FancyKoi
        } else {
            pool[self.rng.range_usize(0, len)]
        }
    }

    fn remove_fish_at(&mut self, remove_idx: usize) {
        if remove_idx >= self.fishes.len() {
            return;
        }
        self.fishes.remove(remove_idx);
        for p in &mut self.eat_popups {
            p.follow_fish = match p.follow_fish {
                Some(idx) if idx == remove_idx => None,
                Some(idx) if idx > remove_idx => Some(idx - 1),
                other => other,
            };
        }
        for pred in &mut self.predators {
            match pred.state {
                PredatorState::Stalk { target_idx, timer } => {
                    if target_idx == remove_idx {
                        pred.state = PredatorState::Patrol { scan_cooldown: 1.2 };
                    } else if target_idx > remove_idx {
                        pred.state = PredatorState::Stalk {
                            target_idx: target_idx - 1,
                            timer,
                        };
                    }
                }
                PredatorState::Chase { target_idx, timer } => {
                    if target_idx == remove_idx {
                        pred.state = PredatorState::Patrol { scan_cooldown: 1.4 };
                    } else if target_idx > remove_idx {
                        pred.state = PredatorState::Chase {
                            target_idx: target_idx - 1,
                            timer,
                        };
                    }
                }
                _ => {}
            }
        }
    }

    fn remove_oldest_fish(&mut self) {
        self.remove_fish_at(0);
    }

    pub fn spawn_shiny_fish(&mut self) {
        self.spawn_shiny_fish_near(None);
    }

    fn spawn_shiny_fish_near(&mut self, anchor: Option<(f32, f32)>) {
        if self.fishes.len() >= MAX_FISHES {
            self.remove_oldest_fish();
        }
        let vp = if let Some((ax, _)) = anchor {
            self.viewports
                .iter()
                .copied()
                .find(|v| ax >= v.left && ax <= v.right)
                .unwrap_or(self.viewports[0])
        } else {
            let vp_idx = self.rng.range_usize(0, self.viewports.len());
            self.viewports[vp_idx]
        };
        let species = self.pick_visible_species();
        self.spawn_fish_in_viewport_z(vp, species, Some(0.90));
        let fish_idx = self.fishes.len().saturating_sub(1);
        if let Some(last) = self.fishes.get_mut(fish_idx) {
            last.is_shiny = true;
            last.z = 0.90; // foreground showcase
            last.preferred_z = 0.88;
            if let Some((ax, ay)) = anchor {
                let nx = (ax + self.rng.range_f32(-48.0, 48.0))
                    .clamp(vp.left + 80.0, (vp.right - 100.0).max(vp.left + 100.0));
                let ny = (ay + self.rng.range_f32(-32.0, 32.0))
                    .clamp(vp.top + 56.0, (vp.bottom - 96.0).max(vp.top + 72.0));
                let dir = if last.facing_right { 1.0 } else { -1.0 };
                let seg_len = fish_body_length_px(species, last.z) / 7.0;
                last.x = nx;
                last.y = ny;
                last.preferred_y = ny;
                for k in 0..8 {
                    last.spine_x[k] = nx - dir * seg_len * (k as f32);
                    last.spine_y[k] = ny;
                    last.spine_z[k] = last.z;
                }
            }
            let (fx, fy) = (last.x, last.y);
            self.spawn_eat_popup_tracking(fx, fy, &["*shiny!*"], Some(fish_idx));
        }
    }

    #[cfg(test)]
    pub fn fish_count(&self) -> usize {
        self.fishes.len()
    }

    #[cfg(test)]
    pub fn food_count(&self) -> usize {
        self.foods.len()
    }

    #[cfg(test)]
    pub fn active_whale_count(&self) -> usize {
        self.active_whales.len()
    }

    /// Spawn a new random ASCII fish into a random active monitor of the shared tank.
    pub fn spawn_random_fish(&mut self) {
        if self.fishes.len() >= MAX_FISHES {
            self.remove_oldest_fish();
        }
        let vp_idx = self.rng.range_usize(0, self.viewports.len());
        let vp = self.viewports[vp_idx];
        let species = self.pick_visible_species();
        self.spawn_fish_in_viewport(vp, species);
    }

    fn spawn_fish_in_viewport(&mut self, vp: ViewportRect, species: FishSpecies) {
        self.spawn_fish_in_viewport_z(vp, species, None);
    }

    fn spawn_fish_in_viewport_z(
        &mut self,
        vp: ViewportRect,
        species: FishSpecies,
        forced_z: Option<f32>,
    ) {
        let profile = species.profile();
        let facing_right = (self.rng.next_u64() & 1) == 0;
        let dir = if facing_right { 1.0 } else { -1.0 };
        let speed = profile.base_speed * self.rng.range_f32(0.88, 1.16);
        let top_lim = vp.top + 54.0;
        let bot_lim = (vp.bottom - (vp.height() * 0.12).max(88.0)).max(top_lim + 60.0);
        let band_top = (vp.top + vp.height() * profile.depth_min).clamp(top_lim, bot_lim - 24.0);
        let band_bot = (vp.top + vp.height() * profile.depth_max).clamp(band_top + 24.0, bot_lim);
        let y = self.rng.range_f32(band_top, band_bot);
        let x = self
            .rng
            .range_f32(vp.left + 80.0, (vp.right - 120.0).max(vp.left + 100.0));

        let z = forced_z
            .unwrap_or_else(|| self.rng.range_f32(0.08, 0.94))
            .clamp(0.04, 0.96);
        let is_shiny = self.rng.next_f32() < 0.08;

        let init_yaw = if facing_right { 0.0_f32 } else { PI };
        let seg_len = fish_body_length_px(species, z) / 7.0;
        let mut spine_x = [x; 8];
        for k in 1..8 {
            spine_x[k] = x - dir * seg_len * (k as f32);
        }

        self.fishes.push(Fish {
            x,
            y,
            vx: dir * speed,
            vy: self.rng.range_f32(-6.0, 6.0),
            facing_right,
            turn_visual: dir,
            turn_cooldown: 0.0,
            yaw: init_yaw,
            pitch: 0.0,
            swim_phase: self.rng.range_f32(0.0, TAU),
            spine_x,
            spine_y: [y; 8],
            spine_z: [z; 8],
            z,
            vz: 0.0,
            preferred_z: z,
            meals_eaten: 0,
            is_shiny,
            species,
            color_idx: self.rng.range_usize(0, 4),
            bob_phase: self.rng.range_f32(0.0, TAU),
            bob_freq: self.rng.range_f32(profile.bob_freq.0, profile.bob_freq.1),
            bob_amp: self.rng.range_f32(profile.bob_amp.0, profile.bob_amp.1),
            wander_timer: self
                .rng
                .range_f32(profile.wander_interval.0, profile.wander_interval.1),
            preferred_dir_x: dir,
            preferred_y: y,
            anim_timer: 0.0,
            anim_frame: 0,
            eating_timer: 0.0,
            panic_timer: 0.0,
            bubble_cooldown: self.rng.range_f32(2.5, 9.0),
        });
    }

    /// Drop a cluster of sinking ASCII food pellets near world coordinates `(x, y)`.
    pub fn drop_food_at(&mut self, x: f32, y: f32, count: usize) {
        let clamped_x = x.clamp(self.world_left + 24.0, self.world_right - 24.0);
        let (vt, vb) = self.vertical_bounds_at(clamped_x);
        let clamped_y = y.clamp(vt + 20.0, (vb - 56.0).max(vt + 32.0));
        for _ in 0..count {
            if self.foods.len() >= MAX_FOOD_PELLETS {
                self.foods.remove(0);
            }
            self.foods.push(FoodPellet {
                x: (clamped_x + self.rng.range_f32(-22.0, 22.0))
                    .clamp(self.world_left + 16.0, self.world_right - 16.0),
                y: (clamped_y + self.rng.range_f32(-10.0, 10.0))
                    .clamp(vt + 14.0, (vb - 40.0).max(vt + 24.0)),
                vy: self.rng.range_f32(26.0, 42.0),
                sway_phase: self.rng.range_f32(0.0, TAU),
                age: 0.0,
                settled_time: 0.0,
                eaten: false,
            });
        }
    }

    /// Convenience helper for tray menu "Feed Fish" — sprinkles food on every active monitor.
    pub fn drop_food_from_top(&mut self) {
        let vps = self.viewports.clone();
        for vp in vps {
            let x = vp.left + self.rng.range_f32(vp.width() * 0.25, vp.width() * 0.75);
            let y = vp.top + vp.height() * 0.14;
            self.drop_food_at(x, y, 4);
        }
    }

    /// Enqueue a webhook/CLI alert message (supports `ok:`, `err:`, `break:` dev moods).
    pub fn push_alert(&mut self, message: impl Into<String>) {
        let raw = message.into();
        if raw.trim().is_empty() {
            return;
        }
        let (mood, body) = parse_alert_mood(&raw);
        let text = if body.is_empty() {
            raw.trim().to_string()
        } else {
            body.to_string()
        };

        match mood {
            AlertMood::Break => {}
            AlertMood::Celebration => {
                self.celebration_timer = self.celebration_timer.max(4.5);
                // Burst celebratory bubbles across active monitors
                let vps = self.viewports.clone();
                for vp in vps {
                    for k in 0..4 {
                        let bx = vp.left + vp.width() * (0.2 + 0.2 * k as f32);
                        self.spawn_bubble(bx, vp.bottom - 36.0);
                    }
                }
            }
            AlertMood::Error => {
                for pred in &mut self.predators {
                    pred.enraged_timer = 5.5;
                }
            }
            AlertMood::Normal => {}
        }

        if self.pending_alerts.len() < 16 {
            self.pending_alerts.push_back((mood, text));
        }
        self.try_launch_pending_alerts();
    }

    fn try_launch_pending_alerts(&mut self) {
        let (common_top, common_bottom) = self.whale_vertical_range();
        let common_h = (common_bottom - common_top).max(240.0);
        let lane0 = common_top + (common_h * 0.16).clamp(48.0, 210.0);
        let lane1 = common_top + (common_h * 0.34).clamp(168.0, 360.0);

        while self.active_whales.len() < MAX_ACTIVE_WHALES {
            let Some((mood, msg)) = self.pending_alerts.pop_front() else {
                break;
            };
            let lane_y = if self.active_whales.iter().any(|w| (w.y - lane0).abs() < 80.0) {
                lane1
            } else {
                lane0
            };
            self.active_whales
                .push(AlertWhale::new(&msg, mood, self.world_right + 36.0, lane_y));
        }
    }

    fn spawn_bubble(&mut self, x: f32, y: f32) {
        if self.bubbles.len() >= MAX_BUBBLES {
            return;
        }
        self.bubbles.push(Bubble {
            x,
            y,
            vy: self.rng.range_f32(28.0, 52.0),
            wobble_phase: self.rng.range_f32(0.0, TAU),
            age: 0.0,
            max_age: self.rng.range_f32(6.0, 14.0),
        });
    }

    fn spawn_eat_popup(&mut self, x: f32, y: f32, words: &'static [&'static str]) {
        self.spawn_eat_popup_colored(x, y, words, None, None);
    }

    fn spawn_eat_popup_tracking(
        &mut self,
        x: f32,
        y: f32,
        words: &'static [&'static str],
        follow_fish: Option<usize>,
    ) {
        self.spawn_eat_popup_colored(x, y, words, follow_fish, None);
    }

    fn spawn_eat_popup_colored(
        &mut self,
        x: f32,
        y: f32,
        words: &'static [&'static str],
        follow_fish: Option<usize>,
        color_override: Option<Rgb>,
    ) {
        if words.is_empty() {
            return;
        }
        if self.eat_popups.len() >= MAX_EAT_POPUPS {
            self.eat_popups.remove(0);
        }
        let word = words[self.rng.range_usize(0, words.len())];
        self.eat_popups.push(EatPopup {
            x: if follow_fish.is_some() {
                x
            } else {
                x + self.rng.range_f32(-10.0, 10.0)
            },
            y: y - if follow_fish.is_some() { 24.0 } else { 14.0 },
            vx: if follow_fish.is_some() {
                0.0
            } else {
                self.rng.range_f32(-8.0, 8.0)
            },
            vy: self.rng.range_f32(-26.0, -18.0),
            sway_phase: self.rng.range_f32(0.0, TAU),
            text: word,
            age: 0.0,
            max_age: if follow_fish.is_some() {
                1.6
            } else if color_override.is_some() {
                1.55
            } else {
                self.rng.range_f32(1.05, 1.45)
            },
            follow_fish,
            color_override,
        });
    }

    /// Advance the entire simulation by `dt` seconds.
    pub fn update(&mut self, dt: f32) {
        let dt = dt.clamp(0.001, 0.06);
        self.time += dt;
        if self.celebration_timer > 0.0 {
            self.celebration_timer = (self.celebration_timer - dt).max(0.0);
        }

        self.update_foods(dt);
        self.update_predators(dt);
        self.update_fishes(dt);
        self.update_jellyfishes(dt);
        self.update_planktons(dt);
        self.update_whales(dt);
        self.update_bubbles(dt);
        self.update_bite_particles(dt);
        self.update_eat_popups(dt);
        self.update_respawn_queue(dt);
        self.update_pomodoro(dt);
        self.try_launch_pending_alerts();
    }

    fn update_planktons(&mut self, dt: f32) {
        let wl = self.world_left;
        let wr = self.world_right;
        let time = self.time;
        for m in &mut self.planktons {
            let depth_scale = match m.depth_layer {
                0 => 0.65,
                1 => 1.0,
                _ => 1.25,
            };
            m.x += m.vx * depth_scale * dt;
            m.y += (time * 0.7 + m.drift_phase).sin() * 5.0 * dt;
            if m.x > wr + 16.0 {
                m.x = wl - 12.0;
            }
        }
    }

    fn update_pomodoro(&mut self, dt: f32) {
        if self.pomodoro_enabled {
            self.pomodoro_elapsed += dt;
            if self.pomodoro_elapsed >= POMODORO_INTERVAL_SECS {
                self.pomodoro_elapsed = 0.0;
                self.push_alert("break: 45m passed - rest your eyes & hydrate!");
            }
        }
    }

    fn update_eat_popups(&mut self, dt: f32) {
        let time = self.time;
        for p in &mut self.eat_popups {
            p.age += dt;
            if let Some(fish_idx) = p.follow_fish {
                if let Some(fish) = self.fishes.get(fish_idx) {
                    let wave_depth_scale = 0.62 + fish.z.clamp(0.0, 1.0) * 0.64;
                    let bob_y = (time * fish.bob_freq + fish.bob_phase).sin()
                        * fish.bob_amp
                        * wave_depth_scale;
                    p.x = fish.x;
                    p.y = fish.y + bob_y - 24.0 - p.age * 16.0;
                    continue;
                } else {
                    p.follow_fish = None;
                }
            }
            p.x += (p.vx + (time * 3.0 + p.sway_phase).sin() * 7.0) * dt;
            p.y += p.vy * dt;
            p.vy *= (-1.2 * dt).exp();
        }
        self.eat_popups.retain(|p| p.age < p.max_age);
    }

    fn update_bite_particles(&mut self, dt: f32) {
        let drag = (-3.0 * dt).exp();
        let time = self.time;
        for p in &mut self.bite_particles {
            p.age += dt;
            match p.kind {
                BiteParticleKind::Spark => {
                    p.vx *= drag;
                    p.vy = p.vy * drag + 18.0 * dt;
                    p.x += p.vx * dt;
                    p.y += p.vy * dt;
                }
                BiteParticleKind::Splash => {
                    p.vx *= (-4.2 * dt).exp();
                    p.vy *= (-4.2 * dt).exp();
                    p.x += p.vx * dt;
                    p.y += p.vy * dt;
                }
                BiteParticleKind::Bone => {
                    p.vx *= (-2.4 * dt).exp();
                    p.vy = (p.vy + 22.0 * dt).min(36.0);
                    p.x += (p.vx + (time * 3.8 + p.sway_phase).sin() * 16.0) * dt;
                    p.y += p.vy * dt;
                }
            }
        }
        self.bite_particles.retain(|p| p.age < p.max_age);
    }

    fn update_respawn_queue(&mut self, dt: f32) {
        if self.respawn_queue.is_empty() {
            return;
        }
        let mut ready: Vec<FishSpecies> = Vec::new();
        let mut i = 0;
        while i < self.respawn_queue.len() {
            self.respawn_queue[i].1 -= dt;
            if self.respawn_queue[i].1 <= 0.0 {
                let (species, _) = self.respawn_queue.swap_remove(i);
                ready.push(species);
            } else {
                i += 1;
            }
        }
        for species in ready {
            if self.fishes.len() >= MAX_FISHES {
                break;
            }
            let vp_idx = self.rng.range_usize(0, self.viewports.len());
            let vp = self.viewports[vp_idx];
            self.spawn_fish_in_viewport_z(vp, species, None);
            if let Some(fish) = self.fishes.last_mut() {
                // Enter smoothly from either outer edge of the viewport
                let from_left = (self.rng.next_u64() & 1) == 0;
                let dir = if from_left { 1.0 } else { -1.0 };
                fish.x = if from_left {
                    vp.left + 26.0
                } else {
                    (vp.right - 26.0).max(vp.left + 40.0)
                };
                fish.facing_right = from_left;
                fish.turn_visual = dir;
                fish.preferred_dir_x = dir;
                fish.yaw = if from_left { 0.0 } else { PI };
                fish.vx = dir * species.profile().base_speed;
                let seg_len = fish_body_length_px(species, fish.z) / 7.0;
                for k in 0..8 {
                    fish.spine_x[k] = fish.x - dir * seg_len * (k as f32);
                    fish.spine_y[k] = fish.y;
                    fish.spine_z[k] = fish.z;
                }
            }
        }
    }

    fn spawn_bite_particle(&mut self, particle: BiteParticle) {
        if self.bite_particles.len() >= MAX_BITE_PARTICLES {
            self.bite_particles.remove(0);
        }
        self.bite_particles.push(particle);
    }

    fn trigger_shark_bite_effects(&mut self, x: f32, y: f32, z: f32, species: FishSpecies) {
        let scale_idx = z_to_scale_idx(z);

        // 1. Organic burst of drifting fish scales & water mist from the jaws impact
        const SCALE_GLYPHS: &[&str] = &["·", "°", "✦", "'", "~", "*"];
        for i in 0..12 {
            let angle = (i as f32 / 12.0) * TAU + self.rng.range_f32(-0.35, 0.35);
            // Mix a few quick shock droplets with slower fluttering scales
            let is_scale = (i & 1) == 0;
            let speed = if is_scale {
                self.rng.range_f32(24.0, 68.0)
            } else {
                self.rng.range_f32(72.0, 138.0)
            };
            let glyph = SCALE_GLYPHS[self.rng.range_usize(0, SCALE_GLYPHS.len())];
            let sway_phase = self.rng.range_f32(0.0, TAU);
            let max_age = if is_scale {
                self.rng.range_f32(0.95, 1.55)
            } else {
                self.rng.range_f32(0.45, 0.85)
            };
            self.spawn_bite_particle(BiteParticle {
                x: x + angle.cos() * 5.0,
                y: y + angle.sin() * 3.5,
                vx: angle.cos() * speed,
                vy: angle.sin() * speed * 0.72 - 8.0,
                sway_phase,
                glyph,
                kind: BiteParticleKind::Spark,
                age: 0.0,
                max_age,
                scale_idx: scale_idx.min(3),
            });
        }

        // 2. Water shockwave & foam splash brackets expanding from impact
        let splash_specs = [
            (-10.0, -4.0, -78.0, -14.0, "("),
            (10.0, -4.0, 78.0, -14.0, ")"),
            (-6.0, 6.0, -52.0, 18.0, "~"),
            (6.0, 6.0, 52.0, 18.0, "~"),
        ];
        for (dx, dy, vx, vy, glyph) in splash_specs {
            self.spawn_bite_particle(BiteParticle {
                x: x + dx,
                y: y + dy,
                vx,
                vy,
                sway_phase: 0.0,
                glyph,
                kind: BiteParticleKind::Splash,
                age: 0.0,
                max_age: 0.55,
                scale_idx: scale_idx.clamp(1, 3),
            });
        }

        // 3. Iconic tiny ASCII fishbone relic sinking gently with water sway
        const BONE_GLYPHS: &[&str] = &[">x<", "x-‹", "><x"];
        let bone_glyph = BONE_GLYPHS[self.rng.range_usize(0, BONE_GLYPHS.len())];
        let bone_vx = self.rng.range_f32(-14.0, 14.0);
        let bone_sway = self.rng.range_f32(0.0, TAU);
        self.spawn_bite_particle(BiteParticle {
            x,
            y: y + 4.0,
            vx: bone_vx,
            vy: -12.0,
            sway_phase: bone_sway,
            glyph: bone_glyph,
            kind: BiteParticleKind::Bone,
            age: 0.0,
            max_age: 1.65,
            scale_idx: scale_idx.clamp(1, 3),
        });

        // 4. Cluster of 6 rising bubbles from the underwater snap
        for _ in 0..6 {
            let bx = x + self.rng.range_f32(-22.0, 22.0);
            let by = y + self.rng.range_f32(-12.0, 12.0);
            self.spawn_bubble(bx, by);
        }

        // 5. Bold crimson/lunge floating bite popup
        let bite_color = self.theme.palette().predator_lunge;
        self.spawn_eat_popup_colored(
            x,
            y - 6.0,
            &["*CHOMP!*", "*SNAP!*", "*CRUNCH!*", "*GULP!*"],
            None,
            Some(bite_color),
        );

        // 6. Shockwave panic scatter on all nearby surviving fish
        const SHOCK_RADIUS: f32 = 250.0;
        let shock_r2 = SHOCK_RADIUS * SHOCK_RADIUS;
        for fish in &mut self.fishes {
            let dx = fish.x - x;
            let dy = fish.y - y;
            let d2 = dx * dx + dy * dy;
            if d2 < shock_r2 {
                let dist = d2.sqrt().max(1.0);
                let urgency = ((SHOCK_RADIUS - dist) / SHOCK_RADIUS).clamp(0.3, 1.0);
                let nx = dx / dist;
                let ny = dy / dist;
                fish.vx += nx * 135.0 * urgency;
                fish.vy += ny * 105.0 * urgency;
                fish.panic_timer = fish.panic_timer.max(2.0 * urgency);
                if nx.abs() > 0.1 {
                    fish.preferred_dir_x = if nx >= 0.0 { 1.0 } else { -1.0 };
                }
            }
        }

        // 7. Queue natural replacement from tank edge so the ecosystem stays vibrant
        self.shark_meals_eaten = self.shark_meals_eaten.saturating_add(1);
        let respawn_delay = self.rng.range_f32(6.5, 11.5);
        self.respawn_queue.push((species, respawn_delay));
    }

    fn update_predators(&mut self, dt: f32) {
        if self.predators.is_empty() || self.tank_style == TankStyle::ZenMinimal {
            return;
        }

        let margin_x = 120.0_f32;
        let wl = self.world_left;
        let wr = self.world_right;

        let mut burst_bubbles: [(f32, f32); 8] = [(0.0, 0.0); 8];
        let mut burst_count = 0usize;
        let mut caught_events: Vec<(usize, f32, f32, f32, FishSpecies)> = Vec::new();

        for idx in 0..self.predators.len() {
            let (px, pvx) = {
                let p = &self.predators[idx];
                (p.x, p.vx)
            };
            let look_x = (px + if pvx >= 0.0 { 160.0 } else { -160.0 }).clamp(wl + 16.0, wr - 16.0);
            let (cur_top, cur_bot) = self.vertical_bounds_at(px);
            let (next_top, next_bot) = self.vertical_bounds_at(look_x);
            let safe_top = cur_top.max(next_top) + 64.0;
            let safe_bot = (cur_bot.min(next_bot) - 125.0).max(safe_top + 80.0);

            let pred = &mut self.predators[idx];
            let sprof = pred.variant.profile();
            if pred.bite_timer > 0.0 {
                pred.bite_timer = (pred.bite_timer - dt).max(0.0);
            }
            pred.jaws_open = false;
            let hunger_rate = if pred.enraged_timer > 0.0 {
                0.12
            } else {
                sprof.hunger_rate
            };
            pred.hunger = (pred.hunger + hunger_rate * dt).min(1.0);

            let mut steer_x = 0.0_f32;
            let mut steer_y = 0.0_f32;
            let mut max_speed = sprof.patrol_speed + 10.0;

            match pred.state {
                PredatorState::Cooldown(rem) => {
                    let next = rem - dt;
                    if next <= 0.0 {
                        pred.state = PredatorState::Patrol {
                            scan_cooldown: self.rng.range_f32(1.5, 3.5),
                        };
                    } else {
                        pred.state = PredatorState::Cooldown(next);
                    }
                    let target_vx = pred.preferred_dir_x * (sprof.patrol_speed * 0.85);
                    let target_vy = ((pred.preferred_y - pred.y) * 0.4).clamp(-24.0, 24.0);
                    steer_x += (target_vx - pred.vx) * 1.1;
                    steer_y += (target_vy - pred.vy) * 1.1;
                }
                PredatorState::Patrol { scan_cooldown } => {
                    let target_vx = pred.preferred_dir_x * sprof.patrol_speed;
                    let target_vy = ((pred.preferred_y - pred.y) * 0.45).clamp(-30.0, 30.0);
                    steer_x += (target_vx - pred.vx) * 1.15;
                    steer_y += (target_vy - pred.vy) * 1.15;

                    let next_scan = scan_cooldown - dt;
                    if next_scan <= 0.0 {
                        if pred.hunger < 0.42 && pred.enraged_timer <= 0.0 {
                            // Satiated shark cruises calmly without hunting
                            pred.state = PredatorState::Patrol {
                                scan_cooldown: self.rng.range_f32(1.6, 3.0),
                            };
                            pred.preferred_y = self.rng.range_f32(safe_top, safe_bot);
                        } else {
                            let mut best_target: Option<(usize, f32)> = None;
                            let mut best_score = f32::MAX;
                            let head_dir_x = pred.yaw.cos();
                            let scan_r2 = sprof.scan_radius * sprof.scan_radius;
                            for (fi, fish) in self.fishes.iter().enumerate() {
                                if fish.is_shiny
                                    || !self.tank_style.includes_species(fish.species)
                                    || (!fish.species.is_schooling()
                                        && fish.species != FishSpecies::Classic)
                                {
                                    continue;
                                }
                                let dx = fish.x - pred.x;
                                let dy = fish.y - pred.y;
                                let d2 = dx * dx + dy * dy;
                                if d2 >= scan_r2 || d2 <= 50.0 * 50.0 {
                                    continue;
                                }
                                let dist = d2.sqrt();
                                let dz = (fish.z - pred.z).abs();
                                // Prefer prey ahead of the shark and on a similar 3D depth plane
                                let ahead_dot = (dx / dist) * head_dir_x;
                                let facing_penalty = if ahead_dot >= 0.0 { 0.85 } else { 1.25 };
                                let score = dist * facing_penalty + dz * 180.0;
                                if score < best_score {
                                    best_score = score;
                                    best_target = Some((fi, dist));
                                }
                            }
                            if let Some((target_idx, dist)) = best_target {
                                if (pred.enraged_timer > 0.0 || pred.hunger > 0.85) && dist < 220.0 {
                                    pred.state = PredatorState::Chase {
                                        target_idx,
                                        timer: self.rng.range_f32(3.6, 5.0),
                                    };
                                } else {
                                    pred.state = PredatorState::Stalk {
                                        target_idx,
                                        timer: self.rng.range_f32(2.4, 4.2),
                                    };
                                }
                            } else {
                                pred.state = PredatorState::Patrol { scan_cooldown: 1.2 };
                                pred.preferred_y = self.rng.range_f32(safe_top, safe_bot);
                            }
                        }
                    } else {
                        pred.state = PredatorState::Patrol {
                            scan_cooldown: next_scan,
                        };
                    }
                }
                PredatorState::Stalk { target_idx, timer } => {
                    max_speed = sprof.stalk_speed;
                    let next_timer = timer - dt;
                    if target_idx >= self.fishes.len() || self.fishes[target_idx].is_shiny {
                        pred.state = PredatorState::Patrol { scan_cooldown: 1.2 };
                    } else {
                        let target = &self.fishes[target_idx];
                        let dx = target.x - pred.x;
                        let dy = target.y - pred.y;
                        let dist = (dx * dx + dy * dy).sqrt().max(1.0);
                        let dz = (pred.z - target.z).abs();

                        if dist > sprof.scan_radius + 80.0 {
                            pred.state = PredatorState::Patrol { scan_cooldown: 1.4 };
                        } else if (dist < 225.0 && dz < 0.28)
                            || (next_timer <= 0.0 && dist < 320.0)
                        {
                            // Strike window reached: explode from stealth into a high-speed lunge
                            pred.state = PredatorState::Chase {
                                target_idx,
                                timer: self.rng.range_f32(3.6, 5.2),
                            };
                            if burst_count < burst_bubbles.len() {
                                let tail_offset = if pred.facing_right { -64.0 } else { 64.0 };
                                burst_bubbles[burst_count] = (pred.x + tail_offset, pred.y);
                                burst_count += 1;
                            }
                        } else if next_timer <= 0.0 {
                            pred.state = PredatorState::Patrol { scan_cooldown: 1.8 };
                        } else {
                            // Circle smoothly in a tightening arc toward the prey's blind spot before lunging
                            let prey_dir = if target.vx.abs() > 4.0 {
                                target.vx.signum()
                            } else if target.facing_right {
                                1.0
                            } else {
                                -1.0
                            };
                            let orbit_phase = self.time * sprof.orbit_speed + (idx as f32) * 1.7;
                            let tighten = (next_timer / 4.2).clamp(0.0, 1.0);
                            let orbit_rx = 115.0 + 60.0 * tighten;
                            let orbit_ry = 34.0 + 22.0 * tighten;
                            let approach_x = (target.x - prey_dir * orbit_rx * 0.72
                                + orbit_phase.cos() * orbit_rx * 0.38)
                                .clamp(wl + margin_x * 0.6, wr - margin_x * 0.6);
                            let approach_y = (target.y + 22.0 + orbit_phase.sin() * orbit_ry)
                                .clamp(safe_top, safe_bot);
                            let adx = approach_x - pred.x;
                            let ady = approach_y - pred.y;
                            let adist = (adx * adx + ady * ady).sqrt().max(1.0);
                            let desired_vx = (adx / adist) * max_speed;
                            let desired_vy = (ady / adist) * max_speed;
                            steer_x += (desired_vx - pred.vx) * 2.15;
                            steer_y += (desired_vy - pred.vy) * 2.15;
                            pred.preferred_z = target.z.clamp(0.20, 0.94);
                            pred.state = PredatorState::Stalk {
                                target_idx,
                                timer: next_timer,
                            };
                        }
                    }
                }
                PredatorState::Chase { target_idx, timer } => {
                    max_speed = sprof.chase_speed;
                    let next_timer = timer - dt;
                    if next_timer <= 0.0 || target_idx >= self.fishes.len() {
                        pred.state = PredatorState::Cooldown(self.rng.range_f32(4.5, 7.5));
                    } else if self.fishes[target_idx].is_shiny {
                        // Never hunt or snap around a protected shiny fish
                        pred.state = PredatorState::Patrol { scan_cooldown: 1.2 };
                    } else {
                        let (mouth_x, mouth_y) = pred.mouth_pos();
                        // Tight elliptical jaws hitbox scaled to the compact 5-line `/VVV\` mouth
                        let hit_rx = (13.0 + pred.z * 9.5) * sprof.length_scale;
                        let hit_ry = (10.0 + pred.z * 7.5) * sprof.length_scale;
                        let can_snap = pred.turn_visual.abs() > 0.25;

                        // Check primary prey first, then allow opportunistic bite only if directly inside jaws
                        let mut bite_hit: Option<(usize, f32, f32, f32, FishSpecies)> = None;
                        let target = &self.fishes[target_idx];
                        let dx_mouth = target.x - mouth_x;
                        let dy_mouth = target.y - mouth_y;
                        let dist_mouth = (dx_mouth * dx_mouth + dy_mouth * dy_mouth).sqrt().max(1.0);
                        let dz_target = (pred.z - target.z).abs();
                        let in_jaws = (dx_mouth / hit_rx).powi(2) + (dy_mouth / hit_ry).powi(2) <= 1.0;

                        let primary_already_caught =
                            caught_events.iter().any(|(ci, _, _, _, _)| *ci == target_idx);
                        if can_snap && !primary_already_caught && in_jaws && dz_target < 0.28 {
                            bite_hit = Some((
                                target_idx,
                                target.x,
                                target.y,
                                target.z,
                                target.species,
                            ));
                        } else if can_snap {
                            let opp_rx = hit_rx * 0.82;
                            let opp_ry = hit_ry * 0.82;
                            for (fi, fish) in self.fishes.iter().enumerate() {
                                if fi == target_idx
                                    || fish.is_shiny
                                    || !self.tank_style.includes_species(fish.species)
                                    || (!fish.species.is_schooling()
                                        && fish.species != FishSpecies::Classic)
                                    || caught_events.iter().any(|(ci, _, _, _, _)| *ci == fi)
                                {
                                    continue;
                                }
                                let fdx = fish.x - mouth_x;
                                let fdy = fish.y - mouth_y;
                                let opp_in_jaws =
                                    (fdx / opp_rx).powi(2) + (fdy / opp_ry).powi(2) <= 1.0;
                                if opp_in_jaws && (pred.z - fish.z).abs() < 0.24 {
                                    bite_hit = Some((fi, fish.x, fish.y, fish.z, fish.species));
                                    break;
                                }
                            }
                        }

                        if let Some(hit) = bite_hit {
                            // Caught & eaten! Keep natural forward glide momentum + slight upward roll
                            caught_events.push(hit);
                            pred.bite_timer = 0.78;
                            pred.jaws_open = false;
                            pred.anim_frame = 0;
                            pred.anim_timer = 0.0;
                            pred.vx *= sprof.bite_recoil_vx;
                            pred.vy = pred.vy * 0.72 - 18.0;
                            pred.hunger = (pred.hunger - 0.65).max(0.0);
                            pred.preferred_y = self.rng.range_f32(safe_top, safe_bot);
                            pred.state = PredatorState::Cooldown(self.rng.range_f32(8.5, 13.5));
                        } else {
                            // Open jaws early when closing into strike range & trigger final burst speed
                            if dist_mouth < 140.0 && dz_target < 0.42 && !target.is_shiny {
                                pred.jaws_open = true;
                            }
                            if dist_mouth < 175.0 {
                                max_speed = sprof.burst_speed;
                            }
                            // Predictive intercept aiming the JAWS (not body center) onto the fleeing prey
                            let lead_t = (dist_mouth / 210.0).clamp(0.05, 0.45);
                            let aim_x = (target.x + target.vx * lead_t)
                                .clamp(wl + 32.0, wr - 32.0);
                            let aim_y = (target.y + target.vy * lead_t)
                                .clamp(cur_top + 32.0, (cur_bot - 72.0).max(cur_top + 48.0));
                            let dx = aim_x - mouth_x;
                            let dy = aim_y - mouth_y;
                            let dist = (dx * dx + dy * dy).sqrt().max(1.0);
                            let desired_vx = (dx / dist) * max_speed;
                            let desired_vy = (dy / dist) * max_speed;
                            steer_x += (desired_vx - pred.vx) * 4.2;
                            steer_y += (desired_vy - pred.vy) * 4.2;
                            pred.preferred_z = target.z.clamp(0.20, 0.94);
                            pred.state = PredatorState::Chase {
                                target_idx,
                                timer: next_timer,
                            };
                        }
                    }
                }
            }

            // Soft boundary turnaround only at outer world edges & smooth lookahead vertical steering
            let left_bound = wl + margin_x;
            let right_bound = wr - margin_x;
            if pred.x < left_bound {
                steer_x += 230.0 * ((left_bound - pred.x) / margin_x).max(0.25);
                if pred.preferred_dir_x < 0.0 {
                    // Loop smoothly into deeper or closer water as the shark arcs around the wall
                    pred.preferred_z = if pred.z > 0.55 {
                        self.rng.range_f32(0.18, 0.42)
                    } else {
                        self.rng.range_f32(0.62, 0.88)
                    };
                }
                pred.preferred_dir_x = 1.0;
            } else if pred.x > right_bound {
                steer_x -= 230.0 * ((pred.x - right_bound) / margin_x).max(0.25);
                if pred.preferred_dir_x > 0.0 {
                    pred.preferred_z = if pred.z > 0.55 {
                        self.rng.range_f32(0.18, 0.42)
                    } else {
                        self.rng.range_f32(0.62, 0.88)
                    };
                }
                pred.preferred_dir_x = -1.0;
            }
            if pred.y < safe_top {
                steer_y += 200.0;
                pred.preferred_y = pred.preferred_y.max(safe_top + 20.0);
            } else if pred.y > safe_bot {
                steer_y -= 200.0;
                pred.preferred_y = pred.preferred_y.min(safe_bot - 20.0);
            }

            if pred.enraged_timer > 0.0 {
                pred.enraged_timer = (pred.enraged_timer - dt).max(0.0);
                max_speed = 165.0;
                pred.preferred_z = 0.88;
            }
            let lighting = DayLighting::for_hour(self.day_night_mode, self.local_hour);
            let pred_depth_speed = 0.68 + pred.z * 0.52;
            max_speed *= lighting.speed_mult * pred_depth_speed;

            pred.vx += steer_x * dt;
            pred.vy += steer_y * dt;
            let spd_sq = pred.vx * pred.vx + pred.vy * pred.vy;
            if spd_sq > max_speed * max_speed {
                let scale = max_speed / spd_sq.sqrt();
                pred.vx *= scale;
                pred.vy *= scale;
            }

            pred.x = (pred.x + pred.vx * dt).clamp(wl + 16.0, wr - 32.0);
            pred.y = (pred.y + pred.vy * dt).clamp(cur_top + 24.0, (cur_bot - 64.0).max(cur_top + 48.0));
            let (z_pull, vz_max) = if pred.is_lunging() {
                (3.4_f32, 0.95_f32)
            } else if pred.is_stalking() {
                (2.1_f32, 0.65_f32)
            } else {
                (1.15_f32, 0.45_f32)
            };
            pred.vz += (pred.preferred_z - pred.z) * z_pull * dt;
            pred.vz *= (-2.0 * dt).exp();
            pred.vz = pred.vz.clamp(-vz_max, vz_max);
            pred.z = (pred.z + pred.vz * dt).clamp(0.14, 0.95);

            // Smooth 3D yaw angle in (X, Z) plane with true U-turn arc
            let desired_yaw = (pred.vz * TANK_DEPTH_PX).atan2(pred.vx);
            pred.yaw = step_yaw_3d(pred.yaw, desired_yaw, pred.z, 3.6 * dt);
            pred.turn_visual = pred.yaw.cos();
            if pred.turn_visual > 0.08 {
                pred.facing_right = true;
            } else if pred.turn_visual < -0.08 {
                pred.facing_right = false;
            }

            let pred_len = pred.body_length();
            let head_x = pred.x + pred.yaw.cos() * (pred_len * 0.5);
            let head_z = (pred.z + (pred.yaw.sin() * (pred_len * 0.5)) / TANK_DEPTH_PX).clamp(0.05, 0.98);
            update_spine_3d(
                &mut pred.spine_x,
                &mut pred.spine_y,
                &mut pred.spine_z,
                head_x,
                pred.y,
                head_z,
                pred.yaw,
                pred_len,
            );

            let speed_now = (pred.vx * pred.vx + pred.vy * pred.vy).sqrt();
            // Subtle damped head-thrash roll right after snapping prey
            let bite_shake = if pred.bite_timer > 0.0 {
                (pred.bite_timer * 24.0).sin() * 0.22 * (pred.bite_timer / 0.78)
            } else {
                0.0
            };
            let target_pitch = (pred.vy / speed_now.max(36.0) + bite_shake).clamp(-0.55, 0.55);
            let pitch_alpha = 1.0 - (-6.0 * dt).exp();
            pred.pitch += (target_pitch - pred.pitch) * pitch_alpha;

            let wave_rate = (2.6 + speed_now * 0.032).clamp(3.2, 10.5)
                + if pred.is_biting() { 3.5 } else { 0.0 };
            pred.swim_phase = (pred.swim_phase + dt * wave_rate) % TAU;

            pred.bob_phase += dt * 1.4;
            if pred.is_biting() {
                pred.anim_timer += dt * 11.0;
                if pred.anim_timer >= 1.0 {
                    pred.anim_timer -= 1.0;
                    pred.anim_frame ^= 1;
                }
            } else {
                // Lock subtle gill-breathing, pectoral balance & tail-tip flex to the 60 FPS swim wave
                pred.anim_frame = ((pred.swim_phase / PI) as usize) & 1;
                pred.anim_timer = 0.0;
            }

            pred.bubble_cooldown -= dt;
            if pred.bubble_cooldown <= 0.0 {
                pred.bubble_cooldown = if pred.jaws_open {
                    0.18
                } else if pred.is_lunging() {
                    0.32
                } else {
                    self.rng.range_f32(2.8, 6.0)
                };
                if burst_count < burst_bubbles.len() {
                    let tail_offset = if pred.facing_right { -42.0 } else { 42.0 };
                    burst_bubbles[burst_count] = (pred.x + tail_offset, pred.y);
                    burst_count += 1;
                }
            }
        }

        for &(bx, by) in &burst_bubbles[..burst_count] {
            self.spawn_bubble(bx, by);
        }

        // Process caught fish in descending index order so removals never shift pending indices
        caught_events.sort_by(|a, b| b.0.cmp(&a.0));
        for (fish_idx, fx, fy, fz, species) in caught_events {
            self.remove_fish_at(fish_idx);
            self.trigger_shark_bite_effects(fx, fy, fz, species);
        }
    }

    fn update_foods(&mut self, dt: f32) {
        let wl = self.world_left;
        let wr = self.world_right;
        let time = self.time;
        for idx in 0..self.foods.len() {
            let fx = self.foods[idx].x;
            let floor_y = self.vertical_bounds_at(fx).1 - 28.0;
            let food = &mut self.foods[idx];
            food.age += dt;
            if food.y < floor_y {
                food.y = (food.y + food.vy * dt).min(floor_y);
                food.x = (food.x + (time * 2.4 + food.sway_phase).sin() * 14.0 * dt)
                    .clamp(wl + 16.0, wr - 16.0);
            } else {
                food.settled_time += dt;
            }
        }
        self.foods.retain(|f| !f.eaten && f.settled_time < 6.0);
    }

    fn update_fishes(&mut self, dt: f32) {
        let count = self.fishes.len();
        let margin_x = 104.0_f32;
        let wl = self.world_left;
        let wr = self.world_right;

        let lighting = DayLighting::for_hour(self.day_night_mode, self.local_hour);
        let celebrating = self.celebration_timer > 0.0;
        let desktop_cursor = self.desktop_cursor;

        let mut new_bubbles: [(f32, f32); 8] = [(0.0, 0.0); 8];
        let mut new_bubble_count = 0usize;
        let mut new_popups: [(f32, f32, &'static [&'static str]); 8] = [(0.0, 0.0, &[]); 8];
        let mut new_popup_count = 0usize;
        let mut spawn_shiny_anchor: Option<(f32, f32)> = None;

        for i in 0..count {
            let (
                fx,
                fy,
                fz,
                fvx,
                fvy,
                fspecies,
                swim_phase,
                bob_phase,
                fbob_freq,
                fbob_amp,
                fpitch,
                fhead_x,
                fhead_y,
                pref_dir,
            ) = {
                let f = &self.fishes[i];
                (
                    f.x,
                    f.y,
                    f.z,
                    f.vx,
                    f.vy,
                    f.species,
                    f.swim_phase,
                    f.bob_phase,
                    f.bob_freq,
                    f.bob_amp,
                    f.pitch,
                    f.spine_x[0],
                    f.spine_y[0],
                    f.preferred_dir_x,
                )
            };
            let profile = fspecies.profile();
            let is_visible = self.tank_style.includes_species(fspecies);

            let look_x = (fx + if fvx >= 0.0 { 145.0 } else { -145.0 }).clamp(wl + 12.0, wr - 12.0);
            let (cur_top, cur_bot) = self.vertical_bounds_at(fx);
            let (next_top, next_bot) = self.vertical_bounds_at(look_x);
            let safe_top = cur_top.max(next_top) + 48.0;
            let safe_bot = (cur_bot.min(next_bot) - 102.0).max(safe_top + 60.0);
            let water_h = (safe_bot - safe_top).max(60.0);
            let pref_band_top = safe_top + water_h * profile.depth_min;
            let pref_band_bot = (safe_top + water_h * profile.depth_max).max(pref_band_top + 24.0);

            let is_zen = self.tank_style == TankStyle::ZenMinimal;

            // 1. Flocking & school avoidance tuned per species profile
            let is_schooler = profile.is_schooling;
            let neighbor_radius = if is_zen && is_schooler {
                profile.neighbor_radius * 1.25
            } else {
                profile.neighbor_radius
            };
            let sep_radius = profile.separation_radius;
            let neighbor_r2 = neighbor_radius * neighbor_radius;

            let mut sep_x = 0.0_f32;
            let mut sep_y = 0.0_f32;
            let mut ali_x = 0.0_f32;
            let mut ali_y = 0.0_f32;
            let mut coh_x = 0.0_f32;
            let mut coh_y = 0.0_f32;
            let mut avg_pref_dir = 0.0_f32;
            let mut avg_pref_y = 0.0_f32;
            let mut avg_pref_z = 0.0_f32;
            let mut school_neighbors = 0.0_f32;

            for j in 0..count {
                if i == j {
                    continue;
                }
                let other = &self.fishes[j];
                if is_zen && !self.tank_style.includes_species(other.species) {
                    continue;
                }
                let dx = fx - other.x;
                let dy = fy - other.y;
                let dist_sq = dx * dx + dy * dy;
                if dist_sq < 0.001 || dist_sq > neighbor_r2 {
                    continue;
                }
                let dist = dist_sq.sqrt();

                let local_sep = if other.species == fspecies {
                    sep_radius
                } else {
                    72.0_f32.max(sep_radius * 0.78)
                };
                if dist < local_sep {
                    let strength = (local_sep - dist) / local_sep;
                    sep_x += (dx / dist) * strength * 135.0;
                    sep_y += (dy / dist) * strength * 100.0;
                }

                if other.species == fspecies && dist < neighbor_radius {
                    ali_x += other.vx;
                    ali_y += other.vy;
                    coh_x += other.x;
                    coh_y += other.y;
                    avg_pref_dir += other.preferred_dir_x;
                    avg_pref_y += other.preferred_y;
                    avg_pref_z += other.preferred_z;
                    school_neighbors += 1.0;
                }
            }

            let mut steer_x = sep_x;
            let mut steer_y = sep_y;

            if school_neighbors > 0.0 {
                let avg_vx = ali_x / school_neighbors;
                let avg_vy = ali_y / school_neighbors;
                let zen_school_boost = if is_zen && is_schooler { 1.42 } else { 1.0 };
                let ali_w = profile.alignment_weight * zen_school_boost;
                let coh_w = profile.cohesion_weight * if is_zen && is_schooler { 1.32 } else { 1.0 };
                steer_x += (avg_vx - fvx) * ali_w;
                steer_y += (avg_vy - fvy) * (ali_w * 0.85);

                if coh_w > 0.0 {
                    let center_x = coh_x / school_neighbors;
                    let center_y = coh_y / school_neighbors;
                    steer_x += (center_x - fx) * coh_w;
                    steer_y += (center_y - fy) * (coh_w * 0.85);
                }

                if is_schooler {
                    let school_dir = avg_pref_dir / school_neighbors;
                    let school_y = avg_pref_y / school_neighbors;
                    let school_z = avg_pref_z / school_neighbors;
                    let me = &mut self.fishes[i];
                    if school_dir.abs() > 0.2 {
                        me.preferred_dir_x = if school_dir >= 0.0 { 1.0 } else { -1.0 };
                    }
                    let y_sync = if is_zen { 2.0 } else { 1.2 };
                    let z_sync = if is_zen { 1.55 } else { 0.9 };
                    me.preferred_y += (school_y - me.preferred_y) * (y_sync * dt).min(1.0);
                    me.preferred_z += (school_z - me.preferred_z) * (z_sync * dt).min(1.0);
                }
            }

            // Gentle ribbon-like current undulation for schools in Zen Minimal mode
            if is_zen && is_schooler {
                let ribbon_wave = (self.time * 0.65 + fx * 0.0024).sin();
                steer_y += ribbon_wave * 26.0;
            }

            // 1b. Predator avoidance — species-tuned fear radius, bait-ball swirl & flash-expansion scatter
            let mut fleeing = false;
            if !is_zen {
                let base_fear_r = profile.fear_radius;
                let is_schooler = self.fishes[i].species.is_schooling();
                for pred in &self.predators {
                    // Stealthy stalking shark is harder to notice until it closes in
                    let fear_r = if pred.is_stalking() {
                        base_fear_r * pred.variant.profile().stealth_fear_mult
                    } else {
                        base_fear_r
                    };
                    let fear_r2 = fear_r * fear_r;
                    let dx = fx - pred.x;
                    let dy = fy - pred.y;
                    let d2 = dx * dx + dy * dy;
                    if d2 < fear_r2 {
                        fleeing = true;
                        let dist = d2.sqrt().max(1.0);
                        let urgency = ((fear_r - dist) / fear_r).clamp(0.25, 1.0);
                        let nx = dx / dist;
                        let ny = dy / dist;
                        // Flash-expansion scatter: split cleanly to both flanks when lunged at
                        let fan_sign = if (i & 1) == 0 { 1.0 } else { -1.0 };
                        let flank_mix = if pred.is_lunging() { 0.55 } else { 0.35 };
                        let scatter_x = nx - ny * flank_mix * fan_sign;
                        let scatter_y = ny + nx * flank_mix * fan_sign;
                        let burst = profile.flee_burst * urgency;
                        steer_x += scatter_x * burst;
                        steer_y += scatter_y * burst;
                        self.fishes[i].panic_timer = self.fishes[i].panic_timer.max(1.25 * urgency);
                        if scatter_x.abs() > 0.15 {
                            self.fishes[i].preferred_dir_x = if scatter_x >= 0.0 { 1.0 } else { -1.0 };
                        }
                    } else if is_schooler && pred.is_stalking() {
                        // Outer bait-ball awareness: schooling fish swirl tangentially around a circling shark
                        let swirl_r = base_fear_r * 1.45;
                        if d2 < swirl_r * swirl_r {
                            let dist = d2.sqrt().max(1.0);
                            let proximity = ((swirl_r - dist) / (swirl_r - fear_r).max(1.0)).clamp(0.0, 1.0);
                            let nx = dx / dist;
                            let ny = dy / dist;
                            let swirl_dir = if pred.facing_right { 1.0 } else { -1.0 };
                            let tx = -ny * swirl_dir;
                            let ty = nx * swirl_dir;
                            steer_x += (tx * 78.0 + nx * 24.0) * proximity;
                            steer_y += (ty * 58.0 + ny * 18.0) * proximity;
                        }
                    }
                }
            }

            // 2. Interactive food detection & pursuit (only visible fish can eat; check real mouth hitbox!)
            let wave_depth_scale = 0.62 + fz.clamp(0.0, 1.0) * 0.64;
            let cur_bob_y = (self.time * fbob_freq + bob_phase).sin() * fbob_amp * wave_depth_scale;
            let mouth_x = fhead_x;
            let mouth_y = fhead_y + cur_bob_y + fpitch * profile.max_pitch_px * wave_depth_scale;

            let mut chasing_food = false;
            let mut nearest_food_idx: Option<usize> = None;
            let mut nearest_dist_sq = profile.food_detect_radius * profile.food_detect_radius;

            if !fleeing && is_visible {
                for (fi, food) in self.foods.iter().enumerate() {
                    if food.eaten {
                        continue;
                    }
                    let dx = food.x - mouth_x;
                    let dy = food.y - mouth_y;
                    let d2 = dx * dx + dy * dy;
                    if d2 < nearest_dist_sq {
                        nearest_dist_sq = d2;
                        nearest_food_idx = Some(fi);
                    }
                }
            }

            if let Some(fi) = nearest_food_idx {
                chasing_food = true;
                let food = &mut self.foods[fi];
                let dx = food.x - mouth_x;
                let dy = food.y - mouth_y;
                let dist = nearest_dist_sq.sqrt().max(0.5);
                let depth_close = fz >= 0.30 || food.age > 3.0;

                // Only consume once the fish's actual rendered mouth touches the pellet
                if dist < 12.5 && depth_close {
                    food.eaten = true;
                    self.fishes[i].eating_timer = 0.48;
                    self.fishes[i].meals_eaten = self.fishes[i].meals_eaten.saturating_add(1);
                    self.total_meals_fed = self.total_meals_fed.saturating_add(1);

                    let leveled_up = self.fishes[i].meals_eaten == 3;
                    if self.total_meals_fed % 10 == 0 && self.fishes.len() < MAX_FISHES {
                        spawn_shiny_anchor = Some((food.x, food.y));
                    }

                    if new_bubble_count + 2 <= new_bubbles.len() {
                        new_bubbles[new_bubble_count] = (food.x, food.y - 6.0);
                        new_bubbles[new_bubble_count + 1] = (food.x + 8.0, food.y - 14.0);
                        new_bubble_count += 2;
                    }
                    if new_popup_count < new_popups.len() {
                        let words = if leveled_up {
                            &["*grown!*", "*happy*"] as &[&str]
                        } else {
                            profile.eat_words
                        };
                        new_popups[new_popup_count] = (food.x, food.y, words);
                        new_popup_count += 1;
                    }
                } else {
                    // Steer mouth directly onto the pellet & glide forward into the food depth plane
                    let approach_factor = (dist / 42.0).clamp(0.58, 1.0);
                    let desired_speed = fspecies.max_speed() * approach_factor;
                    let desired_vx = (dx / dist) * desired_speed;
                    let desired_vy = (dy / dist) * desired_speed;
                    steer_x += (desired_vx - fvx) * profile.food_agility;
                    steer_y += (desired_vy - fvy) * profile.food_agility;
                    self.fishes[i].preferred_z += (0.62 - self.fishes[i].preferred_z) * (3.6 * dt).min(1.0);
                }
            }

            // 2a. Subtle 3D desktop cursor ripple (shy species dart back into deeper water; curious species come closer to the glass!)
            let mut steer_z = 0.0_f32;
            if !fleeing && !chasing_food {
                if let Some((cx, cy)) = desktop_cursor {
                    let dx = fx - cx;
                    let dy = fy - cy;
                    let d2 = dx * dx + dy * dy;
                    if profile.cursor_affinity < 0.0 && d2 > 4.0 && d2 < 145.0 * 145.0 {
                        let dist = d2.sqrt();
                        let strength = ((145.0 - dist) / 145.0) * (-profile.cursor_affinity);
                        steer_x += (dx / dist) * 240.0 * strength;
                        steer_y += (dy / dist) * 190.0 * strength;
                        steer_z -= 0.75 * strength; // retreat deeper into background
                    } else if profile.cursor_affinity > 0.0 && d2 > 48.0 * 48.0 && d2 < 235.0 * 235.0 {
                        let dist = d2.sqrt();
                        let strength = ((235.0 - dist) / 235.0) * profile.cursor_affinity;
                        steer_x += (-dx / dist) * 68.0 * strength;
                        steer_y += (-dy / dist) * 52.0 * strength;
                        steer_z += 0.55 * strength; // swim closer to front glass to inspect cursor
                    }
                }
            }

            // 2a-bis. Gentle avoidance around jellyfish tentacles for smaller reef species
            if !is_zen
                && self.jellyfish_enabled
                && !fleeing
                && !chasing_food
                && matches!(
                    fspecies,
                    FishSpecies::Minnow | FishSpecies::StarTetra | FishSpecies::Classic
                )
            {
                for jelly in &self.jellyfishes {
                    if (fz - jelly.z).abs() >= 0.24 {
                        continue;
                    }
                    let avoid_r = jelly.variant.profile().sting_avoid_radius;
                    let dx = fx - jelly.x;
                    let dy = fy - (jelly.y + 24.0);
                    let d2 = dx * dx + dy * dy;
                    if d2 > 4.0 && d2 < avoid_r * avoid_r {
                        let dist = d2.sqrt();
                        let strength = (avoid_r - dist) / avoid_r;
                        steer_x += (dx / dist) * 85.0 * strength;
                        steer_y += (dy / dist) * 65.0 * strength;
                    }
                }
            }

            // 2b. Species-specific steering personality hook (hovering, darting, reef weaving, etc.)
            let ctx = SwimContext {
                time: self.time,
                swim_phase,
                bob_phase,
                x: fx,
                y: fy,
                vx: fvx,
                vy: fvy,
                preferred_dir_x: pref_dir,
                chasing_food,
                fleeing,
            };
            let (custom_ax, custom_ay) = fspecies.custom_steer(&ctx);
            steer_x += custom_ax;
            steer_y += custom_ay;

            // 3. Peaceful 3D wandering cruise: fish visibly arc deeper (shrinking!) and closer (growing!)
            let fish = &mut self.fishes[i];
            fish.wander_timer -= dt;
            if fish.wander_timer <= 0.0 {
                fish.wander_timer = self
                    .rng
                    .range_f32(profile.wander_interval.0, profile.wander_interval.1);
                fish.preferred_y = self.rng.range_f32(pref_band_top, pref_band_bot);
                if self.rng.next_f32() < profile.reverse_chance {
                    fish.preferred_dir_x = -fish.preferred_dir_x;
                    // When looping around, naturally arc into the opposite depth half (far <-> near)
                    fish.preferred_z = if fish.z > 0.52 {
                        self.rng.range_f32(0.06, 0.36)
                    } else {
                        self.rng.range_f32(0.64, 0.96)
                    };
                } else if self.rng.next_f32() < 0.45 {
                    fish.preferred_z = self.rng.range_f32(0.06, 0.96);
                }
            }

            let depth_speed = 0.58 + fish.z * 0.68;
            let zen_calm = if is_zen { 0.82 } else { 1.0 };
            let mood_speed = (if celebrating { 1.25 } else { lighting.speed_mult }) * zen_calm;

            if !chasing_food && !fleeing {
                // Burst-and-glide cadence synced to half the spine wave cycle
                let tail_kick = (fish.swim_phase * 0.5).sin().max(0.0);
                let glide_mult = 1.0 + profile.burst_glide * (tail_kick - 0.25);
                let target_vx =
                    fish.preferred_dir_x * profile.base_speed * depth_speed * mood_speed * glide_mult;
                let target_vy = ((fish.preferred_y - fish.y) * 0.48).clamp(-38.0, 38.0);
                steer_x += (target_vx - fish.vx) * profile.cruise_responsiveness;
                steer_y += (target_vy - fish.vy) * (profile.cruise_responsiveness * 0.95);
            }

            // 4. Soft boundary turnaround with 3D arc (turning at tank edges sweeps fish deeper or closer!)
            let left_bound = wl + margin_x;
            let right_bound = wr - margin_x;

            if fish.x < left_bound {
                let factor = (left_bound - fish.x) / margin_x;
                steer_x += 220.0 * factor.max(0.25);
                if fish.preferred_dir_x < 0.0 {
                    fish.preferred_z = if fish.z > 0.52 {
                        self.rng.range_f32(0.08, 0.36)
                    } else {
                        self.rng.range_f32(0.66, 0.96)
                    };
                }
                fish.preferred_dir_x = 1.0;
            } else if fish.x > right_bound {
                let factor = (fish.x - right_bound) / margin_x;
                steer_x -= 220.0 * factor.max(0.25);
                if fish.preferred_dir_x > 0.0 {
                    fish.preferred_z = if fish.z > 0.52 {
                        self.rng.range_f32(0.08, 0.36)
                    } else {
                        self.rng.range_f32(0.66, 0.96)
                    };
                }
                fish.preferred_dir_x = -1.0;
            }

            if fish.y < safe_top {
                let factor = ((safe_top - fish.y) / 64.0).clamp(0.25, 1.5);
                steer_y += 200.0 * factor;
                fish.preferred_y = fish.preferred_y.max(pref_band_top);
            } else if fish.y > safe_bot {
                let factor = ((fish.y - safe_bot) / 96.0).clamp(0.25, 1.5);
                steer_y -= 200.0 * factor;
                fish.preferred_y = fish.preferred_y.min(pref_band_bot);
            }

            fish.vx += steer_x * dt;
            fish.vy += steer_y * dt;

            let is_panicked = fish.panic_timer > 0.0 || fleeing;
            let max_spd = if is_panicked {
                profile.base_speed * profile.panic_speed_mult
            } else if chasing_food {
                fspecies.max_speed()
            } else {
                profile.base_speed * 1.38
            };
            let speed_sq = fish.vx * fish.vx + fish.vy * fish.vy;
            if speed_sq > max_spd * max_spd {
                let scale = max_spd / speed_sq.sqrt();
                fish.vx *= scale;
                fish.vy *= scale;
            } else if !chasing_food && !is_panicked && speed_sq < 14.0 * 14.0 {
                let dir = if fish.preferred_dir_x >= 0.0 {
                    1.0
                } else {
                    -1.0
                };
                fish.vx += dir * 20.0 * dt;
            }

            fish.x = (fish.x + fish.vx * dt).clamp(wl + 8.0, wr - 24.0);
            fish.y = (fish.y + fish.vy * dt).clamp(cur_top + 16.0, (cur_bot - 48.0).max(cur_top + 32.0));

            // Smooth 3D depth spring-damper integration (visibly shrinks/grows as fish loops into distance)
            let z_pull = (fish.preferred_z - fish.z) * 1.45 + steer_z;
            fish.vz += z_pull * dt;
            fish.vz *= (-2.0 * dt).exp();
            fish.vz = fish.vz.clamp(-0.52, 0.52);
            fish.z = (fish.z + fish.vz * dt).clamp(0.02, 0.98);

            // 5. True 3D yaw heading in (X, Z) plane: turning sweeps a 3D U-arc deeper or closer!
            if fish.turn_cooldown > 0.0 {
                fish.turn_cooldown = (fish.turn_cooldown - dt).max(0.0);
            }
            let vz_px = fish.vz * TANK_DEPTH_PX;
            let horiz_speed = (fish.vx * fish.vx + vz_px * vz_px).sqrt();
            if horiz_speed > 8.0 {
                let desired_yaw = vz_px.atan2(fish.vx);
                let max_turn_rate = (PI / profile.turn_duration.max(0.14)).clamp(4.0, 14.0);
                fish.yaw = step_yaw_3d(fish.yaw, desired_yaw, fish.z, max_turn_rate * dt);
            }
            fish.turn_visual = fish.yaw.cos();
            if fish.turn_cooldown <= 0.0 {
                if fish.turn_visual > 0.08 && !fish.facing_right {
                    fish.facing_right = true;
                    fish.turn_cooldown = profile.turn_duration * 0.45;
                } else if fish.turn_visual < -0.08 && fish.facing_right {
                    fish.facing_right = false;
                    fish.turn_cooldown = profile.turn_duration * 0.45;
                }
            }

            // Update true 3D distance-constrained spine chain from head to tail
            let body_len = fish_body_length_px(fspecies, fish.z);
            let head_x = fish.x + fish.yaw.cos() * (body_len * 0.5);
            let head_z =
                (fish.z + (fish.yaw.sin() * (body_len * 0.5)) / TANK_DEPTH_PX).clamp(0.02, 0.98);
            update_spine_3d(
                &mut fish.spine_x,
                &mut fish.spine_y,
                &mut fish.spine_z,
                head_x,
                fish.y,
                head_z,
                fish.yaw,
                body_len,
            );

            // 6. Smooth body pitch & speed-reactive traveling spine wave
            let speed_now = (fish.vx * fish.vx + fish.vy * fish.vy).sqrt();
            let target_pitch = (fish.vy / speed_now.max(28.0)).clamp(-0.65, 0.65);
            let pitch_blend = 1.0 - (-7.5 * dt).exp();
            fish.pitch += (target_pitch - fish.pitch) * pitch_blend;

            let panic_boost = if is_panicked { 1.55 } else { 1.0 };
            let speed_norm = (speed_now / profile.base_speed.max(1.0)).clamp(0.45, 2.3);
            fish.swim_phase =
                (fish.swim_phase + dt * profile.wave_freq * speed_norm * panic_boost) % TAU;

            fish.anim_timer += dt * (2.8 * speed_norm * panic_boost);
            if fish.anim_timer >= 1.0 {
                fish.anim_timer -= 1.0;
                fish.anim_frame ^= 1;
            }

            if fish.eating_timer > 0.0 {
                fish.eating_timer = (fish.eating_timer - dt).max(0.0);
            }
            if fish.panic_timer > 0.0 {
                fish.panic_timer = (fish.panic_timer - dt).max(0.0);
            }

            fish.bubble_cooldown -= dt;
            if fish.bubble_cooldown <= 0.0 {
                fish.bubble_cooldown = self.rng.range_f32(5.5, 15.0);
                if is_visible && new_bubble_count < new_bubbles.len() {
                    new_bubbles[new_bubble_count] = (fish.spine_x[0], fish.spine_y[0] - 4.0);
                    new_bubble_count += 1;
                }
            }
        }

        for &(bx, by) in &new_bubbles[..new_bubble_count] {
            self.spawn_bubble(bx, by);
        }
        for &(px, py, words) in &new_popups[..new_popup_count] {
            self.spawn_eat_popup(px, py, words);
        }
        if let Some(anchor) = spawn_shiny_anchor {
            self.spawn_shiny_fish_near(Some(anchor));
        }
    }

    fn update_jellyfishes(&mut self, dt: f32) {
        if !self.jellyfish_enabled {
            return;
        }
        let wl = self.world_left;
        let wr = self.world_right;
        let time = self.time;
        let lighting = DayLighting::for_hour(self.day_night_mode, self.local_hour);
        let desktop_cursor = if self.cursor_interact {
            self.desktop_cursor
        } else {
            None
        };

        for idx in 0..self.jellyfishes.len() {
            let jx = self.jellyfishes[idx].x;
            let jy = self.jellyfishes[idx].y;
            let jz = self.jellyfishes[idx].z;
            let jvariant = self.jellyfishes[idx].variant;
            let jprof = jvariant.profile();
            let (vt, vb) = self.vertical_bounds_at(jx);
            let min_y = vt + 52.0;
            let max_y = (vb - 140.0).max(min_y + 80.0);
            let band_h = (max_y - min_y).max(40.0);
            let band_top = min_y + band_h * jprof.depth_band.0;
            let band_bot = (min_y + band_h * jprof.depth_band.1).max(band_top + 40.0);

            // External gentle current nudge from desktop cursor, nearby sharks, & approaching fish
            let mut ext_ax = 0.0_f32;
            let mut ext_ay = 0.0_f32;
            let mut ext_az = 0.0_f32;
            let mut triggered_ripple = false;
            let mut evade_urgency = 0.0_f32;

            if let Some((cx, cy)) = desktop_cursor {
                let dx = jx - cx;
                let dy = jy - cy;
                let d2 = dx * dx + dy * dy;
                if jprof.cursor_response < 0.0 {
                    if d2 > 4.0 && d2 < 135.0 * 135.0 {
                        let dist = d2.sqrt();
                        let strength = ((135.0 - dist) / 135.0) * (-jprof.cursor_response);
                        ext_ax += (dx / dist) * 68.0 * strength;
                        ext_ay += (dy / dist) * 52.0 * strength;
                        ext_az -= 0.18 * strength;
                        triggered_ripple = true;
                    }
                } else if jprof.cursor_response > 0.0 {
                    if d2 > 4.0 && d2 < 55.0 * 55.0 {
                        // Gentle personal-space push if cursor sits right on top of the bell
                        let dist = d2.sqrt();
                        let strength = (55.0 - dist) / 55.0;
                        ext_ax += (dx / dist) * 42.0 * strength;
                        ext_ay += (dy / dist) * 32.0 * strength;
                        triggered_ripple = true;
                    } else if (55.0 * 55.0..175.0 * 175.0).contains(&d2) {
                        // Curious CrystalJelly glides softly toward nearby cursor & shines
                        let dist = d2.sqrt();
                        let strength = ((175.0 - dist) / 120.0).clamp(0.25, 1.0) * jprof.cursor_response;
                        ext_ax += (-dx / dist) * 82.0 * strength;
                        ext_ay += (-dy / dist) * 62.0 * strength;
                        ext_az += 0.14 * strength;
                        triggered_ripple = true;
                    }
                }
            }

            for pred in &self.predators {
                if (pred.z - jz).abs() >= 0.30 {
                    continue;
                }
                let dx = jx - pred.x;
                let dy = jy - pred.y;
                let d2 = dx * dx + dy * dy;
                if d2 > 4.0 && d2 < 125.0 * 125.0 {
                    let dist = d2.sqrt();
                    let strength = (125.0 - dist) / 125.0;
                    ext_ax += (dx / dist) * 62.0 * strength;
                    ext_ay += (dy / dist) * 46.0 * strength;
                    let z_push = if jz >= pred.z { 0.16 } else { -0.16 };
                    ext_az += z_push * strength;
                    triggered_ripple = true;
                    evade_urgency = evade_urgency.max(strength);
                }
            }

            // Startle/wake evasion when large showcase fish or fast-darting fish approach closely
            for fish in &self.fishes {
                let dz = jz - fish.z;
                if dz.abs() >= 0.24 {
                    continue;
                }
                let is_large_fish = matches!(
                    fish.species,
                    FishSpecies::FancyKoi
                        | FishSpecies::Angelfish
                        | FishSpecies::ReefTang
                        | FishSpecies::Betta
                );
                let fish_spd = (fish.vx * fish.vx + fish.vy * fish.vy).sqrt();
                if !is_large_fish && fish_spd < 68.0 {
                    continue;
                }
                let detect_r = if is_large_fish { 95.0 } else { 68.0 };
                let dx = jx - fish.x;
                let dy = jy - fish.y;
                let d2 = dx * dx + dy * dy;
                if d2 <= 4.0 || d2 >= detect_r * detect_r {
                    continue;
                }
                let dist = d2.sqrt();
                let nx = dx / dist;
                let ny = dy / dist;
                let closing_speed = fish.vx * nx + fish.vy * ny;
                if closing_speed < -12.0 && dist > detect_r * 0.55 {
                    continue;
                }
                let prox = (detect_r - dist) / detect_r;
                let speed_factor = (fish_spd / 90.0).clamp(0.55, 1.45);
                let approach_bonus = if closing_speed > 10.0 { 1.25 } else { 1.0 };
                let size_weight = if is_large_fish { 1.0 } else { 0.72 };
                let strength =
                    (prox * speed_factor * approach_bonus * size_weight).clamp(0.0, 1.0);
                if strength <= 0.0 {
                    continue;
                }
                ext_ax += nx * 175.0 * strength;
                ext_ay += ny * 135.0 * strength - 18.0 * strength;
                let z_push = if dz >= 0.0 { 0.14 } else { -0.14 };
                ext_az += z_push * strength;
                triggered_ripple = true;
                evade_urgency = evade_urgency.max(strength);
            }

            // Pick wandering tilt, vertical depth band target, 3D Z & float pause outside mutable borrow
            let mut new_wander: Option<(f32, f32, f32, Option<f32>, Option<f32>)> = None;
            if self.jellyfishes[idx].tilt_timer - dt <= 0.0 {
                let mut tilt_choice = self.rng.range_f32(-jprof.max_tilt, jprof.max_tilt);
                if jx < wl + 140.0 {
                    tilt_choice = tilt_choice.abs().max((jprof.max_tilt * 0.45).max(0.16));
                } else if jx > wr - 140.0 {
                    tilt_choice = -tilt_choice.abs().max((jprof.max_tilt * 0.45).max(0.16));
                }
                let next_pref_y = self.rng.range_f32(band_top, band_bot);
                let next_timer = self
                    .rng
                    .range_f32(jprof.wander_interval.0, jprof.wander_interval.1);
                let next_z = if self.rng.next_f32() < jprof.z_wander_chance {
                    Some(
                        self.rng
                            .range_f32(jprof.preferred_z_range.0, jprof.preferred_z_range.1),
                    )
                } else {
                    None
                };
                let next_pause = if self.rng.next_f32() < jprof.pause_chance {
                    Some(self.rng.range_f32(1.4, 3.2))
                } else {
                    None
                };
                new_wander = Some((tilt_choice, next_pref_y, next_timer, next_z, next_pause));
            }

            let jelly = &mut self.jellyfishes[idx];
            if triggered_ripple {
                let ripple_dur = if evade_urgency > 0.0 || jprof.cursor_response <= 0.0 {
                    1.1
                } else {
                    0.6
                };
                jelly.ripple_timer = jelly.ripple_timer.max(ripple_dur);
                jelly.pause_timer = 0.0;
                if ext_ax.abs() > 8.0 {
                    jelly.target_tilt =
                        (ext_ax * 0.012).clamp(-jprof.max_tilt.max(0.35), jprof.max_tilt.max(0.35));
                }
            } else {
                jelly.ripple_timer = (jelly.ripple_timer - dt).max(0.0);
                jelly.pause_timer = (jelly.pause_timer - dt).max(0.0);
            }

            jelly.tilt_timer -= dt;
            if let Some((tilt_choice, next_pref_y, next_timer, next_z, next_pause)) = new_wander {
                jelly.target_tilt = tilt_choice;
                jelly.preferred_y = next_pref_y;
                jelly.tilt_timer = next_timer;
                if let Some(pz) = next_z {
                    jelly.preferred_z = pz;
                }
                if let Some(pt) = next_pause {
                    jelly.pause_timer = pt;
                }
            }
            jelly.tilt += (jelly.target_tilt - jelly.tilt) * (1.8 * dt).min(1.0);

            let pausing = jelly.pause_timer > 0.0 && !triggered_ripple;
            let burst_ratio = (jelly.ripple_timer / 1.1).clamp(0.0, 1.0).max(evade_urgency);
            let ripple_boost = 1.0 + 0.65 * burst_ratio;
            jelly.pulse_phase =
                (jelly.pulse_phase + dt * jelly.pulse_freq * lighting.speed_mult * ripple_boost)
                    % TAU;
            let raw_pulse = (jelly.pulse_phase.sin() - 0.15).max(0.0);
            let pulse_power = if pausing { raw_pulse * 0.18 } else { raw_pulse };

            // Pulse-and-glide propulsion aligned with bell dome tilt + species custom steering
            let mut ax = ext_ax;
            let mut ay = ext_ay;
            if pulse_power > 0.0 {
                let thrust_boost = 1.0 + 0.65 * burst_ratio;
                ax += jelly.tilt.sin() * jprof.pulse_thrust * pulse_power * 2.1 * thrust_boost;
                ay += -jelly.tilt.cos() * jprof.pulse_thrust * pulse_power * 2.3 * thrust_boost;
            } else {
                // Gentle gravity settle & subtle ocean current drift during bell relaxation
                let relax_blend = 1.0 - 0.75 * burst_ratio;
                let current_vx = (time * 0.35 + jelly.drift_phase).sin() * jprof.drift_amp;
                ax += (current_vx - jelly.vx) * 1.1 * relax_blend;
                ay += (jprof.sink_speed - jelly.vy) * 1.4 * relax_blend;
            }

            let steer_ctx = JellyfishSteerContext {
                time,
                x: jelly.x,
                y: jelly.y,
                z: jelly.z,
                vx: jelly.vx,
                vy: jelly.vy,
                preferred_y: jelly.preferred_y,
                tilt: jelly.tilt,
                pulse_phase: jelly.pulse_phase,
                drift_phase: jelly.drift_phase,
                pausing,
            };
            let (custom_ax, custom_ay) = jvariant.custom_steer(&steer_ctx);
            ax += custom_ax;
            ay += custom_ay;

            // Soft boundary steering keeps jellyfish gracefully in open water
            let left_bound = wl + 64.0;
            let right_bound = (wr - 84.0).max(left_bound + 40.0);
            if jelly.x < left_bound {
                ax += ((left_bound - jelly.x) / 40.0).clamp(0.4, 2.0) * 32.0;
                jelly.target_tilt = jelly.target_tilt.abs().max(0.24);
            } else if jelly.x > right_bound {
                ax -= ((jelly.x - right_bound) / 40.0).clamp(0.4, 2.0) * 32.0;
                jelly.target_tilt = -jelly.target_tilt.abs().max(0.24);
            }

            if jelly.y < min_y + 24.0 {
                ay += ((min_y + 24.0 - jelly.y) / 36.0).clamp(0.3, 1.8) * 34.0;
            } else if jelly.y > max_y - 28.0 {
                ay -= ((jelly.y - (max_y - 28.0)) / 42.0).clamp(0.3, 1.8) * 42.0;
            }

            // Species-tuned water drag and max speed keep each jellyfish feeling unique
            let drag = (-jprof.water_drag * dt).exp();
            jelly.vx = (jelly.vx + ax * dt) * drag;
            jelly.vy = (jelly.vy + ay * dt) * drag;

            let speed_sq = jelly.vx * jelly.vx + jelly.vy * jelly.vy;
            let max_spd = jprof.max_speed * (1.0 + 0.55 * burst_ratio);
            if speed_sq > max_spd * max_spd {
                let s = max_spd / speed_sq.sqrt();
                jelly.vx *= s;
                jelly.vy *= s;
            }

            jelly.x += jelly.vx * dt;
            jelly.y += jelly.vy * dt;

            // Smooth 3D Z drift between background & mid-foreground planes
            let target_vz = ((jelly.preferred_z - jelly.z + ext_az) * 0.55).clamp(-0.14, 0.14);
            jelly.vz += (target_vz - jelly.vz) * (1.8 * dt).min(1.0);
            jelly.z = (jelly.z + jelly.vz * dt).clamp(0.06, 0.84);

            // Hard safety bounds
            if jelly.x < wl + 44.0 {
                jelly.x = wl + 44.0;
                jelly.vx = jelly.vx.abs().max(6.0);
            } else if jelly.x > wr - 64.0 {
                jelly.x = wr - 64.0;
                jelly.vx = -jelly.vx.abs().max(6.0);
            }

            if jelly.y < min_y {
                jelly.y = min_y;
                jelly.vy = jelly.vy.max(8.0);
            } else if jelly.y > max_y {
                jelly.y = max_y;
                jelly.vy = jelly.vy.min(-14.0);
            }

            // Update 6-segment trailing tentacle physics chain (head -> trailing tips)
            jelly.trail_x[0] = jelly.x;
            jelly.trail_y[0] = jelly.y;
            let seg_gap = 6.5 + jelly.z * 3.5;
            for k in 1..MAX_TENTACLE_SEGMENTS {
                let target_x = jelly.trail_x[k - 1] - jelly.tilt.sin() * (seg_gap * 0.25);
                let target_y = jelly.trail_y[k - 1] + seg_gap;
                let follow = ((7.5 - k as f32 * 0.65).clamp(3.0, 7.5) * dt).min(1.0);
                jelly.trail_x[k] += (target_x - jelly.trail_x[k]) * follow;
                jelly.trail_y[k] += (target_y - jelly.trail_y[k]) * follow;
            }
        }
    }

    fn update_whales(&mut self, dt: f32) {
        let mut wake_bubbles: [(f32, f32); 4] = [(0.0, 0.0); 4];
        let mut wake_count = 0usize;

        for whale in &mut self.active_whales {
            whale.x -= whale.speed * dt;
            whale.bob_phase += dt * 2.1;
            whale.anim_timer += dt * 3.0;
            if whale.anim_timer >= 1.0 {
                whale.anim_timer -= 1.0;
                whale.anim_frame ^= 1;
            }
            whale.bubble_timer -= dt;
            if whale.bubble_timer <= 0.0 {
                whale.bubble_timer = 0.28;
                if wake_count < wake_bubbles.len() {
                    wake_bubbles[wake_count] = (whale.x + 76.0, whale.y + 8.0);
                    wake_count += 1;
                }
            }
        }

        for &(bx, by) in &wake_bubbles[..wake_count] {
            self.spawn_bubble(bx, by);
        }

        // Remove whales only once the entire towed banner exits off the leftmost monitor
        let left_exit = self.world_left - 80.0;
        self.active_whales
            .retain(|w| w.x + (w.total_chars as f32) * 14.0 > left_exit);
    }

    fn update_bubbles(&mut self, dt: f32) {
        self.ambient_bubble_timer -= dt;
        if self.ambient_bubble_timer <= 0.0 {
            let rate = (1.0 / self.viewports.len().max(1) as f32).clamp(0.35, 1.0);
            self.ambient_bubble_timer = self.rng.range_f32(0.7 * rate, 1.9 * rate);
            if !self.viewports.is_empty() {
                let idx = self.rng.range_usize(0, self.viewports.len());
                let vp = self.viewports[idx];
                let bx = self
                    .rng
                    .range_f32(vp.left + 32.0, (vp.right - 32.0).max(vp.left + 40.0));
                let by = vp.bottom - 18.0;
                self.spawn_bubble(bx, by);
            }
        }

        let wt = self.world_top - 24.0;
        for b in &mut self.bubbles {
            b.age += dt;
            b.y -= b.vy * dt;
            b.x += (self.time * 3.2 + b.wobble_phase).sin() * 14.0 * dt;
        }
        self.bubbles.retain(|b| b.y > wt && b.age < b.max_age);
    }

    /// Emit all visible glyphs intersecting `vp` across 5 continuous-depth perspective planes (zero heap allocations).
    ///
    /// Emits `(x_px, y_px, text, rgb, alpha, scale_idx)` where `scale_idx` is `0..=4`:
    /// `0` = 10px (deepest background) -> `2` = 16px (mid) -> `4` = 23px (closest foreground glass).
    pub fn emit_draw_commands_for_viewport<F>(
        &self,
        vp: ViewportRect,
        cell_sizes: [(f32, f32); 5],
        ghost_mode: bool,
        mut emit: F,
    ) where
        F: FnMut(i32, i32, &str, Rgb, u8, usize),
    {
        let palette = self.theme.palette();
        let theme_idx = self.theme.index();
        let lighting = DayLighting::for_hour(self.day_night_mode, self.local_hour);
        let haze_rgb = lighting.apply(palette.water_haze, false);
        let ox = vp.left;
        let oy = vp.top;
        let vw = vp.width();
        let vh = vp.height();
        let margin_cull = 220.0_f32;
        let (mid_cw, mid_ch) = cell_sizes[2];
        let is_zen = self.tank_style == TankStyle::ZenMinimal;

        let emit_jellyfishes_on_plane = |plane: usize, emit: &mut F| {
            if is_zen || !self.jellyfish_enabled {
                return;
            }
            let mut utf8_jelly = [0u8; 4];
            for jelly in &self.jellyfishes {
                let plane_idx = z_to_scale_idx(jelly.z).min(4);
                if plane_idx != plane
                    || jelly.x < vp.left - margin_cull
                    || jelly.x > vp.right + margin_cull
                {
                    continue;
                }
                let char_scale = match plane_idx {
                    0 => 0usize,
                    1 | 2 => 1usize,
                    _ => 2usize,
                };
                let (cw, ch) = cell_sizes[char_scale];
                let pulse_sin = jelly.pulse_phase.sin();
                let pulse_state = if pulse_sin > 0.32 {
                    2u8
                } else if pulse_sin > -0.20 {
                    1u8
                } else {
                    0u8
                };
                let bell_lines = jelly.variant.bell_sprite(pulse_state);
                let jcolors = jelly.variant.colors(theme_idx, palette.jellyfish);
                let ripple_flash = jelly.ripple_timer > 0.0;
                let outer_rgb = apply_depth_haze_z(
                    lighting.apply(
                        if ripple_flash {
                            jcolors.spark
                        } else {
                            jcolors.bell_outer
                        },
                        false,
                    ),
                    haze_rgb,
                    jelly.z,
                );
                let core_rgb = apply_depth_haze_z(
                    lighting.apply(
                        if ripple_flash {
                            jcolors.spark
                        } else {
                            jcolors.bell_core
                        },
                        true,
                    ),
                    haze_rgb,
                    jelly.z,
                );
                let tentacle_rgb = apply_depth_haze_z(
                    lighting.apply(jcolors.tentacle, false),
                    haze_rgb,
                    jelly.z,
                );
                let spark_rgb =
                    apply_depth_haze_z(lighting.apply(jcolors.spark, true), haze_rgb, jelly.z);

                let bell_alpha = (118.0 + jelly.z * 130.0).clamp(112.0, 248.0) as u8;
                let sin_t = jelly.tilt.sin();
                let cos_t = jelly.tilt.cos();

                // 1. Render tilted 2-line bell dome centered around `(jelly.x, jelly.y)`
                for (row, &line) in bell_lines.iter().enumerate() {
                    let dy_row = (row as f32 - 0.5) * ch;
                    for (col, ch_glyph) in line.chars().enumerate() {
                        if ch_glyph == ' ' {
                            continue;
                        }
                        let dx_col = (col as f32 - 3.0) * cw;
                        let rx = dx_col * cos_t - dy_row * sin_t;
                        let ry = dx_col * sin_t + dy_row * cos_t;
                        let px = (jelly.x - ox + rx).round() as i32;
                        let py = (jelly.y - oy + ry).round() as i32;
                        let is_core = matches!(ch_glyph, '°' | 'o' | '◉' | '✦' | '·');
                        let rgb = if is_core { core_rgb } else { outer_rgb };
                        let g = ch_glyph.encode_utf8(&mut utf8_jelly);
                        emit(px, py, g, rgb, bell_alpha, char_scale);
                    }
                }

                // 2. Render 60 FPS trailing physics tentacles with per-strand wave phase
                let jprof = jelly.variant.profile();
                let tc = jprof.tentacle_count.max(1);
                let segs = jprof.tentacle_segments.min(MAX_TENTACLE_SEGMENTS);
                let depth_scale = 0.68 + jelly.z * 0.45;
                let base_y_off = ch * 1.15;

                for t_idx in 0..tc {
                    let strand_off = (t_idx as f32 - (tc as f32 - 1.0) * 0.5)
                        * jprof.tentacle_spacing
                        * depth_scale;
                    let mut prev_x = jelly.trail_x[0] + strand_off * cos_t;
                    for seg in 1..segs {
                        let seg_frac = seg as f32 / (segs.max(2) - 1) as f32;
                        let wave = (self.time * jprof.tentacle_wave_freq
                            + jelly.drift_phase
                            + t_idx as f32 * 1.15
                            - seg as f32 * 0.72)
                            .sin()
                            * (jprof.tentacle_wave_amp + seg as f32 * 0.85)
                            * depth_scale;
                        let cur_x = jelly.trail_x[seg] + strand_off * 0.85 + wave;
                        let cur_y = jelly.trail_y[seg] + base_y_off;
                        let dx_seg = cur_x - prev_x;
                        let is_tip = seg + 1 == segs;
                        let (glyph, rgb) = if is_tip {
                            if jelly.variant == JellyfishVariant::AbyssalComb
                                && (lighting.night_glow > 0.3 || ripple_flash)
                            {
                                ("✦", spark_rgb)
                            } else {
                                ("·", if ripple_flash { spark_rgb } else { tentacle_rgb })
                            }
                        } else if dx_seg > 2.2 {
                            ("\\", tentacle_rgb)
                        } else if dx_seg < -2.2 {
                            ("/", tentacle_rgb)
                        } else if (seg + t_idx) % 2 == 0 {
                            ("|", tentacle_rgb)
                        } else {
                            ("~", tentacle_rgb)
                        };
                        let seg_alpha = ((bell_alpha as f32) * (0.86 - seg_frac * 0.42))
                            .clamp(48.0, 220.0) as u8;
                        emit(
                            (cur_x - ox).round() as i32,
                            (cur_y - oy).round() as i32,
                            glyph,
                            rgb,
                            seg_alpha,
                            char_scale,
                        );
                        prev_x = cur_x;
                    }
                }
            }
        };

        let emit_predators_on_plane = |plane: usize, emit: &mut F| {
            if is_zen {
                return;
            }
            for pred in &self.predators {
                if z_to_scale_idx(pred.z) != plane
                    || pred.x < vp.left - margin_cull
                    || pred.x > vp.right + margin_cull
                {
                    continue;
                }
                let bob_y = pred.bob_phase.sin() * (3.0 + pred.z * 2.5);
                let visual_right = pred.turn_visual >= 0.0;
                let lines = pred.sprite_for_dir(visual_right);
                let biting = pred.is_biting();
                let excited = pred.is_lunging() || pred.enraged_timer > 0.0 || biting;
                let shark_colors = pred.variant.colors(
                    theme_idx,
                    palette.predator,
                    palette.predator_lunge,
                    biting,
                    excited,
                );
                let scale_factor = (0.58 + pred.z * 0.52)
                    * pred.variant.profile().length_scale.clamp(0.88, 1.16);
                let shark_amp = (if biting {
                    12.0
                } else if excited {
                    10.0
                } else {
                    7.2
                }) * scale_factor;

                emit_3d_spine_sprite(
                    lines,
                    ox,
                    oy,
                    bob_y,
                    cell_sizes,
                    visual_right,
                    pred.swim_phase,
                    pred.pitch,
                    &pred.spine_x,
                    &pred.spine_y,
                    &pred.spine_z,
                    shark_amp,
                    0.82,
                    1.60,
                    6.5 * scale_factor,
                    shark_colors,
                    lighting,
                    haze_rgb,
                    false,
                    self.time,
                    emit,
                );
            }
        };

        // ==================== PLANE 0: DEEPEST FAR BACKGROUND (10px) ====================
        for mote in &self.planktons {
            if (is_zen && !mote.bright)
                || mote.depth_layer != 0
                || mote.x < vp.left - 12.0
                || mote.x > vp.right + 12.0
                || mote.y < vp.top - 12.0
                || mote.y > vp.bottom + 12.0
            {
                continue;
            }
            let shimmer = 0.55 + 0.45 * (self.time * 2.1 + mote.drift_phase).sin();
            let alpha = (52.0 * shimmer * (1.0 + lighting.night_glow * 0.5)).clamp(24.0, 140.0) as u8;
            let color = apply_depth_haze_z(lighting.apply(palette.plankton, mote.bright), haze_rgb, 0.08);
            emit((mote.x - ox).round() as i32, (mote.y - oy).round() as i32, "·", color, alpha, 0);
        }

        emit_jellyfishes_on_plane(0, &mut emit);

        for fish in &self.fishes {
            if !self.tank_style.includes_species(fish.species)
                || z_to_scale_idx(fish.z) != 0
                || fish.x < vp.left - margin_cull
                || fish.x > vp.right + margin_cull
            {
                continue;
            }
            emit_fish_entity(fish, self.time, ox, oy, cell_sizes, theme_idx, lighting, haze_rgb, &mut emit);
        }
        emit_predators_on_plane(0, &mut emit);

        // ==================== PLANE 1: MID-FAR (13px) ====================
        emit_jellyfishes_on_plane(1, &mut emit);

        for fish in &self.fishes {
            if !self.tank_style.includes_species(fish.species)
                || z_to_scale_idx(fish.z) != 1
                || fish.x < vp.left - margin_cull
                || fish.x > vp.right + margin_cull
            {
                continue;
            }
            emit_fish_entity(fish, self.time, ox, oy, cell_sizes, theme_idx, lighting, haze_rgb, &mut emit);
        }
        emit_predators_on_plane(1, &mut emit);

        // ==================== PLANE 2: CENTER MID-GROUND (16px) ====================
        for mote in &self.planktons {
            if (is_zen && !mote.bright)
                || mote.depth_layer != 1
                || mote.x < vp.left - 12.0
                || mote.x > vp.right + 12.0
                || mote.y < vp.top - 12.0
                || mote.y > vp.bottom + 12.0
            {
                continue;
            }
            let shimmer = 0.55 + 0.45 * (self.time * 2.1 + mote.drift_phase).sin();
            let alpha = (82.0 * shimmer * (1.0 + lighting.night_glow * 0.45)).clamp(30.0, 170.0) as u8;
            let glyph = if mote.bright && lighting.night_glow > 0.4 {
                "°"
            } else {
                "·"
            };
            let color = lighting.apply(palette.plankton, mote.bright);
            emit((mote.x - ox).round() as i32, (mote.y - oy).round() as i32, glyph, color, alpha, 2);
        }

        emit_jellyfishes_on_plane(2, &mut emit);

        for fish in &self.fishes {
            if !self.tank_style.includes_species(fish.species)
                || z_to_scale_idx(fish.z) != 2
                || fish.x < vp.left - margin_cull
                || fish.x > vp.right + margin_cull
            {
                continue;
            }
            emit_fish_entity(fish, self.time, ox, oy, cell_sizes, theme_idx, lighting, haze_rgb, &mut emit);
        }

        emit_predators_on_plane(2, &mut emit);

        // ==================== PLANE 3: MID-NEAR (19px) ====================
        emit_jellyfishes_on_plane(3, &mut emit);

        for fish in &self.fishes {
            if !self.tank_style.includes_species(fish.species)
                || z_to_scale_idx(fish.z) != 3
                || fish.x < vp.left - margin_cull
                || fish.x > vp.right + margin_cull
            {
                continue;
            }
            emit_fish_entity(fish, self.time, ox, oy, cell_sizes, theme_idx, lighting, haze_rgb, &mut emit);
        }
        emit_predators_on_plane(3, &mut emit);

        // ==================== PLANE 4: CLOSEST FOREGROUND GLASS (23px) ====================
        emit_jellyfishes_on_plane(4, &mut emit);
        for mote in &self.planktons {
            if (is_zen && !mote.bright)
                || mote.depth_layer < 2
                || mote.x < vp.left - 16.0
                || mote.x > vp.right + 16.0
                || mote.y < vp.top - 16.0
                || mote.y > vp.bottom + 16.0
            {
                continue;
            }
            let shimmer = 0.55 + 0.45 * (self.time * 2.1 + mote.drift_phase).sin();
            let alpha = (96.0 * shimmer * (1.0 + lighting.night_glow * 0.45)).clamp(36.0, 185.0) as u8;
            let glyph = if mote.bright && lighting.night_glow > 0.35 {
                "°"
            } else {
                "·"
            };
            let color = lighting.apply(palette.plankton, mote.bright);
            emit((mote.x - ox).round() as i32, (mote.y - oy).round() as i32, glyph, color, alpha, 4);
        }

        for fish in &self.fishes {
            if !self.tank_style.includes_species(fish.species)
                || z_to_scale_idx(fish.z) < 4
                || fish.x < vp.left - margin_cull
                || fish.x > vp.right + margin_cull
            {
                continue;
            }
            emit_fish_entity(fish, self.time, ox, oy, cell_sizes, theme_idx, lighting, haze_rgb, &mut emit);
        }
        emit_predators_on_plane(4, &mut emit);

        // Delicate translucent rising bubbles (`·`, `°`, `◦`, `○`) capped at mid scale so they
        // never turn into heavy white `O` letters distracting from the fish.
        let bubble_color = lighting.apply(palette.bubble, false);
        for b in &self.bubbles {
            if b.x < vp.left - 24.0 || b.x > vp.right + 24.0 || b.y < vp.top - 24.0 || b.y > vp.bottom + 24.0 {
                continue;
            }
            let (symbol, b_scale) = if b.age < 1.2 {
                ("·", 0usize)
            } else if b.age < 3.0 {
                ("°", 1usize)
            } else if b.age < 5.5 {
                ("◦", 1usize)
            } else {
                ("○", 2usize)
            };
            let local_y = b.y - oy;
            let surface_fade = ((local_y / (vh * 0.18)).clamp(0.0, 1.0) * 132.0) as u8;
            let life_fade = (((b.max_age - b.age) / 1.8).clamp(0.0, 1.0) * 132.0) as u8;
            let alpha = surface_fade.min(life_fade).max(22);
            emit((b.x - ox).round() as i32, local_y.round() as i32, symbol, bubble_color, alpha, b_scale);
        }

        // Sinking food pellets
        let food_color = lighting.apply(palette.food, true);
        for f in &self.foods {
            if f.x < vp.left - 24.0 || f.x > vp.right + 24.0 || f.y < vp.top - 24.0 || f.y > vp.bottom + 24.0 {
                continue;
            }
            let symbol = if f.settled_time > 0.0 {
                "."
            } else if ((self.time * 4.0 + f.sway_phase) as i32) & 1 == 0 {
                "*"
            } else {
                "."
            };
            let fade = if f.settled_time > 3.5 {
                (((6.0 - f.settled_time) / 2.5).clamp(0.0, 1.0) * 240.0) as u8
            } else {
                245
            };
            emit(
                (f.x - ox - mid_cw * 0.5).round() as i32,
                (f.y - oy - mid_ch * 0.5).round() as i32,
                symbol,
                food_color,
                fade,
                2,
            );
        }

        // Shark bite impact particles (crimson burst sparks, water shockwave splash, sinking fishbone)
        for p in &self.bite_particles {
            if p.x < vp.left - 48.0
                || p.x > vp.right + 48.0
                || p.y < vp.top - 32.0
                || p.y > vp.bottom + 32.0
            {
                continue;
            }
            let progress = (p.age / p.max_age).clamp(0.0, 1.0);
            let alpha = (((1.0 - progress).powf(1.25)) * 245.0) as u8;
            if alpha > 10 {
                let rgb = match p.kind {
                    BiteParticleKind::Spark => palette.predator_lunge,
                    BiteParticleKind::Splash => bubble_color,
                    BiteParticleKind::Bone => (235, 244, 252),
                };
                let cw = cell_sizes[p.scale_idx].0;
                let half_w = (p.glyph.chars().count() as f32 * cw) * 0.5;
                let px = (p.x - ox - half_w).round() as i32;
                let py = (p.y - oy).round() as i32;
                emit(px, py, p.glyph, rgb, alpha, p.scale_idx);
            }
        }

        // Floating eat / growth / shiny / shark-bite popups (`*chomp*`, `*crunch*`, `*CHOMP!*`, `*shiny!*`)
        for popup in &self.eat_popups {
            if let Some(fish_idx) = popup.follow_fish {
                if self
                    .fishes
                    .get(fish_idx)
                    .is_none_or(|f| !self.tank_style.includes_species(f.species))
                {
                    continue;
                }
            }
            if popup.x < vp.left - 80.0
                || popup.x > vp.right + 80.0
                || popup.y < vp.top - 40.0
                || popup.y > vp.bottom + 40.0
            {
                continue;
            }
            let progress = (popup.age / popup.max_age).clamp(0.0, 1.0);
            let alpha = if progress < 0.15 {
                ((progress / 0.15) * 245.0) as u8
            } else {
                (((1.0 - progress) / 0.85).powf(1.3) * 245.0) as u8
            };
            if alpha > 8 {
                let popup_color = popup.color_override.unwrap_or(food_color);
                let half_w = (popup.text.chars().count() as f32 * mid_cw) * 0.5;
                let px = (popup.x - ox - half_w).round() as i32;
                let py = (popup.y - oy).round() as i32;
                emit(px, py, popup.text, popup_color, alpha, 2);
            }
        }

        // Alert Whales towing CLI / Webhook banners seamlessly across all monitors
        for whale in &self.active_whales {
            let whale_px_w = (whale.total_chars as f32) * mid_cw + 48.0;
            if whale.x > vp.right + 48.0 || whale.x + whale_px_w < vp.left - 48.0 {
                continue;
            }
            let bob_y = whale.bob_phase.sin() * 6.0;
            let bx = (whale.x - ox).round() as i32;
            let by = (whale.y - oy + bob_y).round() as i32;
            let row_h = mid_ch.round() as i32;

            let (spout0, spout1, tail_top, tail_mid, wave) = if whale.anim_frame == 0 {
                (
                    "      .",
                    "     \":\"",
                    "   ___:____     |\"\\/\"|",
                    " ,'        `.    \\  /",
                    "~^~^~^~^~^~^~^~^~^~^~^~",
                )
            } else {
                (
                    "     .o.",
                    "      :",
                    "   ___:____     |\"/\\\"|",
                    " ,'        `.    /  \\",
                    "^~^~^~^~^~^~^~^~^~^~^~^",
                )
            };

            let (whale_rgb, banner_rgb) = match whale.mood {
                AlertMood::Celebration => (
                    lighting.apply(palette.alert_ok, true),
                    lighting.apply(palette.alert_ok, true),
                ),
                AlertMood::Error => (
                    lighting.apply(palette.alert_err, true),
                    lighting.apply(palette.alert_err, true),
                ),
                AlertMood::Break | AlertMood::Normal => (
                    lighting.apply(palette.whale, false),
                    lighting.apply(palette.banner, true),
                ),
            };
            let wave_rgb = lighting.apply(palette.whale_wave, false);

            emit(bx, by, spout0, bubble_color, 235, 2);
            emit(bx, by + row_h, spout1, bubble_color, 240, 2);
            emit(bx, by + row_h * 2, tail_top, whale_rgb, 250, 2);
            emit(bx, by + row_h * 3, tail_mid, whale_rgb, 250, 2);
            emit(bx, by + row_h * 4, " |  O        \\___/  |", whale_rgb, 255, 2);
            let banner_x = bx + (21.0 * mid_cw).round() as i32;
            emit(banner_x, by + row_h * 4, &whale.banner_line, banner_rgb, 255, 2);
            emit(bx, by + row_h * 5, wave, wave_rgb, 215, 2);
        }

        // Subtle Feeding Mode indicator when Ghost Mode (Click-Through) is OFF
        if !ghost_mode {
            let hint = "[ FEEDING MODE: Left-Click desktop to drop food | Right-Click -> Ghost Mode ]";
            let hint_w = (hint.len() as f32) * mid_cw;
            let hx = ((vw - hint_w) * 0.5).max(16.0).round() as i32;
            emit(hx, 14, hint, lighting.apply(palette.hud, true), 235, 2);
        }
    }
}

/// Map continuous 3D depth `z` in `[0.0, 1.0]` to one of 5 smooth font-scale planes `0..=4`.
#[inline]
fn z_to_scale_idx(z: f32) -> usize {
    ((z.clamp(0.0, 0.999)) * 5.0) as usize
}

/// Continuously blend color toward deep underwater haze based on 3D depth `z` (`0.0 = far, 1.0 = near`).
#[inline]
fn apply_depth_haze_z(rgb: Rgb, haze: Rgb, z: f32) -> Rgb {
    let fog = (1.0 - z.clamp(0.0, 1.0)).powf(1.45) * 0.54;
    if fog <= 0.01 {
        return rgb;
    }
    let inv = 1.0 - fog;
    (
        ((rgb.0 as f32) * inv + (haze.0 as f32) * fog) as u8,
        ((rgb.1 as f32) * inv + (haze.1 as f32) * fog) as u8,
        ((rgb.2 as f32) * inv + (haze.2 as f32) * fog) as u8,
    )
}

/// Estimate real pixel body length of a fish at depth `z` so 3D spine segments match glyph width.
#[inline]
fn fish_body_length_px(species: FishSpecies, z: f32) -> f32 {
    let approx_cw = 6.2 + z.clamp(0.0, 1.0) * 6.8;
    let spans = species.approx_char_width().saturating_sub(1).max(2) as f32;
    spans * approx_cw
}

/// Rotate 3D `yaw` smoothly toward `target_yaw`; when reversing ~180°, bias the arc deeper if near
/// the front glass (`z > 0.5`) or closer if in the back (`z <= 0.5`) to form a true 3D U-turn.
#[inline]
fn step_yaw_3d(current: f32, target: f32, z: f32, max_step: f32) -> f32 {
    let mut diff = (target - current + PI).rem_euclid(TAU) - PI;
    if diff.abs() > 2.65 {
        // Near-180° reversal: explicitly steer through -PI/2 (away) or +PI/2 (closer)
        let preferred_sign = if z > 0.5 { -1.0 } else { 1.0 };
        let away_dir = if current.cos() >= 0.0 {
            preferred_sign
        } else {
            -preferred_sign
        };
        diff = away_dir * diff.abs();
    }
    let next = if diff.abs() <= max_step {
        target
    } else {
        current + diff.signum() * max_step
    };
    (next + PI).rem_euclid(TAU) - PI
}

/// True 3D distance-constrained spine solver (Follow-the-Leader FABRIK pass in `(X, Y, Z)`).
///
/// Joint `0` sits at the fish's head `(head_x, head_y, head_z)`. Every trailing joint `k` maintains
/// exact 3D Euclidean spacing `seg_len` from joint `k - 1` so when the fish arcs away or toward the
/// viewer, the head shrinks/grows first while the body and tail follow along a real 3D curve!
#[allow(clippy::too_many_arguments)]
fn update_spine_3d(
    sx: &mut [f32],
    sy: &mut [f32],
    sz: &mut [f32],
    head_x: f32,
    head_y: f32,
    head_z: f32,
    head_yaw: f32,
    body_len_px: f32,
) {
    let n = sx.len();
    if n < 2 {
        return;
    }
    let seg_len = (body_len_px / ((n - 1) as f32)).max(2.0);
    let back_x = -head_yaw.cos();
    let back_z = -head_yaw.sin();

    sx[0] = head_x;
    sy[0] = head_y;
    sz[0] = head_z;

    for k in 1..n {
        let mut dx = sx[k] - sx[k - 1];
        let mut dy = sy[k] - sy[k - 1];
        let mut dz_px = (sz[k] - sz[k - 1]) * TANK_DEPTH_PX;

        // Subtle neck stiffness on joint 1 keeps the head cleanly aligned with swimming direction
        if k == 1 {
            dx = dx * 0.72 + back_x * seg_len * 0.28;
            dz_px = dz_px * 0.72 + back_z * seg_len * 0.28;
        }
        // Keep vertical spine curvature graceful (avoid extreme vertical stretching on 3-line fish)
        dy *= 0.88;

        let dist = (dx * dx + dy * dy + dz_px * dz_px).sqrt();
        if dist > 0.001 {
            let inv = seg_len / dist;
            sx[k] = sx[k - 1] + dx * inv;
            sy[k] = sy[k - 1] + dy * inv;
            sz[k] = (sz[k - 1] + (dz_px * inv) / TANK_DEPTH_PX).clamp(0.02, 0.98);
        } else {
            sx[k] = sx[k - 1] + back_x * seg_len;
            sy[k] = sy[k - 1];
            sz[k] = (sz[k - 1] + (back_z * seg_len) / TANK_DEPTH_PX).clamp(0.02, 0.98);
        }
    }
}

/// Sample 3D spine point `(x, y, z)` and normalized `(tx, tz)` horizontal tangent at `s in [0, 1]`.
#[inline]
fn sample_spine_3d(
    sx: &[f32],
    sy: &[f32],
    sz: &[f32],
    s: f32,
) -> (f32, f32, f32, f32, f32) {
    let n = sx.len();
    if n < 2 {
        return (sx[0], sy[0], sz[0], 1.0, 0.0);
    }
    let scaled = s.clamp(0.0, 1.0) * ((n - 1) as f32);
    let idx = (scaled as usize).min(n - 2);
    let frac = scaled - (idx as f32);

    let px = sx[idx] + (sx[idx + 1] - sx[idx]) * frac;
    let py = sy[idx] + (sy[idx + 1] - sy[idx]) * frac;
    let pz = sz[idx] + (sz[idx + 1] - sz[idx]) * frac;

    // Forward tangent pointing from tail toward head (`idx` minus `idx+1`)
    let tx_raw = sx[idx] - sx[idx + 1];
    let tz_raw = (sz[idx] - sz[idx + 1]) * TANK_DEPTH_PX;
    let tlen = (tx_raw * tx_raw + tz_raw * tz_raw).sqrt();
    let (tx, tz) = if tlen > 0.001 {
        (tx_raw / tlen, tz_raw / tlen)
    } else {
        (1.0, 0.0)
    };
    (px, py, pz, tx, tz)
}

#[allow(clippy::too_many_arguments)]
fn emit_fish_entity<F>(
    fish: &Fish,
    time: f32,
    ox: f32,
    oy: f32,
    cell_sizes: [(f32, f32); 5],
    theme_idx: usize,
    lighting: DayLighting,
    haze_rgb: Rgb,
    emit: &mut F,
) where
    F: FnMut(i32, i32, &str, Rgb, u8, usize),
{
    let profile = fish.species.profile();
    let z = fish.z.clamp(0.0, 1.0);
    let wave_depth_scale = 0.62 + z * 0.64;
    let bob_y = (time * fish.bob_freq + fish.bob_phase).sin() * fish.bob_amp * wave_depth_scale;
    let eating = fish.eating_timer > 0.0;
    let visual_right = fish.turn_visual >= 0.0;
    let lines = fish.species.sprite(visual_right, fish.anim_frame, eating);

    let maturity_boost = if fish.meals_eaten >= 3 { 1.12 } else { 1.0 };
    let speed_now = (fish.vx * fish.vx + fish.vy * fish.vy).sqrt();
    let energy_amp =
        (0.78 + 0.36 * (speed_now / profile.base_speed.max(1.0))).clamp(0.75, 1.45) * maturity_boost;

    let colors = fish.species.colors(theme_idx, fish.color_idx, fish.is_shiny);

    emit_3d_spine_sprite(
        lines,
        ox,
        oy,
        bob_y,
        cell_sizes,
        visual_right,
        fish.swim_phase,
        fish.pitch,
        &fish.spine_x,
        &fish.spine_y,
        &fish.spine_z,
        profile.wave_amp * energy_amp * wave_depth_scale,
        profile.wave_cycles,
        profile.wave_power,
        profile.max_pitch_px * wave_depth_scale,
        colors,
        lighting,
        haze_rgb,
        fish.is_shiny,
        time,
        emit,
    );
}

/// Zero-allocation true 3D perspective sprite renderer driven by the distance-constrained 3D spine.
///
/// Key 3D effects computed per individual glyph:
/// - **Per-glyph 3D coordinates `(sx, sy, sz)`**: head & tail independently bend along the 3D U-turn path.
/// - **Per-glyph perspective font scale**: head grows larger than tail when approaching, and shrinks
///   smaller than tail when diving into the deep background.
/// - **3D lateral tail wave**: perpendicular to the `(X, Z)` body tangent, so when swimming away/toward
///   the viewer the tail visibly whips left-and-right on screen!
/// - **Per-glyph depth occlusion order**: draws back-to-front (head->tail when retreating, tail->head when approaching).
#[allow(clippy::too_many_arguments)]
fn emit_3d_spine_sprite<F>(
    lines: &[&str],
    ox: f32,
    oy: f32,
    bob_y: f32,
    cell_sizes: [(f32, f32); 5],
    visual_right: bool,
    swim_phase: f32,
    pitch: f32,
    spine_x: &[f32],
    spine_y: &[f32],
    spine_z: &[f32],
    wave_amp: f32,
    wave_cycles: f32,
    wave_power: f32,
    max_pitch_px: f32,
    colors: SpeciesColors,
    lighting: DayLighting,
    haze_rgb: Rgb,
    is_shiny: bool,
    time: f32,
    emit: &mut F,
) where
    F: FnMut(i32, i32, &str, Rgb, u8, usize),
{
    let row_count = lines.len();
    if row_count == 0 || spine_x.is_empty() {
        return;
    }

    let mut max_cols = 1usize;
    for &line in lines {
        max_cols = max_cols.max(line.chars().count());
    }
    let span_cols = (max_cols.saturating_sub(1)).max(1) as f32;
    let center_row = (row_count as f32 - 1.0) * 0.5;

    // Determine back-to-front column iteration order for accurate 3D self-occlusion!
    let z_head = spine_z[0];
    let z_tail = spine_z[spine_z.len() - 1];
    let retreating = z_head < z_tail;
    // When facing right, col 0 = tail, col max-1 = head.
    // Draw from far end to near end:
    // - retreating (head is far, tail is near): draw head -> tail
    // - approaching (tail is far, head is near): draw tail -> head
    let col_left_to_right = if visual_right {
        !retreating // tail(0) -> head(max-1) when approaching; head(max-1) -> tail(0) when retreating
    } else {
        retreating // head(0) -> tail(max-1) when retreating; tail(max-1) -> head(0) when approaching
    };

    let mut utf8_buf = [0u8; 4];

    for step in 0..max_cols {
        let col_idx = if col_left_to_right {
            step
        } else {
            max_cols - 1 - step
        };

        // Normalized position along spine: 0.0 = head, 1.0 = tail tip
        let s = if visual_right {
            1.0 - (col_idx as f32 / span_cols)
        } else {
            col_idx as f32 / span_cols
        }
        .clamp(0.0, 1.0);

        let (sx, sy, sz, tx, tz) = sample_spine_3d(spine_x, spine_y, spine_z, s);
        // Compact 5-line predators step down one font tier and cap at mid scale (2)
        // so they stay sleek & proportional alongside smaller 1..3-line reef fish.
        let char_scale = if row_count >= 5 {
            z_to_scale_idx(sz).saturating_sub(1).min(2)
        } else {
            z_to_scale_idx(sz)
        };
        let (char_cw, char_ch) = cell_sizes[char_scale];
        let char_alpha = (112.0 + sz * 143.0).clamp(112.0, 255.0) as u8;

        // Horizontal normal perpendicular to body tangent in (X, Z) plane:
        // When swimming horizontally (tz=0), nx=0; when diving into depth (|tz|=1), |nx|=1 -> lateral tail whip!
        let nx = -tz;
        let wave_env = 0.10 + 0.90 * s.powf(wave_power);
        let pitch_y = (0.5 - s) * 2.0 * pitch * max_pitch_px;

        for (row_idx, &line) in lines.iter().enumerate() {
            let Some(ch) = line.chars().nth(col_idx) else {
                continue;
            };
            if ch == ' ' {
                continue;
            }

            let row_offset = (row_idx as f32) - center_row;
            // For tall multi-line predators (7 lines), keep the entire caudal tail strictly in-phase
            // so the upper & lower lobes never shear apart, while dorsal/pectoral fins lag smoothly.
            let fin_lag = if row_count >= 5 {
                if row_offset.abs() > 1.5 && s < 0.72 {
                    0.14
                } else {
                    0.0
                }
            } else if row_offset.abs() > 0.25 {
                0.16
            } else {
                0.0
            };
            let wave_sin = (swim_phase - s * wave_cycles * TAU - fin_lag).sin();
            let wave_val = wave_sin * wave_amp * wave_env;
            // Subtle 3D lateral tail foreshortening for tall shark silhouettes: as the tail sweeps
            // left/right across the Z-axis, the caudal fin gently compresses forward in X like real 3D perspective.
            let tail_foreshorten_x = if row_count >= 5 && s > 0.64 {
                let tail_t = ((s - 0.64) / 0.36).clamp(0.0, 1.0);
                let forward_sign = if visual_right { 1.0 } else { -1.0 };
                forward_sign * wave_sin.abs() * wave_amp * 0.34 * tail_t * tx.abs()
            } else {
                0.0
            };
            let wave_x = nx * wave_val * 0.92 + tail_foreshorten_x;
            let wave_y = wave_val * (0.68 * tx.abs() + 0.25);

            let px = (sx - ox + wave_x - char_cw * 0.5).round() as i32;
            let py = (sy - oy + bob_y + row_offset * char_ch + wave_y + pitch_y - char_ch * 0.5)
                .round() as i32;

            let role = classify_glyph_role(ch);
            let mut rgb = colors.pick(role);
            let emissive = matches!(role, ColorRole::Eye | ColorRole::Fin) || is_shiny;
            rgb = lighting.apply(rgb, emissive);
            rgb = apply_depth_haze_z(rgb, haze_rgb, sz);

            if is_shiny {
                let sparkle = (time * 5.0 - s * 4.0).sin().max(0.0) * 32.0;
                rgb = (
                    (rgb.0 as f32 + sparkle).min(255.0) as u8,
                    (rgb.1 as f32 + sparkle).min(255.0) as u8,
                    (rgb.2 as f32 + sparkle * 0.7).min(255.0) as u8,
                );
            }

            let glyph = ch.encode_utf8(&mut utf8_buf);
            emit(px, py, glyph, rgb, char_alpha, char_scale);
        }
    }
}

fn vertical_bounds_in(viewports: &[ViewportRect], x: f32) -> (f32, f32) {
    let mut found = false;
    let mut min_top = f32::INFINITY;
    let mut max_bottom = f32::NEG_INFINITY;

    for vp in viewports {
        if x >= vp.left && x <= vp.right {
            found = true;
            min_top = min_top.min(vp.top);
            max_bottom = max_bottom.max(vp.bottom);
        }
    }
    if found {
        return (min_top, max_bottom);
    }

    let mut best_vp = viewports[0];
    let mut best_dist = f32::INFINITY;
    for &vp in viewports {
        let d = if x < vp.left {
            vp.left - x
        } else {
            x - vp.right
        };
        if d < best_dist {
            best_dist = d;
            best_vp = vp;
        }
    }
    (best_vp.top, best_vp.bottom)
}

fn normalize_viewports(mut viewports: Vec<ViewportRect>) -> Vec<ViewportRect> {
    viewports.retain(|vp| vp.right > vp.left && vp.bottom > vp.top);
    if viewports.is_empty() {
        viewports.push(ViewportRect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        });
    }
    viewports
}

fn compute_world_bounds(viewports: &[ViewportRect]) -> (f32, f32, f32, f32) {
    let mut wl = f32::INFINITY;
    let mut wt = f32::INFINITY;
    let mut wr = f32::NEG_INFINITY;
    let mut wb = f32::NEG_INFINITY;
    for vp in viewports {
        wl = wl.min(vp.left);
        wt = wt.min(vp.top);
        wr = wr.max(vp.right);
        wb = wb.max(vp.bottom);
    }
    (wl, wt, wr, wb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_ecosystem_and_updates_without_nan() {
        let mut aq = Aquarium::new(1920.0, 1080.0, 42);
        assert!(aq.fish_count() >= 10);
        for _ in 0..180 {
            aq.update(1.0 / 30.0);
        }
        for fish in &aq.fishes {
            assert!(fish.x.is_finite() && fish.y.is_finite());
            assert!(fish.x >= 0.0 && fish.x <= 1920.0);
            assert!(fish.y >= 0.0 && fish.y <= 1080.0);
        }
    }

    #[test]
    fn fish_detects_and_consumes_dropped_food() {
        let mut aq = Aquarium::new(1280.0, 720.0, 7);
        let target_x = aq.fishes[0].x + 60.0;
        let target_y = aq.fishes[0].y;
        aq.drop_food_at(target_x, target_y, 1);
        assert_eq!(aq.food_count(), 1);

        for _ in 0..240 {
            aq.update(1.0 / 30.0);
            if aq.food_count() == 0 {
                break;
            }
        }
        assert_eq!(aq.food_count(), 0, "Nearby fish should swim to and eat food");
        assert!(
            !aq.eat_popups.is_empty(),
            "Consuming food should spawn a floating ASCII eat popup"
        );

        // Popups should gracefully float upward and expire
        for _ in 0..120 {
            aq.update(1.0 / 60.0);
        }
        assert!(
            aq.eat_popups.is_empty(),
            "Eat popups should fade out and clear after max_age"
        );
    }

    #[test]
    fn every_species_has_distinct_profile_valid_sprites_and_fluid_wave_rendering() {
        let mut aq = Aquarium::new(1920.0, 1080.0, 31415);
        for species in FishSpecies::ALL {
            let p = species.profile();
            assert!(!p.name.is_empty());
            assert!(p.base_speed > 0.0 && p.wave_amp > 0.0 && p.turn_duration > 0.0);
            assert!(p.depth_min >= 0.0 && p.depth_max <= 1.0 && p.depth_min < p.depth_max);
            assert!(!p.eat_words.is_empty());
            for facing in [true, false] {
                for frame in [0usize, 1usize] {
                    for eating in [false, true] {
                        let lines = species.sprite(facing, frame, eating);
                        assert_eq!(lines.len(), species.line_count());
                        assert!(lines.iter().any(|l| !l.trim().is_empty()));
                    }
                }
            }
            aq.spawn_fish_in_viewport(
                ViewportRect {
                    left: 0.0,
                    top: 0.0,
                    right: 1920.0,
                    bottom: 1080.0,
                },
                species,
            );
        }

        // Verify behavioral differentiation across species
        assert!(
            FishSpecies::Minnow.profile().base_speed > FishSpecies::Angelfish.profile().base_speed
        );
        assert!(
            FishSpecies::Betta.profile().wave_amp > FishSpecies::Minnow.profile().wave_amp
        );
        assert!(
            FishSpecies::ReefTang.profile().depth_max > FishSpecies::Minnow.profile().depth_max
        );

        // Simulate at 60 FPS and ensure undulating per-character draw emission stays finite & non-empty
        for _ in 0..180 {
            aq.update(1.0 / 60.0);
        }
        let mut emitted = 0usize;
        aq.emit_draw_commands_for_viewport(
            ViewportRect {
                left: 0.0,
                top: 0.0,
                right: 1920.0,
                bottom: 1080.0,
            },
            [
                (6.0, 11.0),
                (7.0, 14.0),
                (9.0, 18.0),
                (11.0, 21.0),
                (13.0, 25.0),
            ],
            true,
            |_x, _y, text, _rgb, alpha, scale_idx| {
                assert!(!text.is_empty());
                assert!(alpha > 0);
                assert!(scale_idx <= 4);
                emitted += 1;
            },
        );
        assert!(emitted > 100, "Undulating renderer should emit per-character glyphs");
    }

    #[test]
    fn alert_whale_tows_formatted_banner_and_exits() {
        let mut aq = Aquarium::new(1000.0, 700.0, 99);
        aq.push_alert("cargo build done\r\n");
        assert_eq!(aq.active_whale_count(), 1);
        assert_eq!(aq.active_whales[0].mood, AlertMood::Celebration);
        assert!(aq.active_whales[0]
            .banner_line
            .contains("[ OK | cargo build done ]"));
        assert!(aq.celebration_timer > 0.0);

        for _ in 0..600 {
            aq.update(1.0 / 30.0);
        }
        assert_eq!(aq.active_whale_count(), 0, "Whale should swim cleanly offscreen");
    }

    #[test]
    fn ipc_moods_trigger_error_enrage_and_break_alert() {
        let mut aq = Aquarium::new(1280.0, 720.0, 101);
        aq.push_alert("err: unit tests failed");
        assert_eq!(aq.active_whale_count(), 1);
        assert_eq!(aq.active_whales[0].mood, AlertMood::Error);
        assert!(aq.predators[0].enraged_timer > 0.0);

        aq.push_alert("break: drink water");
        assert_eq!(aq.active_whale_count(), 2);
        assert_eq!(aq.active_whales[1].mood, AlertMood::Break);
        assert!(aq.active_whales[1]
            .banner_line
            .contains("[ BREAK | drink water ]"));
    }

    #[test]
    fn day_night_lighting_cursor_wildlife_and_multicolor_depth_work() {
        let day = DayLighting::for_hour(DayNightMode::Auto, 13.0);
        let dusk = DayLighting::for_hour(DayNightMode::Auto, 18.5);
        let night = DayLighting::for_hour(DayNightMode::Auto, 23.0);
        assert!(day.speed_mult > night.speed_mult);
        assert!(night.night_glow > day.night_glow);
        assert!(dusk.tint.0 > dusk.tint.2);

        let mut aq = Aquarium::new(1600.0, 900.0, 2027);
        assert!(!aq.planktons.is_empty(), "Should spawn drifting plankton");

        // Place desktop cursor near a shy Minnow and verify pushback steering
        let minnow_idx = aq
            .fishes
            .iter()
            .position(|f| f.species == FishSpecies::Minnow)
            .expect("Minnow exists");
        aq.fishes[minnow_idx].x = 500.0;
        aq.fishes[minnow_idx].y = 300.0;
        aq.fishes[minnow_idx].vx = 0.0;
        aq.set_desktop_cursor(Some((470.0, 300.0)));
        aq.update(1.0 / 30.0);
        assert!(
            aq.fishes[minnow_idx].vx > 0.0,
            "Shy Minnow should gently dart away from desktop cursor"
        );

        // Verify continuous 3D depth & 3D spine bend: head goes deeper than tail while retreating!
        let test_idx = aq
            .fishes
            .iter()
            .position(|f| f.species == FishSpecies::FancyKoi)
            .expect("FancyKoi exists");
        aq.fishes[test_idx].z = 0.90;
        aq.fishes[test_idx].preferred_z = 0.12;
        aq.fishes[test_idx].vz = -0.35;
        aq.fishes[test_idx].yaw = -PI * 0.45; // actively curving away into the deep background
        let initial_scale = z_to_scale_idx(aq.fishes[test_idx].z);
        for _ in 0..40 {
            aq.update(1.0 / 60.0);
        }
        assert!(
            aq.fishes[test_idx].spine_z[0] < aq.fishes[test_idx].spine_z[7],
            "When swimming deeper away, head joint should be deeper (smaller) than trailing tail joint"
        );
        for _ in 0..140 {
            aq.update(1.0 / 60.0);
        }
        let final_scale = z_to_scale_idx(aq.fishes[test_idx].z);
        assert!(
            final_scale < initial_scale,
            "Fish swimming deeper into background should visibly shrink across perspective scales"
        );

        // Verify 5-scale Z-depth emits Far, Mid, and Near planes & multicolor glyphs
        let mut saw_scales = [false; 5];
        let mut distinct_colors: Vec<Rgb> = Vec::new();
        aq.emit_draw_commands_for_viewport(
            ViewportRect {
                left: 0.0,
                top: 0.0,
                right: 1600.0,
                bottom: 900.0,
            },
            [
                (6.0, 11.0),
                (7.0, 14.0),
                (9.0, 18.0),
                (11.0, 21.0),
                (13.0, 25.0),
            ],
            true,
            |_x, _y, _text, rgb, _alpha, scale_idx| {
                saw_scales[scale_idx.min(4)] = true;
                if !distinct_colors.contains(&rgb) {
                    distinct_colors.push(rgb);
                }
            },
        );
        assert!(
            saw_scales[0] && saw_scales[2] && saw_scales[4],
            "Should emit Far (0), Mid (2), and Near (4) perspective planes"
        );
        assert!(
            distinct_colors.len() >= 8,
            "Multicolor masks should emit rich distinct colors"
        );
    }

    #[test]
    fn sanitize_strips_control_chars_and_clamps_long_text() {
        assert_eq!(sanitize_alert_message("  hello\t\nworld  "), "hello world");
        let long = "a".repeat(200);
        let sanitized = sanitize_alert_message(&long);
        assert!(sanitized.ends_with("..."));
        assert!(sanitized.len() <= 100);
    }

    #[test]
    fn schooling_fish_populate_and_stay_valid() {
        let mut aq = Aquarium::new(1920.0, 1080.0, 123);
        let schooling_count = aq
            .fishes
            .iter()
            .filter(|f| f.species.is_schooling())
            .count();
        assert!(schooling_count >= 12, "Should spawn dense schools of Minnow and StarTetra");

        for _ in 0..240 {
            aq.update(1.0 / 30.0);
        }
        for fish in &aq.fishes {
            assert!(fish.x.is_finite() && fish.y.is_finite());
        }
    }

    #[test]
    fn predator_triggers_panic_flee_in_nearby_minnow() {
        let mut aq = Aquarium::new(1600.0, 900.0, 55);
        assert_eq!(aq.predators.len(), 1);
        // Position a Minnow right in front of the predator shark
        let shark_x = aq.predators[0].x;
        let shark_y = aq.predators[0].y;
        let minnow_idx = aq
            .fishes
            .iter()
            .position(|f| f.species == FishSpecies::Minnow)
            .expect("Minnow should exist");
        aq.fishes[minnow_idx].x = (shark_x + 60.0).min(1500.0);
        aq.fishes[minnow_idx].y = shark_y;
        aq.fishes[minnow_idx].panic_timer = 0.0;

        aq.update(1.0 / 30.0);
        assert!(
            aq.fishes[minnow_idx].panic_timer > 0.0,
            "Minnow near predator shark should trigger panic flee reflex"
        );

        aq.set_predator_enabled(false);
        assert!(aq.predators.is_empty());
    }

    #[test]
    fn unified_dual_monitor_tank_allows_cross_monitor_swimming() {
        let secondary = ViewportRect {
            left: -2560.0,
            top: -130.0,
            right: 0.0,
            bottom: 1410.0,
        };
        let primary = ViewportRect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1032.0,
        };
        let mut aq = Aquarium::new_with_viewports(vec![primary, secondary], 2026);
        assert!(aq.fish_count() >= 24, "Dual-monitor tank should scale fish count up");
        assert_eq!(aq.predators.len(), 2, "Wide dual-monitor tank should have 2 sharks");

        // Place a fish near the seam on the secondary monitor swimming right toward primary
        aq.fishes[0].x = -40.0;
        aq.fishes[0].y = 400.0;
        aq.fishes[0].vx = 90.0;
        aq.fishes[0].preferred_dir_x = 1.0;

        for _ in 0..45 {
            aq.update(1.0 / 30.0);
        }
        assert!(
            aq.fishes[0].x > 0.0,
            "Fish should swim seamlessly across X=0 from secondary monitor to primary monitor"
        );
    }

    #[test]
    fn unified_whale_swims_across_all_monitors() {
        let secondary = ViewportRect {
            left: -2560.0,
            top: -130.0,
            right: 0.0,
            bottom: 1410.0,
        };
        let primary = ViewportRect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1032.0,
        };
        let mut aq = Aquarium::new_with_viewports(vec![primary, secondary], 77);
        aq.push_alert("dual monitor whale");
        assert_eq!(aq.active_whale_count(), 1);
        assert!(aq.active_whales[0].x > 1920.0);

        let mut crossed_into_secondary = false;
        for _ in 0..1400 {
            aq.update(1.0 / 30.0);
            if let Some(w) = aq.active_whales.first() {
                if w.x < -100.0 {
                    crossed_into_secondary = true;
                }
            }
        }
        assert!(crossed_into_secondary, "Whale should cross from primary into secondary monitor");
        assert_eq!(aq.active_whale_count(), 0, "Whale should exit past leftmost edge");
    }

    #[test]
    fn themes_provide_distinct_palettes() {
        assert_ne!(
            Theme::MatrixGreen.palette().whale,
            Theme::AmberTerminal.palette().whale
        );
        assert_ne!(
            Theme::AmberTerminal.palette().whale,
            Theme::OceanCyan.palette().whale
        );
        assert_ne!(
            FishSpecies::FancyKoi.colors(Theme::OceanCyan.index(), 0, false),
            FishSpecies::FancyKoi.colors(Theme::MatrixGreen.index(), 0, false)
        );
    }

    #[test]
    fn zen_minimal_reduces_density_and_bubbles_stay_translucent() {
        let vp = ViewportRect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let mut aq = Aquarium::new_with_viewports(vec![vp], 999);

        // Ambient bubbles should still rise from the bottom edge without seaweed
        for _ in 0..90 {
            aq.update(1.0 / 30.0);
        }
        assert!(!aq.bubbles.is_empty(), "Ambient bubbles should still spawn along viewport bottom");

        // Spawn an aged bubble to verify thin circle glyph & soft translucent alpha
        aq.bubbles.push(Bubble {
            x: 640.0,
            y: 400.0,
            vy: 30.0,
            wobble_phase: 0.0,
            age: 6.2,
            max_age: 10.0,
        });

        let cell_sizes = [(6.0, 10.0), (8.0, 13.0), (10.0, 16.0), (12.0, 19.0), (14.0, 23.0)];
        let mut full_glyphs = 0usize;
        let mut saw_circle_bubble = false;
        aq.emit_draw_commands_for_viewport(vp, cell_sizes, true, |_x, _y, text, _rgb, alpha, scale| {
            full_glyphs += 1;
            if text == "○" {
                saw_circle_bubble = true;
                assert!(scale <= 2, "Bubble circle should never exceed mid scale 2");
                assert!(alpha <= 135, "Bubble alpha should stay softly translucent");
            }
            assert_ne!(text, "O", "Old heavy 'O' bubble should no longer be emitted");
        });
        assert!(saw_circle_bubble, "Aged bubble should emit thin circle glyph '○'");

        aq.set_tank_style(TankStyle::ZenMinimal);
        assert!(TankStyle::ZenMinimal.includes_species(FishSpecies::Minnow));
        assert!(TankStyle::ZenMinimal.includes_species(FishSpecies::StarTetra));
        assert!(TankStyle::ZenMinimal.includes_species(FishSpecies::Betta));
        assert!(!TankStyle::ZenMinimal.includes_species(FishSpecies::ReefTang));
        let mut zen_glyphs = 0usize;
        aq.emit_draw_commands_for_viewport(vp, cell_sizes, true, |_x, _y, _text, _rgb, _alpha, _scale| {
            zen_glyphs += 1;
        });
        assert!(
            zen_glyphs > 30 && zen_glyphs * 10 < full_glyphs * 7,
            "ZenMinimal ({zen_glyphs}) should reduce visual clutter vs FullEcosystem ({full_glyphs}) while keeping flowing schools"
        );
    }

    #[test]
    fn food_requires_visible_fish_mouth_contact() {
        let mut aq = Aquarium::new(1280.0, 720.0, 314);
        aq.set_tank_style(TankStyle::ZenMinimal);
        // Move all visible fish far away, place a hidden Classic fish right on top of the food
        for f in &mut aq.fishes {
            if TankStyle::ZenMinimal.includes_species(f.species) {
                f.x = 1200.0;
                f.y = 600.0;
                f.spine_x = [1200.0; 8];
                f.spine_y = [600.0; 8];
            } else {
                f.x = 300.0;
                f.y = 300.0;
                f.z = 0.7;
                f.spine_x = [300.0; 8];
                f.spine_y = [300.0; 8];
            }
        }
        aq.foods.clear();
        aq.foods.push(FoodPellet {
            x: 300.0,
            y: 300.0,
            vy: 0.0,
            sway_phase: 0.0,
            age: 0.0,
            settled_time: 0.0,
            eaten: false,
        });
        aq.update(1.0 / 60.0);
        assert_eq!(
            aq.food_count(),
            1,
            "Hidden fish in ZenMinimal must never eat food invisibly"
        );

        // Place a visible Koi 22px away from food -> should NOT eat yet before mouth arrives
        let koi = aq
            .fishes
            .iter_mut()
            .find(|f| f.species == FishSpecies::FancyKoi)
            .expect("FancyKoi exists");
        koi.x = 260.0;
        koi.y = 300.0;
        koi.z = 0.7;
        koi.bob_amp = 0.0;
        koi.pitch = 0.0;
        koi.spine_x = [278.0; 8]; // mouth is 22px away from x=300
        koi.spine_y = [300.0; 8];
        aq.update(1.0 / 60.0);
        assert_eq!(
            aq.food_count(),
            1,
            "Fish whose mouth is still 22px away should not eat the pellet early"
        );
    }

    #[test]
    fn shiny_fish_and_popup_stay_visible_and_aligned() {
        let mut aq = Aquarium::new(1280.0, 720.0, 2026);
        aq.set_tank_style(TankStyle::ZenMinimal);
        for _ in 0..8 {
            aq.spawn_shiny_fish();
            let last_fish = aq.fishes.last().expect("shiny fish spawned");
            assert!(
                TankStyle::ZenMinimal.includes_species(last_fish.species),
                "Shiny fish spawned in ZenMinimal must be a visible species"
            );
        }

        // Advance simulation and verify the latest `*shiny!*` popup tracks its fish smoothly
        for _ in 0..25 {
            aq.update(1.0 / 60.0);
        }
        let popup = aq
            .eat_popups
            .iter()
            .rev()
            .find(|p| p.text == "*shiny!*")
            .expect("*shiny!* popup should exist");
        let tracked_idx = popup.follow_fish.expect("*shiny!* popup should track its fish");
        let fish = &aq.fishes[tracked_idx];
        assert!(
            (popup.x - fish.x).abs() < 1.5,
            "*shiny!* popup x={} should stay aligned above tracked fish x={}",
            popup.x,
            fish.x
        );
    }

    #[test]
    fn shark_catches_eats_prey_and_spawns_bite_effects_and_respawn() {
        let mut aq = Aquarium::new(1280.0, 720.0, 9001);
        let initial_count = aq.fishes.len();
        let target_idx = aq
            .fishes
            .iter()
            .position(|f| f.species == FishSpecies::Minnow && !f.is_shiny)
            .expect("At least one non-shiny Minnow should exist");

        // Position shark mouth right on top of the prey at matching 3D depth in Chase state
        let (tx, ty, tz) = {
            let f = &aq.fishes[target_idx];
            (f.x, f.y, f.z)
        };
        let pred = &mut aq.predators[0];
        pred.yaw = 0.0;
        pred.facing_right = true;
        pred.turn_visual = 1.0;
        pred.z = tz;
        pred.preferred_z = tz;
        let (mx, my) = pred.mouth_pos();
        pred.x += tx - mx;
        pred.y += ty - my;
        pred.state = PredatorState::Chase {
            target_idx,
            timer: 2.5,
        };

        aq.update(1.0 / 60.0);

        assert_eq!(aq.fishes.len(), initial_count - 1, "Prey fish should be eaten and removed");
        assert_eq!(aq.shark_meals_eaten, 1, "Shark meal counter should increment");
        assert!(aq.predators[0].bite_timer > 0.5, "Shark should enter jaws-snap bite animation");
        assert!(
            aq.bite_particles.iter().any(|p| p.kind == BiteParticleKind::Spark)
                && aq.bite_particles.iter().any(|p| p.kind == BiteParticleKind::Splash)
                && aq.bite_particles.iter().any(|p| p.kind == BiteParticleKind::Bone),
            "Shark bite should spawn sparks, water splash, and sinking fishbone particles"
        );
        assert!(
            aq.eat_popups.iter().any(|p| p.color_override.is_some()),
            "Shark bite should spawn a colored chomp popup"
        );
        assert_eq!(aq.respawn_queue.len(), 1, "Eaten fish should be queued for ecosystem respawn");

        // Disable further predation while advancing past the respawn timer (~12s) so the check is deterministic
        aq.set_predator_enabled(false);
        for _ in 0..260 {
            aq.update(0.05);
        }
        assert!(
            aq.fishes.len() >= initial_count,
            "Respawn queue should replenish eaten fish naturally"
        );
    }

    #[test]
    fn shark_does_not_eat_shiny_fish_or_hunt_in_zen_minimal() {
        let mut aq = Aquarium::new(1280.0, 720.0, 9002);
        let initial_count = aq.fishes.len();
        let target_idx = aq
            .fishes
            .iter()
            .position(|f| f.species == FishSpecies::Minnow)
            .expect("Minnow exists");
        aq.fishes[target_idx].is_shiny = true;
        let (tx, ty, tz) = (
            aq.fishes[target_idx].x,
            aq.fishes[target_idx].y,
            aq.fishes[target_idx].z,
        );
        let pred = &mut aq.predators[0];
        pred.yaw = 0.0;
        pred.turn_visual = 1.0;
        pred.z = tz;
        let (mx, my) = pred.mouth_pos();
        pred.x += tx - mx;
        pred.y += ty - my;
        pred.state = PredatorState::Chase {
            target_idx,
            timer: 2.0,
        };

        aq.update(1.0 / 60.0);
        assert_eq!(aq.fishes.len(), initial_count, "Shiny fish must be protected from shark");
        assert_eq!(aq.shark_meals_eaten, 0);

        // Now make it non-shiny, switch to ZenMinimal, and verify shark does not hunt/eat
        aq.fishes[target_idx].is_shiny = false;
        aq.set_tank_style(TankStyle::ZenMinimal);
        aq.update(1.0 / 60.0);
        assert_eq!(aq.fishes.len(), initial_count, "ZenMinimal must disable shark predation");
        assert_eq!(aq.shark_meals_eaten, 0);
    }

    #[test]
    fn shark_stalks_then_lunges_with_open_jaws_and_reduces_hunger_on_eat() {
        let mut aq = Aquarium::new(1280.0, 720.0, 9003);
        let target_idx = aq
            .fishes
            .iter()
            .position(|f| f.species == FishSpecies::Minnow && !f.is_shiny)
            .expect("Minnow should exist");

        // Isolate target prey near tank center so other schooling fish don't intercept the jaws
        for (i, fish) in aq.fishes.iter_mut().enumerate() {
            if i != target_idx {
                fish.x = 1150.0;
                fish.y = 120.0;
            }
        }
        aq.fishes[target_idx].x = 640.0;
        aq.fishes[target_idx].y = 320.0;
        let (tx, ty, tz) = (
            aq.fishes[target_idx].x,
            aq.fishes[target_idx].y,
            aq.fishes[target_idx].z,
        );
        {
            let pred = &mut aq.predators[0];
            pred.x = tx - 280.0;
            pred.y = ty;
            pred.z = tz;
            pred.preferred_z = tz;
            pred.yaw = 0.0;
            pred.facing_right = true;
            pred.hunger = 0.75;
            pred.state = PredatorState::Patrol { scan_cooldown: 0.01 };
        }

        // First update should lock onto a prey and enter Stalk (stealth approach)
        aq.update(0.02);
        assert!(
            matches!(aq.predators[0].state, PredatorState::Stalk { .. }),
            "Hungry patrolling shark should enter Stalk before lunging"
        );

        // Move shark into strike window so Stalk transitions into Chase
        if let PredatorState::Stalk { target_idx: tidx, .. } = aq.predators[0].state {
            let (fx, fy, fz) = (aq.fishes[tidx].x, aq.fishes[tidx].y, aq.fishes[tidx].z);
            let pred = &mut aq.predators[0];
            pred.x = fx - 140.0;
            pred.y = fy;
            pred.z = fz;
            pred.yaw = 0.0;
            pred.facing_right = true;
        }
        aq.update(0.02);
        assert!(
            matches!(aq.predators[0].state, PredatorState::Chase { .. }),
            "Stalking shark within strike window should explode into Chase"
        );

        // At ~80px mouth distance in Chase, shark should open jaws early before biting
        if let PredatorState::Chase { target_idx: tidx, .. } = aq.predators[0].state {
            let (fx, fy, fz) = (aq.fishes[tidx].x, aq.fishes[tidx].y, aq.fishes[tidx].z);
            let pred = &mut aq.predators[0];
            pred.z = fz;
            pred.yaw = 0.0;
            pred.turn_visual = 1.0;
            let (mx, my) = pred.mouth_pos();
            pred.x += (fx - 80.0) - mx;
            pred.y += fy - my;
        }
        aq.update(1.0 / 60.0);
        assert!(
            aq.predators[0].jaws_open,
            "Shark should open jaws when closing into strike range"
        );

        // Prey touching dorsal fin / top of head (~45px above jaws) must NOT be eaten yet
        if let PredatorState::Chase { target_idx: tidx, .. } = aq.predators[0].state {
            let (fx, fy, fz) = (aq.fishes[tidx].x, aq.fishes[tidx].y, aq.fishes[tidx].z);
            let pred = &mut aq.predators[0];
            pred.z = fz;
            pred.yaw = 0.0;
            pred.turn_visual = 1.0;
            let (mx, my) = pred.mouth_pos();
            pred.x += fx - mx;
            pred.y += (fy + 45.0) - my; // jaws are 45px below prey -> head/fin touches prey, not mouth
        }
        aq.update(1.0 / 60.0);
        assert_eq!(
            aq.shark_meals_eaten, 0,
            "Prey touching shark head or dorsal fin must not be eaten before reaching the jaws"
        );

        // Close in so the actual jaws contact the prey and verify hunger drops after eating
        let hunger_before = aq.predators[0].hunger;
        if let PredatorState::Chase { target_idx: tidx, .. } = aq.predators[0].state {
            let (fx, fy, fz) = (aq.fishes[tidx].x, aq.fishes[tidx].y, aq.fishes[tidx].z);
            let pred = &mut aq.predators[0];
            pred.z = fz;
            pred.yaw = 0.0;
            pred.turn_visual = 1.0;
            let (mx, my) = pred.mouth_pos();
            pred.x += fx - mx;
            pred.y += fy - my;
        }
        aq.update(1.0 / 60.0);
        assert_eq!(aq.shark_meals_eaten, 1, "Shark should eat the prey");
        assert!(
            aq.predators[0].hunger < hunger_before - 0.5,
            "Shark hunger should drop significantly after eating"
        );
    }

    #[test]
    fn all_shark_variants_have_5_line_sprites_and_mode_controls_work() {
        for &variant in &SharkVariant::ALL {
            for visual_right in [true, false] {
                for (lunging, jaws_open, biting) in [
                    (false, false, false),
                    (true, false, false),
                    (true, true, false),
                    (false, false, true),
                ] {
                    for frame in [0usize, 1usize] {
                        let lines = variant.sprite(visual_right, lunging, jaws_open, biting, frame);
                        assert_eq!(
                            lines.len(),
                            5,
                            "Shark {:?} sprite should keep the compact 5-line anatomy",
                            variant
                        );
                        for (row_idx, line) in lines.iter().enumerate() {
                            assert_eq!(
                                line.chars().count(),
                                24,
                                "Shark {:?} row {} should be exactly 24 columns wide",
                                variant,
                                row_idx
                            );
                        }
                    }
                }
            }
        }

        let mut aq = Aquarium::new(1280.0, 720.0, 9004);
        aq.set_shark_mode(SharkMode::Single(SharkVariant::BlueMako));
        assert_eq!(aq.predators[0].variant, SharkVariant::BlueMako);

        aq.cycle_shark_variant();
        assert_eq!(aq.predators[0].variant, SharkVariant::AbyssalNeon);

        aq.set_shark_mode(SharkMode::Mixed);
        aq.spawn_extra_shark();
        assert_eq!(aq.predators.len(), 2);
        assert_ne!(
            aq.predators[0].variant, aq.predators[1].variant,
            "Mixed mode should pick distinct shark variants when adding extra sharks"
        );
    }

    #[test]
    fn all_jellyfish_variants_have_valid_bells_and_palettes() {
        let default_ocean = Theme::OceanCyan.palette().jellyfish;
        let mut ocean_outers = Vec::new();

        for &variant in &JellyfishVariant::ALL {
            let prof = variant.profile();
            assert!((3..=4).contains(&prof.tentacle_count));
            assert!((4..=MAX_TENTACLE_SEGMENTS).contains(&prof.tentacle_segments));
            assert!(prof.pulse_freq_range.0 > 0.5 && prof.pulse_freq_range.1 > prof.pulse_freq_range.0);

            for state in 0..=2u8 {
                let bell = variant.bell_sprite(state);
                assert_eq!(bell.len(), 2);
                for (r, row) in bell.iter().enumerate() {
                    assert_eq!(
                        row.chars().count(),
                        7,
                        "Jellyfish {:?} state {} row {} should be strictly 7 characters wide",
                        variant,
                        state,
                        r
                    );
                }
            }

            let c_ocean = variant.colors(Theme::OceanCyan.index(), default_ocean);
            assert_ne!(c_ocean.bell_outer, c_ocean.bell_core);
            ocean_outers.push(c_ocean.bell_outer);

            let c_matrix = variant.colors(Theme::MatrixGreen.index(), Theme::MatrixGreen.palette().jellyfish);
            let c_amber = variant.colors(Theme::AmberTerminal.index(), Theme::AmberTerminal.palette().jellyfish);
            assert_ne!(c_matrix.bell_outer, c_amber.bell_outer);
        }

        for i in 0..ocean_outers.len() {
            for j in (i + 1)..ocean_outers.len() {
                assert_ne!(
                    ocean_outers[i], ocean_outers[j],
                    "Each jellyfish variant should have a distinct OceanCyan outer color"
                );
            }
        }
    }

    #[test]
    fn jellyfish_pulse_glide_3d_drift_tentacle_trail_and_interactions() {
        let mut aq = Aquarium::new(1600.0, 900.0, 4242);
        aq.set_predator_enabled(false);
        assert_eq!(aq.jellyfishes.len(), 2);
        assert_ne!(
            aq.jellyfishes[0].variant, aq.jellyfishes[1].variant,
            "Spawned jellyfish should cycle across distinct variants"
        );

        let j = &mut aq.jellyfishes[0];
        j.x = 620.0;
        j.y = 420.0;
        j.z = 0.25;
        j.preferred_z = 0.72;
        j.tilt = 0.35;
        j.target_tilt = 0.35;
        j.pulse_phase = 1.4;
        for k in 0..MAX_TENTACLE_SEGMENTS {
            j.trail_x[k] = 620.0;
            j.trail_y[k] = 420.0 + (k as f32) * 7.0;
        }
        let start_x = j.x;
        let start_y = j.y;
        let start_z = j.z;

        for _ in 0..45 {
            aq.update(1.0 / 60.0);
        }

        let j_after = &aq.jellyfishes[0];
        assert!(j_after.x.is_finite() && j_after.y.is_finite() && j_after.z.is_finite());
        assert!(
            (j_after.x - start_x).abs() > 0.5 || (j_after.y - start_y).abs() > 0.5,
            "Jellyfish should glide smoothly in 2D during pulse-and-glide"
        );
        assert!(
            j_after.z > start_z,
            "Jellyfish should drift smoothly toward preferred_z in 3D"
        );
        assert!(
            j_after.trail_y[MAX_TENTACLE_SEGMENTS - 1] > j_after.y,
            "Trailing tentacle segments should follow below the bell"
        );

        // Cursor proximity triggers ripple luminescence and gentle push
        let cursor_target = (j_after.x - 45.0, j_after.y);
        aq.set_desktop_cursor(Some(cursor_target));
        aq.update(1.0 / 30.0);
        assert!(
            aq.jellyfishes[0].ripple_timer > 0.5,
            "Nearby cursor should trigger jellyfish bioluminescent ripple"
        );

        // Small schooling fish gently steers away from jellyfish sting radius (isolated from flockmates)
        aq.set_desktop_cursor(None);
        let jx = aq.jellyfishes[0].x;
        let jy = aq.jellyfishes[0].y;
        let jz = aq.jellyfishes[0].z;
        let minnow_idx = aq
            .fishes
            .iter()
            .position(|f| f.species == FishSpecies::Minnow)
            .expect("Minnow exists");
        for (fi, f) in aq.fishes.iter_mut().enumerate() {
            if fi != minnow_idx {
                f.x = 1520.0;
                f.y = 140.0;
            }
        }
        aq.jellyfishes[1].x = 1520.0;
        aq.jellyfishes[1].y = 140.0;
        aq.fishes[minnow_idx].x = jx + 22.0;
        aq.fishes[minnow_idx].y = jy + 24.0;
        aq.fishes[minnow_idx].z = jz;
        aq.fishes[minnow_idx].vx = 0.0;
        aq.fishes[minnow_idx].vy = 0.0;
        aq.fishes[minnow_idx].preferred_dir_x = 1.0;
        aq.update(1.0 / 30.0);
        assert!(
            aq.fishes[minnow_idx].vx > 0.0,
            "Small fish near jellyfish tentacles should gently veer away"
        );

        // Toggle jellyfish off and back on
        aq.set_jellyfish_enabled(false);
        assert!(aq.jellyfishes.is_empty());
        aq.set_jellyfish_enabled(true);
        assert_eq!(aq.jellyfishes.len(), 2);

        // Verify per-variant movement profiles & cursor reactions differ
        let p_crystal = JellyfishVariant::CrystalJelly.profile();
        let p_abyssal = JellyfishVariant::AbyssalComb.profile();
        assert!(p_crystal.max_speed > p_abyssal.max_speed);
        assert!(p_crystal.max_tilt > p_abyssal.max_tilt);
        assert!(p_crystal.cursor_response > 0.0 && p_abyssal.cursor_response < 0.0);
        assert!(p_abyssal.depth_band.0 > JellyfishVariant::MoonJelly.profile().depth_band.0);

        let steer_ctx = JellyfishSteerContext {
            time: 1.7,
            x: 500.0,
            y: 400.0,
            z: 0.4,
            vx: 6.0,
            vy: 4.0,
            preferred_y: 380.0,
            tilt: 0.25,
            pulse_phase: 1.2,
            drift_phase: 0.4,
            pausing: false,
        };
        let s_moon = JellyfishVariant::MoonJelly.custom_steer(&steer_ctx);
        let s_crystal = JellyfishVariant::CrystalJelly.custom_steer(&steer_ctx);
        assert!(s_moon.0.is_finite() && s_crystal.0.is_finite());
        assert_ne!(s_moon, s_crystal);

        // CrystalJelly glides curiously toward cursor at ~110px while AbyssalComb drifts away
        aq.jellyfishes[0].variant = JellyfishVariant::CrystalJelly;
        aq.jellyfishes[0].x = 500.0;
        aq.jellyfishes[0].y = 400.0;
        aq.jellyfishes[0].vx = 0.0;
        aq.jellyfishes[0].vy = 0.0;
        aq.jellyfishes[0].tilt = 0.0;
        aq.jellyfishes[0].target_tilt = 0.0;
        aq.jellyfishes[0].tilt_timer = 5.0;
        aq.jellyfishes[0].drift_phase = 0.0;
        aq.jellyfishes[0].pulse_phase = 4.5; // relaxation phase so propulsion doesn't mask curiosity

        aq.jellyfishes[1].variant = JellyfishVariant::AbyssalComb;
        aq.jellyfishes[1].x = 1000.0;
        aq.jellyfishes[1].y = 400.0;
        aq.jellyfishes[1].vx = 0.0;
        aq.jellyfishes[1].vy = 0.0;
        aq.jellyfishes[1].tilt = 0.0;
        aq.jellyfishes[1].target_tilt = 0.0;
        aq.jellyfishes[1].tilt_timer = 5.0;
        aq.jellyfishes[1].drift_phase = 0.0;
        aq.jellyfishes[1].pulse_phase = 4.5;

        aq.set_desktop_cursor(Some((610.0, 400.0)));
        for _ in 0..8 {
            aq.update(1.0 / 30.0);
        }
        assert!(
            aq.jellyfishes[0].x > 500.0,
            "CrystalJelly should drift curiously toward nearby cursor at 110px"
        );

        aq.set_desktop_cursor(Some((1090.0, 400.0)));
        for _ in 0..8 {
            aq.update(1.0 / 30.0);
        }
        assert!(
            aq.jellyfishes[1].x < 1000.0,
            "AbyssalComb should shyly drift away from nearby cursor at 90px"
        );
    }

    #[test]
    fn jellyfish_burst_evades_large_and_fast_fish_but_ignores_calm_minnow() {
        let mut aq = Aquarium::new(1600.0, 900.0, 4242);
        aq.set_predator_enabled(false);
        aq.set_desktop_cursor(None);

        let minnow_idx = aq
            .fishes
            .iter()
            .position(|f| f.species == FishSpecies::Minnow)
            .expect("Minnow exists");
        let large_idx = aq
            .fishes
            .iter()
            .position(|f| {
                matches!(
                    f.species,
                    FishSpecies::FancyKoi
                        | FishSpecies::Angelfish
                        | FishSpecies::ReefTang
                        | FishSpecies::Betta
                )
            })
            .expect("Large showcase fish exists");

        let park_all_fish_except = |aq: &mut Aquarium, keep: usize| {
            for (fi, f) in aq.fishes.iter_mut().enumerate() {
                if fi != keep {
                    f.x = 1520.0;
                    f.y = 140.0;
                    f.z = 0.05;
                    f.vx = 0.0;
                    f.vy = 0.0;
                }
            }
        };

        // Keep second jellyfish far out of range
        aq.jellyfishes[1].x = 1520.0;
        aq.jellyfishes[1].y = 140.0;
        aq.jellyfishes[1].z = 0.05;

        // Case A: Calm slow minnow nearby should NOT startle the jellyfish
        park_all_fish_except(&mut aq, minnow_idx);
        {
            let j = &mut aq.jellyfishes[0];
            j.x = 700.0;
            j.y = 420.0;
            j.z = 0.45;
            j.preferred_z = 0.45;
            j.vx = 0.0;
            j.vy = 0.0;
            j.ripple_timer = 0.0;
        }
        {
            let f = &mut aq.fishes[minnow_idx];
            f.x = 665.0;
            f.y = 420.0;
            f.z = 0.45;
            f.preferred_z = 0.45;
            f.vx = 18.0;
            f.vy = 0.0;
            f.preferred_dir_x = 1.0;
        }
        aq.update(1.0 / 30.0);
        assert_eq!(
            aq.jellyfishes[0].ripple_timer, 0.0,
            "Calm slow minnow should not trigger jellyfish startle ripple"
        );

        // Case B: Approaching large fish startles jellyfish, pushes it away, and unlocks burst speed > max_speed
        park_all_fish_except(&mut aq, large_idx);
        let normal_max_speed = aq.jellyfishes[0].variant.profile().max_speed;
        {
            let j = &mut aq.jellyfishes[0];
            j.x = 700.0;
            j.y = 420.0;
            j.z = 0.45;
            j.preferred_z = 0.45;
            j.vx = 0.0;
            j.vy = 0.0;
            j.tilt = 0.0;
            j.target_tilt = 0.0;
            j.tilt_timer = 5.0;
            j.ripple_timer = 0.0;
        }
        {
            let f = &mut aq.fishes[large_idx];
            f.x = 655.0;
            f.y = 420.0;
            f.z = 0.45;
            f.preferred_z = 0.45;
            f.vx = 85.0;
            f.vy = 0.0;
            f.preferred_dir_x = 1.0;
        }

        let mut peak_speed = 0.0_f32;
        for _ in 0..20 {
            // Keep large fish aggressively approaching nearby so we measure peak burst evasion
            aq.fishes[large_idx].x = aq.jellyfishes[0].x - 24.0;
            aq.fishes[large_idx].y = aq.jellyfishes[0].y;
            aq.fishes[large_idx].z = aq.jellyfishes[0].z;
            aq.fishes[large_idx].vx = 110.0;
            aq.fishes[large_idx].vy = 0.0;
            aq.update(1.0 / 30.0);
            let spd = (aq.jellyfishes[0].vx.powi(2) + aq.jellyfishes[0].vy.powi(2)).sqrt();
            peak_speed = peak_speed.max(spd);
        }
        assert!(
            aq.jellyfishes[0].ripple_timer > 0.5,
            "Approaching large fish should trigger jellyfish startle ripple"
        );
        assert!(
            aq.jellyfishes[0].vx > 0.0,
            "Jellyfish should evade away from approaching large fish"
        );
        assert!(
            peak_speed > normal_max_speed,
            "Startled jellyfish burst speed ({peak_speed}) should exceed normal max_speed ({normal_max_speed})"
        );

        // Case C: Fast darting minnow also startles the jellyfish
        park_all_fish_except(&mut aq, minnow_idx);
        {
            let j = &mut aq.jellyfishes[0];
            j.x = 700.0;
            j.y = 420.0;
            j.z = 0.45;
            j.preferred_z = 0.45;
            j.vx = 0.0;
            j.vy = 0.0;
            j.tilt = 0.0;
            j.target_tilt = 0.0;
            j.tilt_timer = 5.0;
            j.ripple_timer = 0.0;
        }
        {
            let f = &mut aq.fishes[minnow_idx];
            f.x = 665.0;
            f.y = 420.0;
            f.z = 0.45;
            f.preferred_z = 0.45;
            f.vx = 115.0;
            f.vy = 0.0;
            f.preferred_dir_x = 1.0;
        }
        aq.update(1.0 / 30.0);
        assert!(
            aq.jellyfishes[0].ripple_timer > 0.4,
            "Fast darting minnow should startle jellyfish"
        );
        assert!(
            aq.jellyfishes[0].vx > 0.0,
            "Jellyfish should drift away from fast darting minnow"
        );
    }
}
