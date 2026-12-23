//! Fish schooling (3D Boids), predator avoidance, food pursuit, cursor ripple, and spine updates.

use std::f32::consts::{PI, TAU};

use super::entities::{DayLighting, TankStyle, MAX_FISHES, TANK_DEPTH_PX};
use super::spine::{fish_body_length_px, step_yaw_3d, update_spine_3d};
use super::Aquarium;
use crate::species::{FishSpecies, SwimContext};

impl Aquarium {
    pub(super) fn update_fishes(&mut self, dt: f32) {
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

            // 1. 3D Flocking & school avoidance tuned per species profile (depth-aware!)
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
                let dz_px = (fz - other.z) * (TANK_DEPTH_PX * 0.65);
                let dist_sq_3d = dx * dx + dy * dy + dz_px * dz_px;
                if dist_sq_3d < 0.001 || dist_sq_3d > neighbor_r2 {
                    continue;
                }
                let dist_3d = dist_sq_3d.sqrt();

                let local_sep = if other.species == fspecies {
                    sep_radius
                } else {
                    72.0_f32.max(sep_radius * 0.78)
                };
                if dist_3d < local_sep {
                    let dist_2d = (dx * dx + dy * dy).sqrt().max(1.0);
                    let strength = (local_sep - dist_3d) / local_sep;
                    sep_x += (dx / dist_2d) * strength * 135.0;
                    sep_y += (dy / dist_2d) * strength * 100.0;
                }

                if other.species == fspecies && dist_3d < neighbor_radius {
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
                let coh_w =
                    profile.cohesion_weight * if is_zen && is_schooler { 1.32 } else { 1.0 };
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

            // 1b. 3D Predator avoidance — depth-aware fear radius, bait-ball swirl & flash-expansion scatter
            let mut fleeing = false;
            if !is_zen {
                let base_fear_r = profile.fear_radius;
                for pred in &self.predators {
                    let fear_r = if pred.is_stalking() {
                        base_fear_r * pred.variant.profile().stealth_fear_mult
                    } else {
                        base_fear_r
                    };
                    let fear_r2 = fear_r * fear_r;
                    let dx = fx - pred.x;
                    let dy = fy - pred.y;
                    let dz_px = (fz - pred.z) * (TANK_DEPTH_PX * 0.72);
                    let d2_3d = dx * dx + dy * dy + dz_px * dz_px;
                    if d2_3d < fear_r2 {
                        fleeing = true;
                        let dist_3d = d2_3d.sqrt().max(1.0);
                        let dist_2d = (dx * dx + dy * dy).sqrt().max(1.0);
                        let urgency = ((fear_r - dist_3d) / fear_r).clamp(0.25, 1.0);
                        let nx = dx / dist_2d;
                        let ny = dy / dist_2d;
                        let fan_sign = if (i & 1) == 0 { 1.0 } else { -1.0 };
                        let flank_mix = if pred.is_lunging() { 0.55 } else { 0.35 };
                        let scatter_x = nx - ny * flank_mix * fan_sign;
                        let scatter_y = ny + nx * flank_mix * fan_sign;
                        let burst = profile.flee_burst * urgency;
                        steer_x += scatter_x * burst;
                        steer_y += scatter_y * burst;
                        self.fishes[i].panic_timer = self.fishes[i].panic_timer.max(1.25 * urgency);
                        if scatter_x.abs() > 0.15 {
                            self.fishes[i].preferred_dir_x =
                                if scatter_x >= 0.0 { 1.0 } else { -1.0 };
                        }
                    } else if is_schooler && pred.is_stalking() {
                        let swirl_r = base_fear_r * 1.45;
                        if d2_3d < swirl_r * swirl_r {
                            let dist_3d = d2_3d.sqrt().max(1.0);
                            let dist_2d = (dx * dx + dy * dy).sqrt().max(1.0);
                            let proximity =
                                ((swirl_r - dist_3d) / (swirl_r - fear_r).max(1.0)).clamp(0.0, 1.0);
                            let nx = dx / dist_2d;
                            let ny = dy / dist_2d;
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

                if dist < 12.5 && depth_close {
                    food.eaten = true;
                    self.fishes[i].eating_timer = 0.48;
                    self.fishes[i].meals_eaten = self.fishes[i].meals_eaten.saturating_add(1);
                    self.total_meals_fed = self.total_meals_fed.saturating_add(1);

                    let leveled_up = self.fishes[i].meals_eaten == 3;
                    if self.total_meals_fed.is_multiple_of(10) && self.fishes.len() < MAX_FISHES {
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
                    let approach_factor = (dist / 42.0).clamp(0.58, 1.0);
                    let desired_speed = fspecies.max_speed() * approach_factor;
                    let desired_vx = (dx / dist) * desired_speed;
                    let desired_vy = (dy / dist) * desired_speed;
                    steer_x += (desired_vx - fvx) * profile.food_agility;
                    steer_y += (desired_vy - fvy) * profile.food_agility;
                    self.fishes[i].preferred_z +=
                        (0.62 - self.fishes[i].preferred_z) * (3.6 * dt).min(1.0);
                }
            }

            // 2a. Subtle 3D desktop cursor ripple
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
                        steer_z -= 0.75 * strength;
                    } else if profile.cursor_affinity > 0.0
                        && d2 > 48.0 * 48.0
                        && d2 < 235.0 * 235.0
                    {
                        let dist = d2.sqrt();
                        let strength = ((235.0 - dist) / 235.0) * profile.cursor_affinity;
                        steer_x += (-dx / dist) * 68.0 * strength;
                        steer_y += (-dy / dist) * 52.0 * strength;
                        steer_z += 0.55 * strength;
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

            // 2b. Species-specific steering personality hook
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

            // 3. Peaceful 3D wandering cruise
            let fish = &mut self.fishes[i];
            fish.wander_timer -= dt;
            if fish.wander_timer <= 0.0 {
                fish.wander_timer = self
                    .rng
                    .range_f32(profile.wander_interval.0, profile.wander_interval.1);
                fish.preferred_y = self.rng.range_f32(pref_band_top, pref_band_bot);
                if self.rng.next_f32() < profile.reverse_chance {
                    fish.preferred_dir_x = -fish.preferred_dir_x;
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
            let mood_speed = (if celebrating {
                1.25
            } else {
                lighting.speed_mult
            }) * zen_calm;

            if !chasing_food && !fleeing {
                let tail_kick = (fish.swim_phase * 0.5).sin().max(0.0);
                let glide_mult = 1.0 + profile.burst_glide * (tail_kick - 0.25);
                let target_vx = fish.preferred_dir_x
                    * profile.base_speed
                    * depth_speed
                    * mood_speed
                    * glide_mult;
                let target_vy = ((fish.preferred_y - fish.y) * 0.48).clamp(-38.0, 38.0);
                steer_x += (target_vx - fish.vx) * profile.cruise_responsiveness;
                steer_y += (target_vy - fish.vy) * (profile.cruise_responsiveness * 0.95);
            }

            // 4. Soft boundary turnaround with 3D arc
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
            fish.y =
                (fish.y + fish.vy * dt).clamp(cur_top + 16.0, (cur_bot - 48.0).max(cur_top + 32.0));

            let z_pull = (fish.preferred_z - fish.z) * 1.45 + steer_z;
            fish.vz += z_pull * dt;
            fish.vz *= (-2.0 * dt).exp();
            fish.vz = fish.vz.clamp(-0.52, 0.52);
            fish.z = (fish.z + fish.vz * dt).clamp(0.02, 0.98);

            // 5. True 3D yaw heading in (X, Z) plane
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
}
