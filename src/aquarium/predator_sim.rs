//! Predator shark hunting state machine (Patrol / Stalk / Chase / Cooldown), bite effects & respawn.

use std::cmp::Reverse;
use std::f32::consts::{PI, TAU};

use super::entities::{
    BiteParticle, BiteParticleKind, DayLighting, PredatorState, TankStyle, MAX_BITE_PARTICLES,
    MAX_FISHES, TANK_DEPTH_PX,
};
use super::spine::{
    fish_body_length_px, init_straight_spine, step_yaw_3d, update_spine_3d, z_to_scale_idx,
};
use super::Aquarium;
use crate::species::FishSpecies;

impl Aquarium {
    pub(super) fn update_bite_particles(&mut self, dt: f32) {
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

    pub(super) fn update_respawn_queue(&mut self, dt: f32) {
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
                let (sx, sy, sz) = init_straight_spine(
                    fish.x,
                    fish.y,
                    fish.z,
                    dir,
                    fish_body_length_px(species, fish.z),
                );
                fish.spine_x = sx;
                fish.spine_y = sy;
                fish.spine_z = sz;
            }
        }
    }

    fn spawn_bite_particle(&mut self, particle: BiteParticle) {
        if self.bite_particles.len() >= MAX_BITE_PARTICLES {
            self.bite_particles.remove(0);
        }
        self.bite_particles.push(particle);
    }

    pub(super) fn trigger_shark_bite_effects(
        &mut self,
        x: f32,
        y: f32,
        z: f32,
        species: FishSpecies,
    ) {
        let scale_idx = z_to_scale_idx(z);

        // 1. Organic burst of drifting fish scales & water mist from the jaws impact
        const SCALE_GLYPHS: &[&str] = &["·", "°", "✦", "'", "~", "*"];
        for i in 0..12 {
            let angle = (i as f32 / 12.0) * TAU + self.rng.range_f32(-0.35, 0.35);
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

        // 6. Shockwave panic scatter on nearby surviving fish (3D depth-aware)
        const SHOCK_RADIUS: f32 = 250.0;
        let shock_r2 = SHOCK_RADIUS * SHOCK_RADIUS;
        for fish in &mut self.fishes {
            let dx = fish.x - x;
            let dy = fish.y - y;
            let dz_px = (fish.z - z) * (TANK_DEPTH_PX * 0.72);
            let d2 = dx * dx + dy * dy + dz_px * dz_px;
            if d2 < shock_r2 {
                let dist_3d = d2.sqrt().max(1.0);
                let dist_2d = (dx * dx + dy * dy).sqrt().max(1.0);
                let urgency = ((SHOCK_RADIUS - dist_3d) / SHOCK_RADIUS).clamp(0.3, 1.0);
                let nx = dx / dist_2d;
                let ny = dy / dist_2d;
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

    pub(super) fn update_predators(&mut self, dt: f32) {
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
                                let ahead_dot = (dx / dist) * head_dir_x;
                                let facing_penalty = if ahead_dot >= 0.0 { 0.85 } else { 1.25 };
                                let score = dist * facing_penalty + dz * 180.0;
                                if score < best_score {
                                    best_score = score;
                                    best_target = Some((fi, dist));
                                }
                            }
                            if let Some((target_idx, dist)) = best_target {
                                if (pred.enraged_timer > 0.0 || pred.hunger > 0.85) && dist < 220.0
                                {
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
                        } else if (dist < 225.0 && dz < 0.28) || (next_timer <= 0.0 && dist < 320.0)
                        {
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
                        pred.state = PredatorState::Patrol { scan_cooldown: 1.2 };
                    } else {
                        let (mouth_x, mouth_y) = pred.mouth_pos();
                        let hit_rx = (13.0 + pred.z * 9.5) * sprof.length_scale;
                        let hit_ry = (10.0 + pred.z * 7.5) * sprof.length_scale;
                        let can_snap = pred.turn_visual.abs() > 0.25;

                        let mut bite_hit: Option<(usize, f32, f32, f32, FishSpecies)> = None;
                        let target = &self.fishes[target_idx];
                        let dx_mouth = target.x - mouth_x;
                        let dy_mouth = target.y - mouth_y;
                        let dist_mouth =
                            (dx_mouth * dx_mouth + dy_mouth * dy_mouth).sqrt().max(1.0);
                        let dz_target = (pred.z - target.z).abs();
                        let in_jaws =
                            (dx_mouth / hit_rx).powi(2) + (dy_mouth / hit_ry).powi(2) <= 1.0;

                        let primary_already_caught = caught_events
                            .iter()
                            .any(|(ci, _, _, _, _)| *ci == target_idx);
                        if can_snap && !primary_already_caught && in_jaws && dz_target < 0.28 {
                            bite_hit =
                                Some((target_idx, target.x, target.y, target.z, target.species));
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
                            if dist_mouth < 140.0 && dz_target < 0.42 && !target.is_shiny {
                                pred.jaws_open = true;
                            }
                            if dist_mouth < 175.0 {
                                max_speed = sprof.burst_speed;
                            }
                            let lead_t = (dist_mouth / 210.0).clamp(0.05, 0.45);
                            let aim_x = (target.x + target.vx * lead_t).clamp(wl + 32.0, wr - 32.0);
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

            let left_bound = wl + margin_x;
            let right_bound = wr - margin_x;
            if pred.x < left_bound {
                steer_x += 230.0 * ((left_bound - pred.x) / margin_x).max(0.25);
                if pred.preferred_dir_x < 0.0 {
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

            // Enraged mode boosts speed above normal patrol/chase rather than clamping chase slower!
            if pred.enraged_timer > 0.0 {
                pred.enraged_timer = (pred.enraged_timer - dt).max(0.0);
                max_speed = (max_speed * 1.18).max(185.0);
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
            pred.y =
                (pred.y + pred.vy * dt).clamp(cur_top + 24.0, (cur_bot - 64.0).max(cur_top + 48.0));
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
            let head_z =
                (pred.z + (pred.yaw.sin() * (pred_len * 0.5)) / TANK_DEPTH_PX).clamp(0.05, 0.98);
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

        caught_events.sort_by_key(|a| Reverse(a.0));
        for (fish_idx, fx, fy, fz, species) in caught_events {
            self.remove_fish_at(fish_idx);
            self.trigger_shark_bite_effects(fx, fy, fz, species);
        }
    }
}
