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
    pub bubble_cooldown: f32,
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

/// Bottom-anchored swaying seaweed stalk.
#[derive(Debug, Clone)]
pub struct Seaweed {
    pub x: f32,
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

/// Primary simulation container holding all aquarium entities and state.
pub struct Aquarium {
    width: f32,
    height: f32,
    time: f32,
    theme: Theme,
    rng: Rng,
    fishes: Vec<Fish>,
    jellyfishes: Vec<Jellyfish>,
    seaweeds: Vec<Seaweed>,
    bubbles: Vec<Bubble>,
    foods: Vec<FoodPellet>,
    active_whales: Vec<AlertWhale>,
    pending_alerts: VecDeque<String>,
    ambient_bubble_timer: f32,
}

const MAX_FISHES: usize = 48;
const MAX_BUBBLES: usize = 64;
const MAX_FOOD_PELLETS: usize = 48;
const MAX_ACTIVE_WHALES: usize = 2;

impl Aquarium {
    pub fn new(width: f32, height: f32, seed: u64) -> Self {
        let mut aq = Self {
            width: width.max(320.0),
            height: height.max(240.0),
            time: 0.0,
            theme: Theme::OceanCyan,
            rng: Rng::new(seed),
            fishes: Vec::with_capacity(24),
            jellyfishes: Vec::with_capacity(4),
            seaweeds: Vec::with_capacity(16),
            bubbles: Vec::with_capacity(32),
            foods: Vec::with_capacity(24),
            active_whales: Vec::with_capacity(MAX_ACTIVE_WHALES),
            pending_alerts: VecDeque::new(),
            ambient_bubble_timer: 0.0,
        };
        aq.populate_initial_scene();
        aq
    }

    fn populate_initial_scene(&mut self) {
        // Spawn balanced initial ecosystem across all 6 fish species
        let initial_species = [
            FishSpecies::Classic,
            FishSpecies::Classic,
            FishSpecies::StarTetra,
            FishSpecies::StarTetra,
            FishSpecies::StarTetra,
            FishSpecies::Minnow,
            FishSpecies::Minnow,
            FishSpecies::Minnow,
            FishSpecies::Angelfish,
            FishSpecies::Angelfish,
            FishSpecies::ReefTang,
            FishSpecies::ReefTang,
            FishSpecies::FancyKoi,
        ];
        for species in initial_species {
            self.spawn_fish_of_species(species);
        }

        // Spawn 2 drifting jellyfish
        for i in 0..2 {
            let x = self.width * (0.22 + 0.55 * i as f32) + self.rng.range_f32(-60.0, 60.0);
            let y = self.rng.range_f32(self.height * 0.18, self.height * 0.58);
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

        self.rebuild_seaweeds();
    }

    fn rebuild_seaweeds(&mut self) {
        self.seaweeds.clear();
        let count = ((self.width / 150.0) as usize).clamp(6, 16);
        let spacing = self.width / (count as f32 + 1.0);
        for i in 0..count {
            let jitter = self.rng.range_f32(-spacing * 0.28, spacing * 0.28);
            let x = (spacing * (i as f32 + 1.0) + jitter).clamp(24.0, self.width - 48.0);
            let segments = self.rng.range_usize(4, 9);
            self.seaweeds.push(Seaweed {
                x,
                segments,
                phase: self.rng.range_f32(0.0, TAU),
                freq: self.rng.range_f32(1.2, 2.2),
                double_strand: self.rng.next_u64() & 1 == 0,
            });
        }
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.width = width.max(320.0);
        self.height = height.max(240.0);
        for fish in &mut self.fishes {
            fish.x = fish.x.clamp(40.0, self.width - 80.0);
            fish.y = fish.y.clamp(40.0, self.height - 90.0);
            fish.preferred_y = fish.preferred_y.clamp(50.0, self.height - 100.0);
        }
        for jelly in &mut self.jellyfishes {
            jelly.x = jelly.x.clamp(40.0, self.width - 80.0);
            jelly.y = jelly.y.clamp(40.0, self.height - 140.0);
        }
        self.rebuild_seaweeds();
    }

    pub fn theme(&self) -> Theme {
        self.theme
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

    /// Spawn a new random ASCII fish into the aquarium (capped at `MAX_FISHES`).
    pub fn spawn_random_fish(&mut self) {
        if self.fishes.len() >= MAX_FISHES {
            // Recycle the oldest fish to stay strictly memory-bounded
            self.fishes.remove(0);
        }
        let idx = self.rng.range_usize(0, FishSpecies::ALL.len());
        self.spawn_fish_of_species(FishSpecies::from_index(idx));
    }

    fn spawn_fish_of_species(&mut self, species: FishSpecies) {
        let facing_right = (self.rng.next_u64() & 1) == 0;
        let dir = if facing_right { 1.0 } else { -1.0 };
        let speed = species.base_speed() * self.rng.range_f32(0.85, 1.2);
        let margin_y_bottom = (self.height * 0.14).max(95.0);
        let y = self.rng.range_f32(60.0, (self.height - margin_y_bottom).max(100.0));
        let x = self.rng.range_f32(80.0, (self.width - 140.0).max(120.0));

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
            bubble_cooldown: self.rng.range_f32(2.5, 9.0),
        });
    }

    /// Drop a cluster of sinking ASCII food pellets near `(x, y)`.
    pub fn drop_food_at(&mut self, x: f32, y: f32, count: usize) {
        let clamped_x = x.clamp(32.0, self.width - 32.0);
        let clamped_y = y.clamp(24.0, self.height - 64.0);
        for _ in 0..count {
            if self.foods.len() >= MAX_FOOD_PELLETS {
                self.foods.remove(0);
            }
            self.foods.push(FoodPellet {
                x: (clamped_x + self.rng.range_f32(-22.0, 22.0)).clamp(20.0, self.width - 20.0),
                y: (clamped_y + self.rng.range_f32(-10.0, 10.0)).clamp(16.0, self.height - 48.0),
                vy: self.rng.range_f32(26.0, 42.0),
                sway_phase: self.rng.range_f32(0.0, TAU),
                age: 0.0,
                settled_time: 0.0,
                eaten: false,
            });
        }
    }

    /// Convenience helper for tray menu "Feed Fish" — sprinkles food near upper center.
    pub fn drop_food_from_top(&mut self) {
        let x = self.rng.range_f32(self.width * 0.25, self.width * 0.75);
        let y = self.height * 0.14;
        self.drop_food_at(x, y, 5);
    }

    /// Enqueue a webhook/CLI alert message to be towed across the screen by an ASCII whale.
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
        while self.active_whales.len() < MAX_ACTIVE_WHALES {
            let Some(msg) = self.pending_alerts.pop_front() else {
                break;
            };
            // Stagger vertical lanes so concurrent alerts never collide
            let lane_idx = if self
                .active_whales
                .iter()
                .any(|w| (w.y - self.height * 0.16).abs() < 80.0)
            {
                1
            } else {
                0
            };
            let lane_y = if lane_idx == 0 {
                (self.height * 0.16).clamp(48.0, 220.0)
            } else {
                (self.height * 0.34).clamp(168.0, 380.0)
            };
            self.active_whales
                .push(AlertWhale::new(&msg, self.width + 36.0, lane_y));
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
        self.update_fishes(dt);
        self.update_jellyfishes(dt);
        self.update_whales(dt);
        self.update_bubbles(dt);
        self.try_launch_pending_alerts();
    }

    fn update_foods(&mut self, dt: f32) {
        let floor_y = self.height - 28.0;
        for food in &mut self.foods {
            food.age += dt;
            if food.y < floor_y {
                food.y = (food.y + food.vy * dt).min(floor_y);
                food.x = (food.x + (self.time * 2.4 + food.sway_phase).sin() * 14.0 * dt)
                    .clamp(16.0, self.width - 16.0);
            } else {
                food.settled_time += dt;
            }
        }
        self.foods.retain(|f| !f.eaten && f.settled_time < 6.0);
    }

    fn update_fishes(&mut self, dt: f32) {
        // Snapshot positions/velocities/species for allocation-free boids calculations
        let count = self.fishes.len();
        let margin_x = 96.0_f32;
        let margin_top = 48.0_f32;
        let margin_bottom = (self.height * 0.13).max(96.0);

        let mut new_bubbles: [(f32, f32); 8] = [(0.0, 0.0); 8];
        let mut new_bubble_count = 0usize;

        for i in 0..count {
            let (fx, fy, fvx, fvy, fspecies, facing_right) = {
                let f = &self.fishes[i];
                (f.x, f.y, f.vx, f.vy, f.species, f.facing_right)
            };

            // 1. Flocking & school avoidance (separation, alignment, cohesion)
            let mut sep_x = 0.0_f32;
            let mut sep_y = 0.0_f32;
            let mut ali_x = 0.0_f32;
            let mut ali_y = 0.0_f32;
            let mut coh_x = 0.0_f32;
            let mut coh_y = 0.0_f32;
            let mut school_neighbors = 0.0_f32;

            for j in 0..count {
                if i == j {
                    continue;
                }
                let other = &self.fishes[j];
                let dx = fx - other.x;
                let dy = fy - other.y;
                let dist_sq = dx * dx + dy * dy;
                if dist_sq < 0.001 || dist_sq > 210.0 * 210.0 {
                    continue;
                }
                let dist = dist_sq.sqrt();

                // Personal-space separation against ALL nearby fish
                if dist < 76.0 {
                    let strength = (76.0 - dist) / 76.0;
                    sep_x += (dx / dist) * strength * 130.0;
                    sep_y += (dy / dist) * strength * 95.0;
                }

                // Alignment + gentle cohesion within the same species
                if other.species == fspecies && dist < 210.0 {
                    ali_x += other.vx;
                    ali_y += other.vy;
                    coh_x += other.x;
                    coh_y += other.y;
                    school_neighbors += 1.0;
                }
            }

            let mut steer_x = sep_x;
            let mut steer_y = sep_y;

            if school_neighbors > 0.0 {
                let avg_vx = ali_x / school_neighbors;
                let avg_vy = ali_y / school_neighbors;
                steer_x += (avg_vx - fvx) * 0.65;
                steer_y += (avg_vy - fvy) * 0.55;

                let center_x = coh_x / school_neighbors;
                let center_y = coh_y / school_neighbors;
                steer_x += (center_x - fx) * 0.22;
                steer_y += (center_y - fy) * 0.18;
            }

            // 2. Interactive food detection & pursuit
            let mut chasing_food = false;
            let mut nearest_food_idx: Option<usize> = None;
            let mut nearest_dist_sq = 540.0_f32 * 540.0_f32;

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

            if let Some(fi) = nearest_food_idx {
                chasing_food = true;
                let food = &mut self.foods[fi];
                let dx = food.x - fx;
                let dy = food.y - fy;
                let dist = nearest_dist_sq.sqrt().max(1.0);

                if dist < 28.0 {
                    // Consume the food pellet!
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
                fish.wander_timer = self.rng.range_f32(3.0, 8.5);
                // Occasionally change cruise depth or gently reverse course
                fish.preferred_y = self
                    .rng
                    .range_f32(margin_top + 20.0, (self.height - margin_bottom).max(110.0));
                if self.rng.next_f32() < 0.25 {
                    fish.preferred_dir_x = -fish.preferred_dir_x;
                }
            }

            if !chasing_food {
                let target_vx = fish.preferred_dir_x * fspecies.base_speed();
                let target_vy = ((fish.preferred_y - fish.y) * 0.45).clamp(-35.0, 35.0);
                steer_x += (target_vx - fish.vx) * 1.15;
                steer_y += (target_vy - fish.vy) * 1.15;
            }

            // 4. Soft boundary turnaround (gradual steering away from edges)
            let right_bound = self.width - margin_x;
            let bottom_bound = (self.height - margin_bottom).max(margin_top + 60.0);

            if fish.x < margin_x {
                let factor = (margin_x - fish.x) / margin_x;
                steer_x += 220.0 * factor.max(0.25);
                fish.preferred_dir_x = 1.0;
            } else if fish.x > right_bound {
                let factor = (fish.x - right_bound) / margin_x;
                steer_x -= 220.0 * factor.max(0.25);
                fish.preferred_dir_x = -1.0;
            }

            if fish.y < margin_top {
                let factor = (margin_top - fish.y) / margin_top;
                steer_y += 180.0 * factor.max(0.25);
            } else if fish.y > bottom_bound {
                let factor = (fish.y - bottom_bound) / margin_bottom;
                steer_y -= 180.0 * factor.max(0.25);
            }

            // Integrate acceleration smoothly
            fish.vx += steer_x * dt;
            fish.vy += steer_y * dt;

            // Clamp velocity to natural aquatic range
            let max_spd = if chasing_food {
                fspecies.max_speed()
            } else {
                fspecies.base_speed() * 1.35
            };
            let speed_sq = fish.vx * fish.vx + fish.vy * fish.vy;
            if speed_sq > max_spd * max_spd {
                let scale = max_spd / speed_sq.sqrt();
                fish.vx *= scale;
                fish.vy *= scale;
            } else if !chasing_food && speed_sq < 22.0 * 22.0 {
                let dir = if fish.preferred_dir_x >= 0.0 {
                    1.0
                } else {
                    -1.0
                };
                fish.vx += dir * 28.0 * dt;
            }

            fish.x = (fish.x + fish.vx * dt).clamp(8.0, self.width - 24.0);
            fish.y = (fish.y + fish.vy * dt).clamp(16.0, self.height - 48.0);

            // Hysteresis on facing direction prevents horizontal flicker at low vx
            if fish.vx > 10.0 {
                fish.facing_right = true;
            } else if fish.vx < -10.0 {
                fish.facing_right = false;
            }

            // Tail / fin animation speed scales smoothly with swimming velocity
            let speed_norm = (speed_sq.sqrt() / fspecies.base_speed()).clamp(0.6, 2.2);
            fish.anim_timer += dt * (2.6 * speed_norm);
            if fish.anim_timer >= 1.0 {
                fish.anim_timer -= 1.0;
                fish.anim_frame ^= 1;
            }

            if fish.eating_timer > 0.0 {
                fish.eating_timer = (fish.eating_timer - dt).max(0.0);
            }

            // Occasional mouth bubbles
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
        let min_y = 64.0;
        let max_y = (self.height - 150.0).max(160.0);

        for jelly in &mut self.jellyfishes {
            jelly.pulse_phase = (jelly.pulse_phase + dt * jelly.pulse_freq) % TAU;
            let pulse = jelly.pulse_phase.sin();
            // Upward propulsion burst on contraction, slow graceful sink on relaxation
            let target_vy = if pulse > 0.25 { -24.0 * pulse } else { 11.0 };
            jelly.vy += (target_vy - jelly.vy) * 2.5 * dt;

            let current_x = (self.time * 0.45 + jelly.drift_phase).sin() * 14.0;
            jelly.vx += (current_x - jelly.vx) * 0.9 * dt;

            jelly.x += jelly.vx * dt;
            jelly.y += jelly.vy * dt;

            if jelly.x < 48.0 {
                jelly.x = 48.0;
                jelly.vx = jelly.vx.abs().max(8.0);
            } else if jelly.x > self.width - 96.0 {
                jelly.x = self.width - 96.0;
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

        // Remove whales once the entire towed banner has exited off the left edge
        self.active_whales
            .retain(|w| w.x + (w.total_chars as f32) * 14.0 > -80.0);
    }

    fn update_bubbles(&mut self, dt: f32) {
        // Gentle ambient bubbles rising from bottom seaweeds
        self.ambient_bubble_timer -= dt;
        if self.ambient_bubble_timer <= 0.0 {
            self.ambient_bubble_timer = self.rng.range_f32(0.7, 1.9);
            if !self.seaweeds.is_empty() {
                let idx = self.rng.range_usize(0, self.seaweeds.len());
                let sw = &self.seaweeds[idx];
                let bx = sw.x + self.rng.range_f32(-6.0, 10.0);
                let by = self.height - 48.0;
                self.spawn_bubble(bx, by);
            }
        }

        for b in &mut self.bubbles {
            b.age += dt;
            b.y -= b.vy * dt;
            b.x += (self.time * 3.2 + b.wobble_phase).sin() * 14.0 * dt;
        }
        self.bubbles
            .retain(|b| b.y > -20.0 && b.age < b.max_age);
    }

    /// Emit all visible ASCII lines for the current frame with ZERO heap allocations.
    ///
    /// Callback parameters: `(x_px, y_px, text, rgb, alpha)`.
    pub fn emit_draw_commands<F>(
        &self,
        cell_w: f32,
        cell_h: f32,
        ghost_mode: bool,
        mut emit: F,
    ) where
        F: FnMut(i32, i32, &str, Rgb, u8),
    {
        let palette = self.theme.palette();

        // 1. Bottom swaying seaweeds
        for sw in &self.seaweeds {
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

                let px = (sw.x + sway * (seg as f32) * 1.45).round() as i32;
                let py = (self.height - 6.0 - ((seg + 1) as f32) * cell_h).round() as i32;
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

        // 2. Rising bubbles (fade smoothly near the surface)
        for b in &self.bubbles {
            let symbol = if b.age < 1.2 {
                "."
            } else if b.age < 3.0 {
                "°"
            } else if b.age < 5.5 {
                "o"
            } else {
                "O"
            };
            let surface_fade = ((b.y / (self.height * 0.16)).clamp(0.0, 1.0) * 200.0) as u8;
            let life_fade = (((b.max_age - b.age) / 1.5).clamp(0.0, 1.0) * 200.0) as u8;
            let alpha = surface_fade.min(life_fade).max(30);
            emit(b.x.round() as i32, b.y.round() as i32, symbol, palette.bubble, alpha);
        }

        // 3. Sinking food pellets
        for f in &self.foods {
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
            emit(f.x.round() as i32, f.y.round() as i32, symbol, palette.food, fade);
        }

        // 4. Drifting translucent jellyfish
        for jelly in &self.jellyfishes {
            let frame_idx = if jelly.pulse_phase < 1.6 {
                1
            } else if jelly.pulse_phase < 3.9 {
                2
            } else {
                0
            };
            let lines = Jellyfish::FRAMES[frame_idx];
            let base_x = jelly.x.round() as i32;
            let base_y = jelly.y.round() as i32;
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

        // 5. Swimming ASCII fish
        for fish in &self.fishes {
            let bob_y = (self.time * fish.bob_freq + fish.bob_phase).sin() * fish.bob_amp;
            let eating = fish.eating_timer > 0.0;
            let lines = fish
                .species
                .sprite(fish.facing_right, fish.anim_frame, eating);
            let half_w = (fish.species.approx_char_width() as f32 * cell_w) * 0.5;
            let half_h = (fish.species.line_count() as f32 * cell_h) * 0.5;
            let base_x = (fish.x - half_w).round() as i32;
            let base_y = (fish.y + bob_y - half_h).round() as i32;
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

        // 6. Alert Whales towing CLI / Webhook banners
        for whale in &self.active_whales {
            let bob_y = whale.bob_phase.sin() * 6.0;
            let bx = whale.x.round() as i32;
            let by = (whale.y + bob_y).round() as i32;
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
            let hx = ((self.width - hint_w) * 0.5).max(16.0).round() as i32;
            emit(hx, 14, hint, palette.hud, 235);
        }
    }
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
