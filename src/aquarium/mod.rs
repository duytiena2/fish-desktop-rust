//! Pure ASCII Aquarium simulation engine (zero Win32 dependencies).
//!
//! Modular layout:
//! - `entities`: data structures, themes, day/night lighting, presets & alert sanitizing
//! - `spine`: 3D depth-scale projection, underwater haze, 3D yaw U-turns & FABRIK spine solver
//! - `fish_sim`: 3D Boids schooling, predator avoidance, food pursuit & cursor interaction
//! - `predator_sim`: shark AI (Patrol/Stalk/Chase/Cooldown), jaws bite effects & ecosystem respawn
//! - `jellyfish_sim`: 3D bioluminescent jellyfish pulse-and-glide & tentacle trail physics
//! - `render`: zero-allocation 1-pass plane-bucketed 3D renderer, caustics & water ripples

#![cfg_attr(not(windows), allow(dead_code))]

mod entities;
mod fish_sim;
mod jellyfish_sim;
mod predator_sim;
mod render;
mod spine;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

pub use entities::{DayNightMode, DensityPreset, Rgb, TankStyle, Theme, ViewportRect};

use entities::{
    parse_alert_mood, AlertMood, AlertWhale, BiteParticle, Bubble, EatPopup, Fish, FoodPellet,
    Jellyfish, Predator, PredatorState, Rng, WaterRipple, DEFAULT_POMODORO_MINUTES,
    MAX_ACTIVE_WHALES, MAX_BITE_PARTICLES, MAX_BUBBLES, MAX_EAT_POPUPS, MAX_FISHES,
    MAX_FOOD_PELLETS, MAX_WATER_RIPPLES,
};
use spine::{fish_body_length_px, init_straight_spine, shift_spine};

use crate::jellyfish::{JellyfishVariant, MAX_TENTACLE_SEGMENTS};
use crate::sharks::{SharkMode, SharkVariant};
use crate::species::FishSpecies;
use crate::wildlife::Plankton;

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
    density: DensityPreset,
    caustics_enabled: bool,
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
    water_ripples: Vec<WaterRipple>,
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
    pomodoro_interval_secs: f32,
    pomodoro_elapsed: f32,
    celebration_timer: f32,
    total_meals_fed: u64,
    mid_cell_w: f32,
}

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
            density: DensityPreset::Normal,
            caustics_enabled: true,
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
            water_ripples: Vec::with_capacity(MAX_WATER_RIPPLES),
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
            pomodoro_interval_secs: (DEFAULT_POMODORO_MINUTES as f32) * 60.0,
            pomodoro_elapsed: 0.0,
            celebration_timer: 0.0,
            total_meals_fed: 0,
            mid_cell_w: 10.0,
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

        // Clamp existing entities and translate their 3D spines smoothly to avoid single-frame stretching
        for fish in &mut self.fishes {
            let old_x = fish.x;
            let old_y = fish.y;
            fish.x = fish.x.clamp(wl + 32.0, wr - 32.0);
            let (vt, vb) = vertical_bounds_in(&self.viewports, fish.x);
            fish.y = fish.y.clamp(vt + 32.0, (vb - 64.0).max(vt + 48.0));
            fish.preferred_y = fish
                .preferred_y
                .clamp(vt + 48.0, (vb - 90.0).max(vt + 64.0));
            let dx = fish.x - old_x;
            let dy = fish.y - old_y;
            if dx.abs() > 0.5 || dy.abs() > 0.5 {
                shift_spine(&mut fish.spine_x, &mut fish.spine_y, dx, dy);
            }
        }
        for pred in &mut self.predators {
            let old_x = pred.x;
            let old_y = pred.y;
            pred.x = pred.x.clamp(wl + 48.0, wr - 48.0);
            let (vt, vb) = vertical_bounds_in(&self.viewports, pred.x);
            pred.y = pred.y.clamp(vt + 48.0, (vb - 80.0).max(vt + 64.0));
            pred.preferred_y = pred
                .preferred_y
                .clamp(vt + 64.0, (vb - 110.0).max(vt + 80.0));
            let dx = pred.x - old_x;
            let dy = pred.y - old_y;
            if dx.abs() > 0.5 || dy.abs() > 0.5 {
                shift_spine(&mut pred.spine_x, &mut pred.spine_y, dx, dy);
            }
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

    pub(super) fn total_width(&self) -> f32 {
        (self.world_right - self.world_left).max(320.0)
    }

    pub(super) fn vertical_bounds_at(&self, x: f32) -> (f32, f32) {
        vertical_bounds_in(&self.viewports, x)
    }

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

        for vp_idx in 0..mon_count {
            let vp = self.viewports[vp_idx];
            self.spawn_school_in_viewport(vp, FishSpecies::Minnow, 7, 0.28, 0.36, 0.14);
            self.spawn_school_in_viewport(vp, FishSpecies::StarTetra, 5, 0.72, 0.56, 0.52);

            let layered_species = [
                (FishSpecies::Classic, 0.15_f32),
                (FishSpecies::ReefTang, 0.30_f32),
                (FishSpecies::Angelfish, 0.52_f32),
                (FishSpecies::Classic, 0.88_f32),
                (FishSpecies::FancyKoi, 0.92_f32),
                (FishSpecies::Betta, 0.94_f32),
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
                for (k, slot) in trail_y.iter_mut().enumerate().skip(1) {
                    trail_x[k] = x;
                    *slot = y + (k as f32) * seg_gap;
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

    pub fn set_density(&mut self, density: DensityPreset) {
        self.density = density;
        self.sync_population_to_tank_size();
    }

    pub fn set_caustics_enabled(&mut self, enabled: bool) {
        self.caustics_enabled = enabled;
    }

    pub fn set_mid_cell_width(&mut self, cell_w: f32) {
        if cell_w.is_finite() && cell_w >= 4.0 {
            self.mid_cell_w = cell_w;
        }
    }

    fn sync_population_to_tank_size(&mut self) {
        let target_fish = self
            .density
            .target_fish_for_monitors(self.viewports.len())
            .min(MAX_FISHES);
        while self.fishes.len() < target_fish {
            self.spawn_random_fish();
        }
        // Trim excess non-shiny fish smoothly when switching to a calmer density preset
        while self.fishes.len() > target_fish {
            if let Some(idx) = self.fishes.iter().rposition(|f| !f.is_shiny) {
                self.remove_fish_at(idx);
            } else {
                break;
            }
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
        let center_y = (vp.top + vp.height() * depth_ratio).clamp(vp.top + 80.0, vp.bottom - 130.0);
        let school_color = self.rng.range_usize(0, 4);

        for _ in 0..count {
            if self.fishes.len() >= MAX_FISHES {
                break;
            }
            let speed = profile.base_speed * self.rng.range_f32(0.92, 1.12);
            let x =
                (center_x + self.rng.range_f32(-75.0, 75.0)).clamp(vp.left + 48.0, vp.right - 64.0);
            let y = (center_y + self.rng.range_f32(-48.0, 48.0))
                .clamp(vp.top + 48.0, vp.bottom - 100.0);
            let z = (center_z + self.rng.range_f32(-0.10, 0.10)).clamp(0.04, 0.96);

            let is_shiny = self.rng.next_f32() < 0.06;
            let init_yaw = if facing_right { 0.0_f32 } else { PI };
            let (spine_x, spine_y, spine_z) =
                init_straight_spine(x, y, z, dir, fish_body_length_px(species, z));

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
                spine_y,
                spine_z,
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
        let body_len = (5.5 + 0.55 * 2.8) * 22.5 * sprof.length_scale;
        let (spine_x, spine_y, spine_z) = init_straight_spine(x, y, 0.55, dir, body_len);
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
            spine_y,
            spine_z,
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

    pub fn shark_mode(&self) -> SharkMode {
        self.shark_mode
    }

    pub fn shark_meals_eaten(&self) -> u32 {
        self.shark_meals_eaten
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
            let mote_count = ((vp.width() / 120.0) as usize).clamp(8, 18);
            for _ in 0..mote_count {
                if self.planktons.len() >= 36 {
                    break;
                }
                self.planktons.push(Plankton {
                    x: self.rng.range_f32(vp.left + 12.0, vp.right - 12.0),
                    y: self
                        .rng
                        .range_f32(vp.top + 30.0, (vp.bottom - 50.0).max(vp.top + 60.0)),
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

    /// Enable/disable Pomodoro without resetting an already-running timer when called redundantly.
    pub fn set_pomodoro_enabled(&mut self, enabled: bool) {
        if self.pomodoro_enabled != enabled {
            self.pomodoro_enabled = enabled;
            self.pomodoro_elapsed = 0.0;
        }
    }

    pub fn set_pomodoro_minutes(&mut self, minutes: u32) {
        let clamped = minutes.clamp(1, 180);
        let new_interval = (clamped as f32) * 60.0;
        if (self.pomodoro_interval_secs - new_interval).abs() > 0.5 {
            self.pomodoro_interval_secs = new_interval;
            self.pomodoro_elapsed = 0.0;
        }
    }

    pub fn reset_pomodoro(&mut self) {
        self.pomodoro_elapsed = 0.0;
    }

    pub fn pomodoro_remaining_secs(&self) -> Option<u32> {
        if !self.pomodoro_enabled {
            return None;
        }
        Some(
            (self.pomodoro_interval_secs - self.pomodoro_elapsed)
                .max(0.0)
                .ceil() as u32,
        )
    }

    pub fn set_total_meals_fed(&mut self, count: u64) {
        self.total_meals_fed = count;
    }

    pub fn total_meals_fed(&self) -> u64 {
        self.total_meals_fed
    }

    /// Advance only background timers (Pomodoro) while the aquarium is hidden or fully occluded.
    pub fn tick_background_timers(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 2.0);
        self.update_pomodoro(dt);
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

    pub(super) fn remove_fish_at(&mut self, remove_idx: usize) {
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

    pub(super) fn spawn_shiny_fish_near(&mut self, anchor: Option<(f32, f32)>) {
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
            last.z = 0.90;
            last.preferred_z = 0.88;
            if let Some((ax, ay)) = anchor {
                let nx = (ax + self.rng.range_f32(-48.0, 48.0))
                    .clamp(vp.left + 80.0, (vp.right - 100.0).max(vp.left + 100.0));
                let ny = (ay + self.rng.range_f32(-32.0, 32.0))
                    .clamp(vp.top + 56.0, (vp.bottom - 96.0).max(vp.top + 72.0));
                let dir = if last.facing_right { 1.0 } else { -1.0 };
                let (sx, sy, sz) =
                    init_straight_spine(nx, ny, last.z, dir, fish_body_length_px(species, last.z));
                last.x = nx;
                last.y = ny;
                last.preferred_y = ny;
                last.spine_x = sx;
                last.spine_y = sy;
                last.spine_z = sz;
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

    pub(super) fn spawn_fish_in_viewport(&mut self, vp: ViewportRect, species: FishSpecies) {
        self.spawn_fish_in_viewport_z(vp, species, None);
    }

    pub(super) fn spawn_fish_in_viewport_z(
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
        let (spine_x, spine_y, spine_z) =
            init_straight_spine(x, y, z, dir, fish_body_length_px(species, z));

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
            spine_y,
            spine_z,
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

    /// Drop a cluster of sinking ASCII food pellets near world coordinates `(x, y)` with a water ripple.
    pub fn drop_food_at(&mut self, x: f32, y: f32, count: usize) {
        let clamped_x = x.clamp(self.world_left + 24.0, self.world_right - 24.0);
        let (vt, vb) = self.vertical_bounds_at(clamped_x);
        let clamped_y = y.clamp(vt + 20.0, (vb - 56.0).max(vt + 32.0));
        self.spawn_water_ripple(clamped_x, clamped_y);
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

    fn spawn_water_ripple(&mut self, x: f32, y: f32) {
        if self.water_ripples.len() >= MAX_WATER_RIPPLES {
            self.water_ripples.remove(0);
        }
        self.water_ripples.push(WaterRipple {
            x,
            y,
            age: 0.0,
            max_age: 0.78,
        });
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
            let lane_y = if self
                .active_whales
                .iter()
                .any(|w| (w.y - lane0).abs() < 80.0)
            {
                lane1
            } else {
                lane0
            };
            self.active_whales
                .push(AlertWhale::new(&msg, mood, self.world_right + 36.0, lane_y));
        }
    }

    pub(super) fn spawn_bubble(&mut self, x: f32, y: f32) {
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

    pub(super) fn spawn_eat_popup(&mut self, x: f32, y: f32, words: &'static [&'static str]) {
        self.spawn_eat_popup_colored(x, y, words, None, None);
    }

    pub(super) fn spawn_eat_popup_tracking(
        &mut self,
        x: f32,
        y: f32,
        words: &'static [&'static str],
        follow_fish: Option<usize>,
    ) {
        self.spawn_eat_popup_colored(x, y, words, follow_fish, None);
    }

    pub(super) fn spawn_eat_popup_colored(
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
        self.update_water_ripples(dt);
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
            if self.pomodoro_elapsed >= self.pomodoro_interval_secs {
                self.pomodoro_elapsed = 0.0;
                let mins = (self.pomodoro_interval_secs / 60.0).round() as u32;
                self.push_alert(format!("break: {mins}m passed - rest your eyes & hydrate!"));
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

        // DPI-aware exit margin so high-DPI banners never pop out before clearing the left edge
        let char_px = (self.mid_cell_w * 1.15).max(14.0);
        let left_exit = self.world_left - 80.0;
        self.active_whales
            .retain(|w| w.x + (w.total_chars as f32) * char_px > left_exit);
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

    fn update_water_ripples(&mut self, dt: f32) {
        for r in &mut self.water_ripples {
            r.age += dt;
        }
        self.water_ripples.retain(|r| r.age < r.max_age);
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
