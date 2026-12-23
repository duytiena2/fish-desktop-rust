//! 3D bioluminescent jellyfish pulse-and-glide physics, fish/cursor evasion, and trailing tentacles.

use std::f32::consts::TAU;

use super::entities::DayLighting;
use super::Aquarium;
use crate::jellyfish::{JellyfishSteerContext, MAX_TENTACLE_SEGMENTS};
use crate::species::FishSpecies;

struct JellyfishWanderChoice {
    tilt: f32,
    preferred_y: f32,
    next_timer: f32,
    preferred_z: Option<f32>,
    pause_timer: Option<f32>,
}

impl Aquarium {
    pub(super) fn update_jellyfishes(&mut self, dt: f32) {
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
                        let dist = d2.sqrt();
                        let strength = (55.0 - dist) / 55.0;
                        ext_ax += (dx / dist) * 42.0 * strength;
                        ext_ay += (dy / dist) * 32.0 * strength;
                        triggered_ripple = true;
                    } else if (55.0 * 55.0..175.0 * 175.0).contains(&d2) {
                        let dist = d2.sqrt();
                        let strength =
                            ((175.0 - dist) / 120.0).clamp(0.25, 1.0) * jprof.cursor_response;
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
                let strength = (prox * speed_factor * approach_bonus * size_weight).clamp(0.0, 1.0);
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

            let new_wander = if self.jellyfishes[idx].tilt_timer - dt <= 0.0 {
                let mut tilt_choice = self.rng.range_f32(-jprof.max_tilt, jprof.max_tilt);
                if jx < wl + 140.0 {
                    tilt_choice = tilt_choice.abs().max((jprof.max_tilt * 0.45).max(0.16));
                } else if jx > wr - 140.0 {
                    tilt_choice = -tilt_choice.abs().max((jprof.max_tilt * 0.45).max(0.16));
                }
                let preferred_y = self.rng.range_f32(band_top, band_bot);
                let next_timer = self
                    .rng
                    .range_f32(jprof.wander_interval.0, jprof.wander_interval.1);
                let preferred_z = if self.rng.next_f32() < jprof.z_wander_chance {
                    Some(
                        self.rng
                            .range_f32(jprof.preferred_z_range.0, jprof.preferred_z_range.1),
                    )
                } else {
                    None
                };
                let pause_timer = if self.rng.next_f32() < jprof.pause_chance {
                    Some(self.rng.range_f32(1.4, 3.2))
                } else {
                    None
                };
                Some(JellyfishWanderChoice {
                    tilt: tilt_choice,
                    preferred_y,
                    next_timer,
                    preferred_z,
                    pause_timer,
                })
            } else {
                None
            };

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
            if let Some(choice) = new_wander {
                jelly.target_tilt = choice.tilt;
                jelly.preferred_y = choice.preferred_y;
                jelly.tilt_timer = choice.next_timer;
                if let Some(pz) = choice.preferred_z {
                    jelly.preferred_z = pz;
                }
                if let Some(pt) = choice.pause_timer {
                    jelly.pause_timer = pt;
                }
            }
            jelly.tilt += (jelly.target_tilt - jelly.tilt) * (1.8 * dt).min(1.0);

            let pausing = jelly.pause_timer > 0.0 && !triggered_ripple;
            let burst_ratio = (jelly.ripple_timer / 1.1)
                .clamp(0.0, 1.0)
                .max(evade_urgency);
            let ripple_boost = 1.0 + 0.65 * burst_ratio;
            jelly.pulse_phase = (jelly.pulse_phase
                + dt * jelly.pulse_freq * lighting.speed_mult * ripple_boost)
                % TAU;
            let raw_pulse = (jelly.pulse_phase.sin() - 0.15).max(0.0);
            let pulse_power = if pausing { raw_pulse * 0.18 } else { raw_pulse };

            let mut ax = ext_ax;
            let mut ay = ext_ay;
            if pulse_power > 0.0 {
                let thrust_boost = 1.0 + 0.65 * burst_ratio;
                ax += jelly.tilt.sin() * jprof.pulse_thrust * pulse_power * 2.1 * thrust_boost;
                ay += -jelly.tilt.cos() * jprof.pulse_thrust * pulse_power * 2.3 * thrust_boost;
            } else {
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

            let target_vz = ((jelly.preferred_z - jelly.z + ext_az) * 0.55).clamp(-0.14, 0.14);
            jelly.vz += (target_vz - jelly.vz) * (1.8 * dt).min(1.0);
            jelly.z = (jelly.z + jelly.vz * dt).clamp(0.06, 0.84);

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
}
