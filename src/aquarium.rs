//! Pure ASCII Aquarium simulation engine (zero Win32 dependencies).
//!
//! Responsibilities:
//! - Theme palettes (Matrix Green, Amber Terminal, Ocean Cyan)
//! - Multi-line & single-line animated ASCII species (fish, jellyfish, seaweed, bubbles, food, alert whale)
//! - Smooth steering physics: wandering, soft boundary turnaround, sine-wave bobbing,
//!   boids-inspired schooling/avoidance, and food-seeking/consumption
//! - Zero-allocation draw emission via callback for minimal RAM & CPU overhead

#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::VecDeque;
use std::f32::consts::TAU;

/// RGB color tuple `(r, g, b)`.
pub type Rgb = (u8, u8, u8);

/// Visual color theme selectable from the system tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    MatrixGreen,
    AmberTerminal,
    OceanCyan,
}

/// Resolved color palette for a theme.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub fish_colors: [Rgb; 4],
    pub jellyfish: Rgb,
    pub seaweed: Rgb,
    pub seaweed_tip: Rgb,
    pub bubble: Rgb,
    pub food: Rgb,
    pub predator: Rgb,
    pub predator_lunge: Rgb,
    pub whale: Rgb,
    pub whale_wave: Rgb,
    pub banner: Rgb,
    pub hud: Rgb,
}

impl Theme {
    pub fn palette(self) -> ThemePalette {
        match self {
            Theme::MatrixGreen => ThemePalette {
                fish_colors: [
                    (0, 255, 102),   // vibrant phosphor green
                    (92, 255, 158),  // mint phosphor
                    (0, 214, 82),    // classic matrix green
                    (158, 255, 112), // lime glow
                ],
                jellyfish: (140, 255, 96),
                seaweed: (0, 170, 58),
                seaweed_tip: (64, 232, 118),
                bubble: (176, 255, 208),
                food: (212, 255, 102),
                predator: (182, 255, 198),
                predator_lunge: (230, 255, 140),
                whale: (128, 255, 178),
                whale_wave: (0, 196, 86),
                banner: (224, 255, 234),
                hud: (110, 255, 160),
            },
            Theme::AmberTerminal => ThemePalette {
                fish_colors: [
                    (255, 176, 0),   // classic CRT amber
                    (255, 210, 76),  // bright gold
                    (255, 136, 24),  // deep orange-amber
                    (255, 224, 128), // pale warm amber
                ],
                jellyfish: (255, 198, 112),
                seaweed: (196, 118, 12),
                seaweed_tip: (242, 166, 40),
                bubble: (255, 232, 178),
                food: (255, 244, 164),
                predator: (255, 128, 56),
                predator_lunge: (255, 86, 48),
                whale: (255, 206, 84),
                whale_wave: (214, 134, 24),
                banner: (255, 242, 196),
                hud: (255, 196, 64),
            },
            Theme::OceanCyan => ThemePalette {
                fish_colors: [
                    (0, 229, 255),   // neon cyan
                    (255, 138, 101), // reef coral
                    (255, 224, 102), // tropical yellow
                    (86, 248, 255),  // electric aqua
                ],
                jellyfish: (224, 140, 255),
                seaweed: (24, 204, 152),
                seaweed_tip: (96, 244, 196),
                bubble: (208, 248, 255),
                food: (255, 214, 92),
                predator: (186, 224, 255),
                predator_lunge: (255, 118, 118),
                whale: (132, 232, 255),
                whale_wave: (38, 186, 232),
                banner: (234, 252, 255),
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

/// Distinct ASCII fish species with left/right animated frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FishSpecies {
    Classic,
    StarTetra,
    Minnow,
    Angelfish,
    ReefTang,
    FancyKoi,
}

impl FishSpecies {
    const ALL: [FishSpecies; 6] = [
        FishSpecies::Classic,
        FishSpecies::StarTetra,
        FishSpecies::Minnow,
        FishSpecies::Angelfish,
        FishSpecies::ReefTang,
        FishSpecies::FancyKoi,
    ];

    fn from_index(idx: usize) -> Self {
        Self::ALL[idx % Self::ALL.len()]
    }

    fn base_speed(self) -> f32 {
        match self {
            FishSpecies::Classic => 64.0,
            FishSpecies::StarTetra => 82.0,
            FishSpecies::Minnow => 96.0,
            FishSpecies::Angelfish => 48.0,
            FishSpecies::ReefTang => 56.0,
            FishSpecies::FancyKoi => 52.0,
        }
    }

    fn max_speed(self) -> f32 {
        self.base_speed() * 1.9
    }

    fn is_schooling(self) -> bool {
        matches!(self, FishSpecies::Minnow | FishSpecies::StarTetra)
    }

    fn fear_radius(self) -> f32 {
        match self {
            FishSpecies::Minnow | FishSpecies::StarTetra => 235.0,
            FishSpecies::Classic | FishSpecies::Angelfish => 165.0,
            FishSpecies::ReefTang | FishSpecies::FancyKoi => 115.0,
        }
    }

    fn sprite(self, facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
        match (self, facing_right, frame & 1, eating) {
            // Classic single-line fish
            (FishSpecies::Classic, true, _, true) => &["><(((ºO"],
            (FishSpecies::Classic, true, 0, false) => &["><(((º>"],
            (FishSpecies::Classic, true, _, false) => &[">=(((°>"],
            (FishSpecies::Classic, false, _, true) => &["Oº)))><"],
            (FishSpecies::Classic, false, 0, false) => &["<º)))><"],
            (FishSpecies::Classic, false, _, false) => &["<°)))=<"],

            // Star / Neon Tetra single-line fish
            (FishSpecies::StarTetra, true, _, true) => &["><(((*o"],
            (FishSpecies::StarTetra, true, 0, false) => &["><(((*>"],
            (FishSpecies::StarTetra, true, _, false) => &[">~(((*>"],
            (FishSpecies::StarTetra, false, _, true) => &["o*)))><"],
            (FishSpecies::StarTetra, false, 0, false) => &["<*)))><"],
            (FishSpecies::StarTetra, false, _, false) => &["<*)))~<"],

            // Mini swift minnow
            (FishSpecies::Minnow, true, 0, _) => &["><°>"],
            (FishSpecies::Minnow, true, _, _) => &[">-°>"],
            (FishSpecies::Minnow, false, 0, _) => &["<°><"],
            (FishSpecies::Minnow, false, _, _) => &["<°-<"],

            // Angelfish (3-line)
            (FishSpecies::Angelfish, true, 0, false) => &["   /\\", "><((º>", "   \\/"],
            (FishSpecies::Angelfish, true, 0, true) => &["   /\\", "><((ºO", "   \\/"],
            (FishSpecies::Angelfish, true, _, false) => &["   /|", ">=((º>", "   \\|"],
            (FishSpecies::Angelfish, true, _, true) => &["   /|", ">=((ºO", "   \\|"],
            (FishSpecies::Angelfish, false, 0, false) => &[" /\\", "<º))><", " \\/"],
            (FishSpecies::Angelfish, false, 0, true) => &[" /\\", "Oº))><", " \\/"],
            (FishSpecies::Angelfish, false, _, false) => &[" |\\", "<º))=<", " |/"],
            (FishSpecies::Angelfish, false, _, true) => &[" |\\", "Oº))=<", " |/"],

            // Reef Tang (3-line)
            (FishSpecies::ReefTang, true, 0, false) => &["   ,---.", "><((  º>", "   '---'"],
            (FishSpecies::ReefTang, true, 0, true) => &["   ,---.", "><((  ºO", "   '---'"],
            (FishSpecies::ReefTang, true, _, false) => &["   ,---.", ">=((  °>", "   '---'"],
            (FishSpecies::ReefTang, true, _, true) => &["   ,---.", ">=((  °O", "   '---'"],
            (FishSpecies::ReefTang, false, 0, false) => &[" ,---.", "<º  ))><", " '---'"],
            (FishSpecies::ReefTang, false, 0, true) => &[" ,---.", "Oº  ))><", " '---'"],
            (FishSpecies::ReefTang, false, _, false) => &[" ,---.", "<°  ))=<", " '---'"],
            (FishSpecies::ReefTang, false, _, true) => &[" ,---.", "O°  ))=<", " '---'"],

            // Fancy Koi / Swordtail (3-line)
            (FishSpecies::FancyKoi, true, 0, false) => &["   __/\\__", ">==((  º>", "   ''\\/''"],
            (FishSpecies::FancyKoi, true, 0, true) => &["   __/\\__", ">==((  ºO", "   ''\\/''"],
            (FishSpecies::FancyKoi, true, _, false) => &["   __/|__", ">~=((  º>", "   ''\\|''"],
            (FishSpecies::FancyKoi, true, _, true) => &["   __/|__", ">~=((  ºO", "   ''\\|''"],
            (FishSpecies::FancyKoi, false, 0, false) => &[" __/\\__", "<º  ))==<", " ''\\/''"],
            (FishSpecies::FancyKoi, false, 0, true) => &[" __/\\__", "Oº  ))==<", " ''\\/''"],
            (FishSpecies::FancyKoi, false, _, false) => &[" __|\\__", "<º  ))=~<", " ''|/''"],
            (FishSpecies::FancyKoi, false, _, true) => &[" __|\\__", "Oº  ))=~<", " ''|/''"],
        }
    }

    fn line_count(self) -> usize {
        match self {
            FishSpecies::Classic | FishSpecies::StarTetra | FishSpecies::Minnow => 1,
            FishSpecies::Angelfish | FishSpecies::ReefTang | FishSpecies::FancyKoi => 3,
        }
    }

    fn approx_char_width(self) -> usize {
        match self {
            FishSpecies::Minnow => 4,
            FishSpecies::Angelfish => 6,
            FishSpecies::Classic | FishSpecies::StarTetra => 7,
            FishSpecies::ReefTang => 8,
            FishSpecies::FancyKoi => 9,
        }
    }
}

/// Animated swimming fish entity.
#[derive(Debug, Clone)]
pub struct Fish {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub facing_right: bool,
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

/// Hunting state machine for the patrolling ASCII shark predator.
#[derive(Debug, Clone, Copy)]
pub enum PredatorState {
    Patrol { scan_cooldown: f32 },
    Chase { target_idx: usize, timer: f32 },
    Cooldown(f32),
}

/// Multi-line ASCII predator shark that patrols and lunges at fish schools.
#[derive(Debug, Clone)]
pub struct Predator {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub facing_right: bool,
    pub preferred_dir_x: f32,
    pub preferred_y: f32,
    pub bob_phase: f32,
    pub anim_timer: f32,
    pub anim_frame: usize,
    pub bubble_cooldown: f32,
    pub state: PredatorState,
}

impl Predator {
    const APPROX_CHAR_WIDTH: f32 = 12.0;
    const LINE_COUNT: f32 = 3.0;

    fn is_lunging(&self) -> bool {
        matches!(self.state, PredatorState::Chase { .. })
    }

    fn sprite(&self) -> &'static [&'static str] {
        match (self.facing_right, self.is_lunging(), self.anim_frame & 1) {
            (true, true, _) => &["        /\\", "\\______/  °>", "/      \\__<"],
            (true, false, 0) => &["        /\\", "\\______/  °\\", "/      \\___/"],
            (true, false, _) => &["        /\\", "~\\_____/  °\\", " /     \\___/"],
            (false, true, _) => &["   /\\", "<°  \\______/", " >__/      \\"],
            (false, false, 0) => &["   /\\", "/°  \\______/", "\\___/      \\"],
            (false, false, _) => &["   /\\", "/°  \\_____/~", "\\___/     \\"],
        }
    }
}

/// Pulsing, drifting ASCII jellyfish.
#[derive(Debug, Clone)]
pub struct Jellyfish {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub pulse_phase: f32,
    pub pulse_freq: f32,
    pub drift_phase: f32,
}

impl Jellyfish {
    const FRAMES: [&'static [&'static str]; 3] = [
        &[" .--.", "(    )", " /||\\", " \\  /"],
        &[" .==.", "( oo )", " ||||", " /  \\"],
        &[" .--.", "(    )", " \\||/", " /  \\"],
    ];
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

/// Bottom-anchored swaying seaweed stalk.
#[derive(Debug, Clone)]
pub struct Seaweed {
    pub x: f32,
    pub base_y: f32,
    pub segments: usize,
    pub phase: f32,
    pub freq: f32,
    pub double_strand: bool,
}

/// Rising water bubble (`·`, `°`, `o`, `O`).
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
    pub banner_line: String,
    pub total_chars: usize,
}

impl AlertWhale {
    const BODY_PREFIX_LEN: usize = 20;

    fn new(message: &str, start_x: f32, lane_y: f32) -> Self {
        let sanitized = sanitize_alert_message(message);
        let banner_line = format!("---[ ><====> | {} ]", sanitized);
        let total_chars = Self::BODY_PREFIX_LEN + banner_line.chars().count() + 4;
        Self {
            x: start_x,
            y: lane_y,
            speed: 145.0,
            bob_phase: 0.0,
            anim_timer: 0.0,
            anim_frame: 0,
            bubble_timer: 0.0,
            banner_line,
            total_chars,
        }
    }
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
    rng: Rng,
    fishes: Vec<Fish>,
    predators: Vec<Predator>,
    predator_enabled: bool,
    jellyfishes: Vec<Jellyfish>,
    seaweeds: Vec<Seaweed>,
    bubbles: Vec<Bubble>,
    foods: Vec<FoodPellet>,
    active_whales: Vec<AlertWhale>,
    pending_alerts: VecDeque<String>,
    ambient_bubble_timer: f32,
}

const MAX_FISHES: usize = 80;
const MAX_BUBBLES: usize = 96;
const MAX_FOOD_PELLETS: usize = 64;
const MAX_ACTIVE_WHALES: usize = 2;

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
            rng: Rng::new(seed),
            fishes: Vec::with_capacity(48),
            predators: Vec::with_capacity(2),
            predator_enabled: true,
            jellyfishes: Vec::with_capacity(6),
            seaweeds: Vec::with_capacity(32),
            bubbles: Vec::with_capacity(48),
            foods: Vec::with_capacity(32),
            active_whales: Vec::with_capacity(MAX_ACTIVE_WHALES),
            pending_alerts: VecDeque::new(),
            ambient_bubble_timer: 0.0,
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
            jelly.x = jelly.x.clamp(wl + 48.0, wr - 64.0);
            let (vt, vb) = vertical_bounds_in(&self.viewports, jelly.x);
            jelly.y = jelly.y.clamp(vt + 56.0, (vb - 140.0).max(vt + 80.0));
        }
        self.rebuild_seaweeds();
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

        // Spawn schools & reef fish distributed across every monitor in the unified tank
        for vp_idx in 0..mon_count {
            let vp = self.viewports[vp_idx];
            self.spawn_school_in_viewport(vp, FishSpecies::Minnow, 7, 0.30, 0.42);
            self.spawn_school_in_viewport(vp, FishSpecies::StarTetra, 5, 0.70, 0.56);

            let reef_species = [
                FishSpecies::Classic,
                FishSpecies::Angelfish,
                FishSpecies::ReefTang,
                FishSpecies::FancyKoi,
            ];
            for species in reef_species {
                self.spawn_fish_in_viewport(vp, species);
            }

            // 2 jellyfish per monitor (capped at 4 total)
            if self.jellyfishes.len() < 4 {
                for j in 0..2 {
                    if self.jellyfishes.len() >= 4 {
                        break;
                    }
                    let x = vp.left
                        + vp.width() * (0.24 + 0.50 * j as f32)
                        + self.rng.range_f32(-50.0, 50.0);
                    let y = vp.top + self.rng.range_f32(vp.height() * 0.18, vp.height() * 0.55);
                    self.jellyfishes.push(Jellyfish {
                        x,
                        y,
                        vx: self.rng.range_f32(-12.0, 12.0),
                        vy: 0.0,
                        pulse_phase: self.rng.range_f32(0.0, TAU),
                        pulse_freq: self.rng.range_f32(1.4, 2.0),
                        drift_phase: self.rng.range_f32(0.0, TAU),
                    });
                }
            }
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

        self.rebuild_seaweeds();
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
    ) {
        let facing_right = (self.rng.next_u64() & 1) == 0;
        let dir = if facing_right { 1.0 } else { -1.0 };
        let center_x = (vp.left + vp.width() * rel_x).clamp(vp.left + 90.0, vp.right - 90.0);
        let center_y = (vp.top + vp.height() * rel_y).clamp(vp.top + 80.0, vp.bottom - 130.0);
        let school_color = self.rng.range_usize(0, 4);

        for _ in 0..count {
            if self.fishes.len() >= MAX_FISHES {
                break;
            }
            let speed = species.base_speed() * self.rng.range_f32(0.92, 1.12);
            let x = (center_x + self.rng.range_f32(-75.0, 75.0))
                .clamp(vp.left + 48.0, vp.right - 64.0);
            let y = (center_y + self.rng.range_f32(-48.0, 48.0))
                .clamp(vp.top + 48.0, vp.bottom - 100.0);

            self.fishes.push(Fish {
                x,
                y,
                vx: dir * speed,
                vy: self.rng.range_f32(-6.0, 6.0),
                facing_right,
                species,
                color_idx: school_color,
                bob_phase: self.rng.range_f32(0.0, TAU),
                bob_freq: self.rng.range_f32(1.8, 2.8),
                bob_amp: self.rng.range_f32(2.5, 6.5),
                wander_timer: self.rng.range_f32(2.5, 6.0),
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

    fn spawn_predator_at_ratio(&mut self, ratio_x: f32) {
        let facing_right = (self.rng.next_u64() & 1) == 0;
        let dir = if facing_right { 1.0 } else { -1.0 };
        let x = (self.world_left + self.total_width() * ratio_x)
            .clamp(self.world_left + 120.0, self.world_right - 120.0);
        let (vt, vb) = self.vertical_bounds_at(x);
        let y = self.rng.range_f32(vt + 90.0, (vb - 160.0).max(vt + 120.0));
        self.predators.push(Predator {
            x,
            y,
            vx: dir * 64.0,
            vy: 0.0,
            facing_right,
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

    fn rebuild_seaweeds(&mut self) {
        self.seaweeds.clear();
        for &vp in &self.viewports {
            let count = ((vp.width() / 160.0) as usize).clamp(5, 16);
            let spacing = vp.width() / (count as f32 + 1.0);
            let base_y = vp.bottom - 6.0;
            for i in 0..count {
                let jitter = self.rng.range_f32(-spacing * 0.28, spacing * 0.28);
                let x = (vp.left + spacing * (i as f32 + 1.0) + jitter)
                    .clamp(vp.left + 24.0, vp.right - 48.0);
                let segments = self.rng.range_usize(4, 9);
                self.seaweeds.push(Seaweed {
                    x,
                    base_y,
                    segments,
                    phase: self.rng.range_f32(0.0, TAU),
                    freq: self.rng.range_f32(1.2, 2.2),
                    double_strand: self.rng.next_u64() & 1 == 0,
                });
            }
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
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
            self.fishes.remove(0);
        }
        let vp_idx = self.rng.range_usize(0, self.viewports.len());
        let vp = self.viewports[vp_idx];
        let idx = self.rng.range_usize(0, FishSpecies::ALL.len());
        self.spawn_fish_in_viewport(vp, FishSpecies::from_index(idx));
    }

    fn spawn_fish_in_viewport(&mut self, vp: ViewportRect, species: FishSpecies) {
        let facing_right = (self.rng.next_u64() & 1) == 0;
        let dir = if facing_right { 1.0 } else { -1.0 };
        let speed = species.base_speed() * self.rng.range_f32(0.85, 1.2);
        let margin_y_bottom = (vp.height() * 0.14).max(95.0);
        let y = self
            .rng
            .range_f32(vp.top + 60.0, (vp.bottom - margin_y_bottom).max(vp.top + 100.0));
        let x = self
            .rng
            .range_f32(vp.left + 80.0, (vp.right - 120.0).max(vp.left + 100.0));

        self.fishes.push(Fish {
            x,
            y,
            vx: dir * speed,
            vy: self.rng.range_f32(-8.0, 8.0),
            facing_right,
            species,
            color_idx: self.rng.range_usize(0, 4),
            bob_phase: self.rng.range_f32(0.0, TAU),
            bob_freq: self.rng.range_f32(1.4, 2.8),
            bob_amp: self.rng.range_f32(3.0, 9.0),
            wander_timer: self.rng.range_f32(2.0, 6.5),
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

    /// Enqueue a webhook/CLI alert message to be towed across the entire shared tank by an ASCII whale.
    pub fn push_alert(&mut self, message: impl Into<String>) {
        let msg = message.into();
        if msg.trim().is_empty() {
            return;
        }
        if self.pending_alerts.len() < 16 {
            self.pending_alerts.push_back(msg);
        }
        self.try_launch_pending_alerts();
    }

    fn try_launch_pending_alerts(&mut self) {
        let (common_top, common_bottom) = self.whale_vertical_range();
        let common_h = (common_bottom - common_top).max(240.0);
        let lane0 = common_top + (common_h * 0.16).clamp(48.0, 210.0);
        let lane1 = common_top + (common_h * 0.34).clamp(168.0, 360.0);

        while self.active_whales.len() < MAX_ACTIVE_WHALES {
            let Some(msg) = self.pending_alerts.pop_front() else {
                break;
            };
            let lane_y = if self.active_whales.iter().any(|w| (w.y - lane0).abs() < 80.0) {
                lane1
            } else {
                lane0
            };
            self.active_whales
                .push(AlertWhale::new(&msg, self.world_right + 36.0, lane_y));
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

    /// Advance the entire simulation by `dt` seconds.
    pub fn update(&mut self, dt: f32) {
        let dt = dt.clamp(0.001, 0.1);
        self.time += dt;

        self.update_foods(dt);
        self.update_predators(dt);
        self.update_fishes(dt);
        self.update_jellyfishes(dt);
        self.update_whales(dt);
        self.update_bubbles(dt);
        self.try_launch_pending_alerts();
    }

    fn update_predators(&mut self, dt: f32) {
        if self.predators.is_empty() {
            return;
        }

        let margin_x = 120.0_f32;
        let wl = self.world_left;
        let wr = self.world_right;

        let mut burst_bubbles: [(f32, f32); 8] = [(0.0, 0.0); 8];
        let mut burst_count = 0usize;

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
            let mut steer_x = 0.0_f32;
            let mut steer_y = 0.0_f32;
            let mut max_speed = 76.0_f32;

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
                    let target_vx = pred.preferred_dir_x * 58.0;
                    let target_vy = ((pred.preferred_y - pred.y) * 0.4).clamp(-26.0, 26.0);
                    steer_x += (target_vx - pred.vx) * 1.1;
                    steer_y += (target_vy - pred.vy) * 1.1;
                }
                PredatorState::Patrol { scan_cooldown } => {
                    let target_vx = pred.preferred_dir_x * 66.0;
                    let target_vy = ((pred.preferred_y - pred.y) * 0.45).clamp(-30.0, 30.0);
                    steer_x += (target_vx - pred.vx) * 1.15;
                    steer_y += (target_vy - pred.vy) * 1.15;

                    let next_scan = scan_cooldown - dt;
                    if next_scan <= 0.0 {
                        let mut best_target: Option<usize> = None;
                        let mut best_d2 = 420.0_f32 * 420.0_f32;
                        for (fi, fish) in self.fishes.iter().enumerate() {
                            if !fish.species.is_schooling() && fish.species != FishSpecies::Classic
                            {
                                continue;
                            }
                            let dx = fish.x - pred.x;
                            let dy = fish.y - pred.y;
                            let d2 = dx * dx + dy * dy;
                            if d2 < best_d2 && d2 > 55.0 * 55.0 {
                                best_d2 = d2;
                                best_target = Some(fi);
                            }
                        }
                        if let Some(target_idx) = best_target {
                            pred.state = PredatorState::Chase {
                                target_idx,
                                timer: self.rng.range_f32(2.8, 4.2),
                            };
                        } else {
                            pred.state = PredatorState::Patrol { scan_cooldown: 1.2 };
                            pred.preferred_y = self.rng.range_f32(safe_top, safe_bot);
                        }
                    } else {
                        pred.state = PredatorState::Patrol {
                            scan_cooldown: next_scan,
                        };
                    }
                }
                PredatorState::Chase { target_idx, timer } => {
                    max_speed = 158.0;
                    let next_timer = timer - dt;
                    if next_timer <= 0.0 || target_idx >= self.fishes.len() {
                        pred.state = PredatorState::Cooldown(self.rng.range_f32(5.5, 9.5));
                    } else {
                        let target = &self.fishes[target_idx];
                        let dx = target.x - pred.x;
                        let dy = target.y - pred.y;
                        let dist = (dx * dx + dy * dy).sqrt().max(1.0);

                        if dist < 44.0 {
                            if burst_count + 3 <= burst_bubbles.len() {
                                burst_bubbles[burst_count] = (target.x, target.y - 6.0);
                                burst_bubbles[burst_count + 1] = (target.x + 12.0, target.y - 12.0);
                                burst_bubbles[burst_count + 2] = (target.x - 10.0, target.y - 4.0);
                                burst_count += 3;
                            }
                            pred.preferred_y = self.rng.range_f32(safe_top, safe_bot);
                            pred.state = PredatorState::Cooldown(self.rng.range_f32(6.0, 10.0));
                        } else {
                            let desired_vx = (dx / dist) * max_speed;
                            let desired_vy = (dy / dist) * max_speed;
                            steer_x += (desired_vx - pred.vx) * 3.1;
                            steer_y += (desired_vy - pred.vy) * 3.1;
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
                pred.preferred_dir_x = 1.0;
            } else if pred.x > right_bound {
                steer_x -= 230.0 * ((pred.x - right_bound) / margin_x).max(0.25);
                pred.preferred_dir_x = -1.0;
            }
            if pred.y < safe_top {
                steer_y += 200.0;
                pred.preferred_y = pred.preferred_y.max(safe_top + 20.0);
            } else if pred.y > safe_bot {
                steer_y -= 200.0;
                pred.preferred_y = pred.preferred_y.min(safe_bot - 20.0);
            }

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

            if pred.vx > 14.0 {
                pred.facing_right = true;
            } else if pred.vx < -14.0 {
                pred.facing_right = false;
            }

            pred.bob_phase += dt * 1.4;
            let anim_rate = if pred.is_lunging() { 5.0 } else { 2.4 };
            pred.anim_timer += dt * anim_rate;
            if pred.anim_timer >= 1.0 {
                pred.anim_timer -= 1.0;
                pred.anim_frame ^= 1;
            }

            pred.bubble_cooldown -= dt;
            if pred.bubble_cooldown <= 0.0 {
                pred.bubble_cooldown = if pred.is_lunging() {
                    0.35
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
        let margin_x = 96.0_f32;
        let wl = self.world_left;
        let wr = self.world_right;

        let mut new_bubbles: [(f32, f32); 8] = [(0.0, 0.0); 8];
        let mut new_bubble_count = 0usize;

        for i in 0..count {
            let (fx, fy, fvx, fvy, fspecies, facing_right) = {
                let f = &self.fishes[i];
                (f.x, f.y, f.vx, f.vy, f.species, f.facing_right)
            };

            let look_x = (fx + if fvx >= 0.0 { 145.0 } else { -145.0 }).clamp(wl + 12.0, wr - 12.0);
            let (cur_top, cur_bot) = self.vertical_bounds_at(fx);
            let (next_top, next_bot) = self.vertical_bounds_at(look_x);
            let safe_top = cur_top.max(next_top) + 48.0;
            let safe_bot = (cur_bot.min(next_bot) - 102.0).max(safe_top + 60.0);

            // 1. Flocking & school avoidance (stronger Boids for schooling species)
            let is_schooler = fspecies.is_schooling();
            let neighbor_radius = if is_schooler { 270.0_f32 } else { 200.0_f32 };
            let sep_radius = if is_schooler { 44.0_f32 } else { 76.0_f32 };
            let neighbor_r2 = neighbor_radius * neighbor_radius;

            let mut sep_x = 0.0_f32;
            let mut sep_y = 0.0_f32;
            let mut ali_x = 0.0_f32;
            let mut ali_y = 0.0_f32;
            let mut coh_x = 0.0_f32;
            let mut coh_y = 0.0_f32;
            let mut avg_pref_dir = 0.0_f32;
            let mut avg_pref_y = 0.0_f32;
            let mut school_neighbors = 0.0_f32;

            for j in 0..count {
                if i == j {
                    continue;
                }
                let other = &self.fishes[j];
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
                    72.0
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
                    school_neighbors += 1.0;
                }
            }

            let mut steer_x = sep_x;
            let mut steer_y = sep_y;

            if school_neighbors > 0.0 {
                let avg_vx = ali_x / school_neighbors;
                let avg_vy = ali_y / school_neighbors;
                let (ali_w, coh_w) = if is_schooler {
                    (1.85_f32, 0.85_f32)
                } else {
                    (0.65_f32, 0.22_f32)
                };
                steer_x += (avg_vx - fvx) * ali_w;
                steer_y += (avg_vy - fvy) * (ali_w * 0.85);

                let center_x = coh_x / school_neighbors;
                let center_y = coh_y / school_neighbors;
                steer_x += (center_x - fx) * coh_w;
                steer_y += (center_y - fy) * (coh_w * 0.85);

                if is_schooler {
                    let school_dir = avg_pref_dir / school_neighbors;
                    let school_y = avg_pref_y / school_neighbors;
                    let me = &mut self.fishes[i];
                    if school_dir.abs() > 0.2 {
                        me.preferred_dir_x = if school_dir >= 0.0 { 1.0 } else { -1.0 };
                    }
                    me.preferred_y += (school_y - me.preferred_y) * (1.2 * dt).min(1.0);
                }
            }

            // 1b. Predator avoidance — panic scatter / flee reflex!
            let mut fleeing = false;
            let fear_r = fspecies.fear_radius();
            let fear_r2 = fear_r * fear_r;
            for pred in &self.predators {
                let dx = fx - pred.x;
                let dy = fy - pred.y;
                let d2 = dx * dx + dy * dy;
                if d2 < fear_r2 {
                    fleeing = true;
                    let dist = d2.sqrt().max(1.0);
                    let urgency = ((fear_r - dist) / fear_r).clamp(0.25, 1.0);
                    let nx = dx / dist;
                    let ny = dy / dist;
                    let fan_sign = if (i & 1) == 0 { 1.0 } else { -1.0 };
                    let scatter_x = nx - ny * 0.35 * fan_sign;
                    let scatter_y = ny + nx * 0.35 * fan_sign;
                    let burst = 520.0 * urgency;
                    steer_x += scatter_x * burst;
                    steer_y += scatter_y * burst;
                    self.fishes[i].panic_timer = self.fishes[i].panic_timer.max(1.25 * urgency);
                    if scatter_x.abs() > 0.15 {
                        self.fishes[i].preferred_dir_x = if scatter_x >= 0.0 { 1.0 } else { -1.0 };
                    }
                }
            }

            // 2. Interactive food detection & pursuit across the unified tank
            let mut chasing_food = false;
            let mut nearest_food_idx: Option<usize> = None;
            let mut nearest_dist_sq = 560.0_f32 * 560.0_f32;

            if !fleeing {
                for (fi, food) in self.foods.iter().enumerate() {
                    if food.eaten {
                        continue;
                    }
                    let dx = food.x - fx;
                    let dy = food.y - fy;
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
                let dx = food.x - fx;
                let dy = food.y - fy;
                let dist = nearest_dist_sq.sqrt().max(1.0);

                if dist < 28.0 {
                    food.eaten = true;
                    self.fishes[i].eating_timer = 0.45;
                    if new_bubble_count + 2 <= new_bubbles.len() {
                        new_bubbles[new_bubble_count] = (food.x, food.y - 6.0);
                        new_bubbles[new_bubble_count + 1] = (food.x + 8.0, food.y - 14.0);
                        new_bubble_count += 2;
                    }
                } else {
                    let desired_speed = fspecies.max_speed();
                    let desired_vx = (dx / dist) * desired_speed;
                    let desired_vy = (dy / dist) * desired_speed;
                    steer_x += (desired_vx - fvx) * 3.8;
                    steer_y += (desired_vy - fvy) * 3.8;
                }
            }

            // 3. Peaceful wandering cruise when not chasing food
            let fish = &mut self.fishes[i];
            fish.wander_timer -= dt;
            if fish.wander_timer <= 0.0 {
                fish.wander_timer = self.rng.range_f32(3.5, 9.5);
                fish.preferred_y = self.rng.range_f32(safe_top + 16.0, safe_bot);
                if self.rng.next_f32() < 0.22 {
                    fish.preferred_dir_x = -fish.preferred_dir_x;
                }
            }

            if !chasing_food && !fleeing {
                let target_vx = fish.preferred_dir_x * fspecies.base_speed();
                let target_vy = ((fish.preferred_y - fish.y) * 0.45).clamp(-35.0, 35.0);
                steer_x += (target_vx - fish.vx) * 1.15;
                steer_y += (target_vy - fish.vy) * 1.15;
            }

            // 4. Soft boundary turnaround ONLY at outermost left/right edges; smooth Y transition across seams
            let left_bound = wl + margin_x;
            let right_bound = wr - margin_x;

            if fish.x < left_bound {
                let factor = (left_bound - fish.x) / margin_x;
                steer_x += 220.0 * factor.max(0.25);
                fish.preferred_dir_x = 1.0;
            } else if fish.x > right_bound {
                let factor = (fish.x - right_bound) / margin_x;
                steer_x -= 220.0 * factor.max(0.25);
                fish.preferred_dir_x = -1.0;
            }

            if fish.y < safe_top {
                let factor = ((safe_top - fish.y) / 64.0).clamp(0.25, 1.5);
                steer_y += 200.0 * factor;
                fish.preferred_y = fish.preferred_y.max(safe_top + 12.0);
            } else if fish.y > safe_bot {
                let factor = ((fish.y - safe_bot) / 96.0).clamp(0.25, 1.5);
                steer_y -= 200.0 * factor;
                fish.preferred_y = fish.preferred_y.min(safe_bot - 12.0);
            }

            fish.vx += steer_x * dt;
            fish.vy += steer_y * dt;

            let is_panicked = fish.panic_timer > 0.0 || fleeing;
            let max_spd = if is_panicked {
                fspecies.base_speed() * 2.25
            } else if chasing_food {
                fspecies.max_speed()
            } else {
                fspecies.base_speed() * 1.35
            };
            let speed_sq = fish.vx * fish.vx + fish.vy * fish.vy;
            if speed_sq > max_spd * max_spd {
                let scale = max_spd / speed_sq.sqrt();
                fish.vx *= scale;
                fish.vy *= scale;
            } else if !chasing_food && !is_panicked && speed_sq < 22.0 * 22.0 {
                let dir = if fish.preferred_dir_x >= 0.0 {
                    1.0
                } else {
                    -1.0
                };
                fish.vx += dir * 28.0 * dt;
            }

            fish.x = (fish.x + fish.vx * dt).clamp(wl + 8.0, wr - 24.0);
            fish.y = (fish.y + fish.vy * dt).clamp(cur_top + 16.0, (cur_bot - 48.0).max(cur_top + 32.0));

            if fish.vx > 10.0 {
                fish.facing_right = true;
            } else if fish.vx < -10.0 {
                fish.facing_right = false;
            }

            let panic_boost = if is_panicked { 1.45 } else { 1.0 };
            let speed_norm = (speed_sq.sqrt() / fspecies.base_speed()).clamp(0.6, 2.4);
            fish.anim_timer += dt * (2.6 * speed_norm * panic_boost);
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
                if new_bubble_count < new_bubbles.len() {
                    let mouth_offset = if facing_right { 26.0 } else { -12.0 };
                    new_bubbles[new_bubble_count] = (fish.x + mouth_offset, fish.y - 4.0);
                    new_bubble_count += 1;
                }
            }
        }

        for &(bx, by) in &new_bubbles[..new_bubble_count] {
            self.spawn_bubble(bx, by);
        }
    }

    fn update_jellyfishes(&mut self, dt: f32) {
        let wl = self.world_left;
        let wr = self.world_right;
        let time = self.time;

        for idx in 0..self.jellyfishes.len() {
            let jx = self.jellyfishes[idx].x;
            let (vt, vb) = self.vertical_bounds_at(jx);
            let min_y = vt + 64.0;
            let max_y = (vb - 150.0).max(min_y + 80.0);

            let jelly = &mut self.jellyfishes[idx];
            jelly.pulse_phase = (jelly.pulse_phase + dt * jelly.pulse_freq) % TAU;
            let pulse = jelly.pulse_phase.sin();
            let target_vy = if pulse > 0.25 { -24.0 * pulse } else { 11.0 };
            jelly.vy += (target_vy - jelly.vy) * 2.5 * dt;

            let current_x = (time * 0.45 + jelly.drift_phase).sin() * 14.0;
            jelly.vx += (current_x - jelly.vx) * 0.9 * dt;

            jelly.x += jelly.vx * dt;
            jelly.y += jelly.vy * dt;

            if jelly.x < wl + 48.0 {
                jelly.x = wl + 48.0;
                jelly.vx = jelly.vx.abs().max(8.0);
            } else if jelly.x > wr - 96.0 {
                jelly.x = wr - 96.0;
                jelly.vx = -jelly.vx.abs().max(8.0);
            }

            if jelly.y < min_y {
                jelly.y = min_y;
                jelly.vy = 14.0;
            } else if jelly.y > max_y {
                jelly.y = max_y;
                jelly.vy = -22.0;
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
            if !self.seaweeds.is_empty() {
                let idx = self.rng.range_usize(0, self.seaweeds.len());
                let sw = &self.seaweeds[idx];
                let bx = sw.x + self.rng.range_f32(-6.0, 10.0);
                let by = sw.base_y - 42.0;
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

    /// Emit all visible ASCII lines intersecting a specific monitor `vp` (zero heap allocations).
    ///
    /// Emits viewport-local pixel coordinates `(x_px, y_px, text, rgb, alpha)`.
    pub fn emit_draw_commands_for_viewport<F>(
        &self,
        vp: ViewportRect,
        cell_w: f32,
        cell_h: f32,
        ghost_mode: bool,
        mut emit: F,
    ) where
        F: FnMut(i32, i32, &str, Rgb, u8),
    {
        let palette = self.theme.palette();
        let ox = vp.left;
        let oy = vp.top;
        let vw = vp.width();
        let vh = vp.height();
        let margin_cull = 180.0_f32;

        // 1. Bottom swaying seaweeds anchored to this monitor
        for sw in &self.seaweeds {
            if sw.x < vp.left - 32.0 || sw.x > vp.right + 32.0 {
                continue;
            }
            for seg in 0..sw.segments {
                let phase = self.time * sw.freq + sw.phase + (seg as f32) * 0.58;
                let sway = phase.sin();
                let glyph = if seg + 1 == sw.segments {
                    if sway > 0.35 {
                        "/"
                    } else if sway < -0.35 {
                        "\\"
                    } else {
                        "~"
                    }
                } else if sway > 0.25 {
                    ")"
                } else if sway < -0.25 {
                    "("
                } else {
                    "|"
                };

                let px = (sw.x - ox + sway * (seg as f32) * 1.45).round() as i32;
                let py = (sw.base_y - oy - ((seg + 1) as f32) * cell_h).round() as i32;
                let color = if seg + 2 >= sw.segments {
                    palette.seaweed_tip
                } else {
                    palette.seaweed
                };
                emit(px, py, glyph, color, 205);

                if sw.double_strand && seg + 1 < sw.segments {
                    let glyph2 = if sway > 0.0 { "(" } else { ")" };
                    let px2 = px + (cell_w * 0.95).round() as i32;
                    emit(px2, py + 2, glyph2, palette.seaweed, 170);
                }
            }
        }

        // 2. Rising bubbles
        for b in &self.bubbles {
            if b.x < vp.left - 24.0 || b.x > vp.right + 24.0 || b.y < vp.top - 24.0 || b.y > vp.bottom + 24.0 {
                continue;
            }
            let symbol = if b.age < 1.2 {
                "."
            } else if b.age < 3.0 {
                "°"
            } else if b.age < 5.5 {
                "o"
            } else {
                "O"
            };
            let local_y = b.y - oy;
            let surface_fade = ((local_y / (vh * 0.16)).clamp(0.0, 1.0) * 200.0) as u8;
            let life_fade = (((b.max_age - b.age) / 1.5).clamp(0.0, 1.0) * 200.0) as u8;
            let alpha = surface_fade.min(life_fade).max(30);
            emit((b.x - ox).round() as i32, local_y.round() as i32, symbol, palette.bubble, alpha);
        }

        // 3. Sinking food pellets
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
            emit((f.x - ox).round() as i32, (f.y - oy).round() as i32, symbol, palette.food, fade);
        }

        // 4. Drifting translucent jellyfish
        for jelly in &self.jellyfishes {
            if jelly.x < vp.left - margin_cull || jelly.x > vp.right + margin_cull {
                continue;
            }
            let frame_idx = if jelly.pulse_phase < 1.6 {
                1
            } else if jelly.pulse_phase < 3.9 {
                2
            } else {
                0
            };
            let lines = Jellyfish::FRAMES[frame_idx];
            let base_x = (jelly.x - ox).round() as i32;
            let base_y = (jelly.y - oy).round() as i32;
            for (row, &line) in lines.iter().enumerate() {
                let alpha = if row < 2 { 215 } else { 175 };
                emit(
                    base_x,
                    base_y + (row as f32 * cell_h).round() as i32,
                    line,
                    palette.jellyfish,
                    alpha,
                );
            }
        }

        // 5. Swimming ASCII fish (seamless seam crossing!)
        for fish in &self.fishes {
            if fish.x < vp.left - margin_cull || fish.x > vp.right + margin_cull {
                continue;
            }
            let bob_y = (self.time * fish.bob_freq + fish.bob_phase).sin() * fish.bob_amp;
            let eating = fish.eating_timer > 0.0;
            let lines = fish
                .species
                .sprite(fish.facing_right, fish.anim_frame, eating);
            let half_w = (fish.species.approx_char_width() as f32 * cell_w) * 0.5;
            let half_h = (fish.species.line_count() as f32 * cell_h) * 0.5;
            let base_x = (fish.x - ox - half_w).round() as i32;
            let base_y = (fish.y - oy + bob_y - half_h).round() as i32;
            let color = palette.fish_colors[fish.color_idx % palette.fish_colors.len()];

            for (row, &line) in lines.iter().enumerate() {
                emit(
                    base_x,
                    base_y + (row as f32 * cell_h).round() as i32,
                    line,
                    color,
                    245,
                );
            }
        }

        // 5b. Patrolling / hunting ASCII predator sharks
        for pred in &self.predators {
            if pred.x < vp.left - margin_cull || pred.x > vp.right + margin_cull {
                continue;
            }
            let bob_y = pred.bob_phase.sin() * 4.5;
            let lines = pred.sprite();
            let half_w = (Predator::APPROX_CHAR_WIDTH * cell_w) * 0.5;
            let half_h = (Predator::LINE_COUNT * cell_h) * 0.5;
            let base_x = (pred.x - ox - half_w).round() as i32;
            let base_y = (pred.y - oy + bob_y - half_h).round() as i32;
            let color = if pred.is_lunging() {
                palette.predator_lunge
            } else {
                palette.predator
            };

            for (row, &line) in lines.iter().enumerate() {
                emit(
                    base_x,
                    base_y + (row as f32 * cell_h).round() as i32,
                    line,
                    color,
                    250,
                );
            }
        }

        // 6. Alert Whales towing CLI / Webhook banners seamlessly across all monitors
        for whale in &self.active_whales {
            let whale_px_w = (whale.total_chars as f32) * cell_w + 48.0;
            if whale.x > vp.right + 48.0 || whale.x + whale_px_w < vp.left - 48.0 {
                continue;
            }
            let bob_y = whale.bob_phase.sin() * 6.0;
            let bx = (whale.x - ox).round() as i32;
            let by = (whale.y - oy + bob_y).round() as i32;
            let row_h = cell_h.round() as i32;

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

            emit(bx, by, spout0, palette.bubble, 235);
            emit(bx, by + row_h, spout1, palette.bubble, 240);
            emit(bx, by + row_h * 2, tail_top, palette.whale, 250);
            emit(bx, by + row_h * 3, tail_mid, palette.whale, 250);
            emit(bx, by + row_h * 4, " |  O        \\___/  |", palette.whale, 255);
            let banner_x = bx + (21.0 * cell_w).round() as i32;
            emit(banner_x, by + row_h * 4, &whale.banner_line, palette.banner, 255);
            emit(bx, by + row_h * 5, wave, palette.whale_wave, 215);
        }

        // 7. Subtle Feeding Mode indicator when Ghost Mode (Click-Through) is OFF
        if !ghost_mode {
            let hint = "[ FEEDING MODE: Left-Click desktop to drop food | Right-Click -> Ghost Mode ]";
            let hint_w = (hint.len() as f32) * cell_w;
            let hx = ((vw - hint_w) * 0.5).max(16.0).round() as i32;
            emit(hx, 14, hint, palette.hud, 235);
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
    }

    #[test]
    fn alert_whale_tows_formatted_banner_and_exits() {
        let mut aq = Aquarium::new(1000.0, 700.0, 99);
        aq.push_alert("cargo build done\r\n");
        assert_eq!(aq.active_whale_count(), 1);
        assert!(aq.active_whales[0]
            .banner_line
            .contains("[ ><====> | cargo build done ]"));

        for _ in 0..600 {
            aq.update(1.0 / 30.0);
        }
        assert_eq!(aq.active_whale_count(), 0, "Whale should swim cleanly offscreen");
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
            Theme::MatrixGreen.palette().fish_colors[0],
            Theme::AmberTerminal.palette().fish_colors[0]
        );
        assert_ne!(
            Theme::AmberTerminal.palette().fish_colors[0],
            Theme::OceanCyan.palette().fish_colors[0]
        );
    }
}
