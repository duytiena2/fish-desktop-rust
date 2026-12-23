//! Zero-allocation 5-plane 3D perspective glyph emitter with 1-pass plane bucketing,
//! pre-decoded UTF-8 sprite buffers, daylight water caustics, and water ripples.

use std::f32::consts::TAU;

use super::entities::{
    AlertMood, BiteParticleKind, DayLighting, Fish, Rgb, TankStyle, ViewportRect, MAX_FISHES,
};
use super::spine::{apply_depth_haze_z, sample_spine_3d, z_to_scale_idx};
use super::Aquarium;
use crate::jellyfish::{JellyfishVariant, MAX_TENTACLE_SEGMENTS};
use crate::species::{classify_glyph_role, ColorRole, SpeciesColors};

const MAX_SPRITE_ROWS: usize = 8;
const MAX_SPRITE_COLS: usize = 32;

impl Aquarium {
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

        // 0. Subtle shimmering daylight caustics rays near the water surface
        if self.caustics_enabled && !is_zen && lighting.night_glow < 0.35 {
            let day_strength = ((0.35 - lighting.night_glow) / 0.35).clamp(0.0, 1.0);
            let caustic_rgb = lighting.apply(palette.caustic, false);
            let ray_count = ((vw / 260.0) as usize).clamp(3, 8);
            let spacing = vw / (ray_count as f32 + 1.0);
            for r_idx in 0..ray_count {
                let phase = (r_idx as f32) * 1.47;
                let base_x =
                    spacing * (r_idx as f32 + 1.0) + (self.time * 0.42 + phase).sin() * 34.0;
                let shimmer = 0.5 + 0.5 * (self.time * 1.35 + phase * 1.9).sin();
                for step in 0..4usize {
                    let t = step as f32 / 3.0;
                    let rx = (base_x - (step as f32) * 14.0
                        + (self.time * 0.85 + phase + t * 2.0).sin() * 6.0)
                        .round() as i32;
                    let ry = (12.0 + (step as f32) * (cell_sizes[1].1 * 1.55)).round() as i32;
                    let alpha = (36.0 * (1.0 - t * 0.68) * shimmer * day_strength) as u8;
                    if alpha >= 10 {
                        let glyph = if step == 3 { "·" } else { "╱" };
                        emit(rx, ry, glyph, caustic_rgb, alpha, 1);
                    }
                }
            }
        }

        // Single-pass plane bucketing on the stack (avoids 5x scans over fishes/predators/jellyfishes!)
        let mut fish_planes = [[0usize; MAX_FISHES]; 5];
        let mut fish_counts = [0usize; 5];
        for (idx, fish) in self.fishes.iter().enumerate() {
            if !self.tank_style.includes_species(fish.species)
                || fish.x < vp.left - margin_cull
                || fish.x > vp.right + margin_cull
            {
                continue;
            }
            let p = z_to_scale_idx(fish.z).min(4);
            let slot = fish_counts[p];
            if slot < MAX_FISHES {
                fish_planes[p][slot] = idx;
                fish_counts[p] = slot + 1;
            }
        }

        let mut jelly_planes = [[0usize; 6]; 5];
        let mut jelly_counts = [0usize; 5];
        if !is_zen && self.jellyfish_enabled {
            for (idx, jelly) in self.jellyfishes.iter().enumerate() {
                if jelly.x < vp.left - margin_cull || jelly.x > vp.right + margin_cull {
                    continue;
                }
                let p = z_to_scale_idx(jelly.z).min(4);
                let slot = jelly_counts[p];
                if slot < 6 {
                    jelly_planes[p][slot] = idx;
                    jelly_counts[p] = slot + 1;
                }
            }
        }

        let mut pred_planes = [[0usize; 4]; 5];
        let mut pred_counts = [0usize; 5];
        if !is_zen {
            for (idx, pred) in self.predators.iter().enumerate() {
                if pred.x < vp.left - margin_cull || pred.x > vp.right + margin_cull {
                    continue;
                }
                let p = z_to_scale_idx(pred.z).min(4);
                let slot = pred_counts[p];
                if slot < 4 {
                    pred_planes[p][slot] = idx;
                    pred_counts[p] = slot + 1;
                }
            }
        }

        let mut utf8_jelly = [0u8; 4];

        for plane in 0..5usize {
            // Plankton motes live on planes 0 (far), 2 (mid), and 4 (near)
            if plane == 0 || plane == 2 || plane == 4 {
                let target_layer = plane / 2;
                let pad = if plane == 4 { 16.0 } else { 12.0 };
                for mote in &self.planktons {
                    let layer_match = if target_layer == 2 {
                        mote.depth_layer >= 2
                    } else {
                        mote.depth_layer as usize == target_layer
                    };
                    if (is_zen && !mote.bright)
                        || !layer_match
                        || mote.x < vp.left - pad
                        || mote.x > vp.right + pad
                        || mote.y < vp.top - pad
                        || mote.y > vp.bottom + pad
                    {
                        continue;
                    }
                    let shimmer = 0.55 + 0.45 * (self.time * 2.1 + mote.drift_phase).sin();
                    let (base_a, min_a, max_a, glow_w) = match plane {
                        0 => (52.0, 24.0, 140.0, 0.50),
                        2 => (82.0, 30.0, 170.0, 0.45),
                        _ => (96.0, 36.0, 185.0, 0.45),
                    };
                    let alpha = (base_a * shimmer * (1.0 + lighting.night_glow * glow_w))
                        .clamp(min_a, max_a) as u8;
                    let glyph = if plane >= 2 && mote.bright && lighting.night_glow > 0.35 {
                        "°"
                    } else {
                        "·"
                    };
                    let mut color = lighting.apply(palette.plankton, mote.bright);
                    if plane == 0 {
                        color = apply_depth_haze_z(color, haze_rgb, 0.08);
                    }
                    emit(
                        (mote.x - ox).round() as i32,
                        (mote.y - oy).round() as i32,
                        glyph,
                        color,
                        alpha,
                        plane,
                    );
                }
            }

            // Jellyfishes on this plane
            for &j_idx in &jelly_planes[plane][..jelly_counts[plane]] {
                let jelly = &self.jellyfishes[j_idx];
                let char_scale = match plane {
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
                let tentacle_rgb =
                    apply_depth_haze_z(lighting.apply(jcolors.tentacle, false), haze_rgb, jelly.z);
                let spark_rgb =
                    apply_depth_haze_z(lighting.apply(jcolors.spark, true), haze_rgb, jelly.z);

                let bell_alpha = (118.0 + jelly.z * 130.0).clamp(112.0, 248.0) as u8;
                let sin_t = jelly.tilt.sin();
                let cos_t = jelly.tilt.cos();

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
                                (
                                    "·",
                                    if ripple_flash {
                                        spark_rgb
                                    } else {
                                        tentacle_rgb
                                    },
                                )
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

            // Fishes on this plane
            for &f_idx in &fish_planes[plane][..fish_counts[plane]] {
                emit_fish_entity(
                    &self.fishes[f_idx],
                    self.time,
                    ox,
                    oy,
                    cell_sizes,
                    theme_idx,
                    lighting,
                    haze_rgb,
                    &mut emit,
                );
            }

            // Predators on this plane
            for &p_idx in &pred_planes[plane][..pred_counts[plane]] {
                let pred = &self.predators[p_idx];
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
                let scale_factor =
                    (0.58 + pred.z * 0.52) * pred.variant.profile().length_scale.clamp(0.88, 1.16);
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
                    &mut emit,
                );
            }
        }

        // Translucent rising bubbles (`·`, `°`, `◦`, `○`) capped at mid scale
        let bubble_color = lighting.apply(palette.bubble, false);
        for b in &self.bubbles {
            if b.x < vp.left - 24.0
                || b.x > vp.right + 24.0
                || b.y < vp.top - 24.0
                || b.y > vp.bottom + 24.0
            {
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
            emit(
                (b.x - ox).round() as i32,
                local_y.round() as i32,
                symbol,
                bubble_color,
                alpha,
                b_scale,
            );
        }

        // Expanding water ripples when dropping food on desktop
        for rip in &self.water_ripples {
            if rip.x < vp.left - 64.0
                || rip.x > vp.right + 64.0
                || rip.y < vp.top - 48.0
                || rip.y > vp.bottom + 48.0
            {
                continue;
            }
            let progress = (rip.age / rip.max_age).clamp(0.0, 1.0);
            let alpha = (((1.0 - progress).powf(1.2)) * 168.0) as u8;
            if alpha <= 10 {
                continue;
            }
            let radius_x = 8.0 + progress * 38.0;
            let radius_y = 3.0 + progress * 14.0;
            let cx = rip.x - ox;
            let cy = rip.y - oy;
            let (left_g, right_g) = if progress < 0.55 {
                ("(", ")")
            } else {
                ("~", "~")
            };
            emit(
                (cx - radius_x).round() as i32,
                (cy - cell_sizes[1].1 * 0.5).round() as i32,
                left_g,
                bubble_color,
                alpha,
                1,
            );
            emit(
                (cx + radius_x - cell_sizes[1].0).round() as i32,
                (cy - cell_sizes[1].1 * 0.5).round() as i32,
                right_g,
                bubble_color,
                alpha,
                1,
            );
            if progress > 0.2 {
                let top_alpha = ((alpha as u32 * 2) / 3) as u8;
                emit(
                    (cx - cell_sizes[0].0 * 0.5).round() as i32,
                    (cy - radius_y).round() as i32,
                    "·",
                    bubble_color,
                    top_alpha,
                    0,
                );
                emit(
                    (cx - cell_sizes[0].0 * 0.5).round() as i32,
                    (cy + radius_y).round() as i32,
                    "·",
                    bubble_color,
                    top_alpha,
                    0,
                );
            }
        }

        // Sinking food pellets
        let food_color = lighting.apply(palette.food, true);
        for f in &self.foods {
            if f.x < vp.left - 24.0
                || f.x > vp.right + 24.0
                || f.y < vp.top - 24.0
                || f.y > vp.bottom + 24.0
            {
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

        // Shark bite impact particles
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

        // Floating eat / growth / shiny / shark-bite popups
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
            emit(
                bx,
                by + row_h * 4,
                " |  O        \\___/  |",
                whale_rgb,
                255,
                2,
            );
            let banner_x = bx + (21.0 * mid_cw).round() as i32;
            emit(
                banner_x,
                by + row_h * 4,
                &whale.banner_line,
                banner_rgb,
                255,
                2,
            );
            emit(bx, by + row_h * 5, wave, wave_rgb, 215, 2);
        }

        // Subtle Feeding Mode indicator when Ghost Mode (Click-Through) is OFF
        if !ghost_mode {
            let hint =
                "[ FEEDING MODE: Left-Click desktop to drop food | Right-Click -> Ghost Mode ]";
            let hint_w = (hint.len() as f32) * mid_cw;
            let hx = ((vw - hint_w) * 0.5).max(16.0).round() as i32;
            emit(hx, 14, hint, lighting.apply(palette.hud, true), 235, 2);
        }
    }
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
    let energy_amp = (0.78 + 0.36 * (speed_now / profile.base_speed.max(1.0))).clamp(0.75, 1.45)
        * maturity_boost;

    let colors = fish
        .species
        .colors(theme_idx, fish.color_idx, fish.is_shiny);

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
/// Pre-decodes sprite rows into a fixed stack char grid (`O(L)` once) instead of calling
/// `line.chars().nth(col_idx)` inside the inner `(col, row)` loop.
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
    let row_count = lines.len().min(MAX_SPRITE_ROWS);
    if row_count == 0 || spine_x.is_empty() {
        return;
    }

    let mut char_grid = [[' '; MAX_SPRITE_COLS]; MAX_SPRITE_ROWS];
    let mut row_lens = [0usize; MAX_SPRITE_ROWS];
    let mut max_cols = 1usize;

    for (r, &line) in lines.iter().take(row_count).enumerate() {
        let mut len = 0usize;
        for ch in line.chars().take(MAX_SPRITE_COLS) {
            char_grid[r][len] = ch;
            len += 1;
        }
        row_lens[r] = len;
        max_cols = max_cols.max(len);
    }

    let span_cols = (max_cols.saturating_sub(1)).max(1) as f32;
    let center_row = (row_count as f32 - 1.0) * 0.5;

    let z_head = spine_z[0];
    let z_tail = spine_z[spine_z.len() - 1];
    let retreating = z_head < z_tail;
    let col_left_to_right = if visual_right {
        !retreating
    } else {
        retreating
    };

    let mut utf8_buf = [0u8; 4];

    for step in 0..max_cols {
        let col_idx = if col_left_to_right {
            step
        } else {
            max_cols - 1 - step
        };

        let s = if visual_right {
            1.0 - (col_idx as f32 / span_cols)
        } else {
            col_idx as f32 / span_cols
        }
        .clamp(0.0, 1.0);

        let (sx, sy, sz, tx, tz) = sample_spine_3d(spine_x, spine_y, spine_z, s);
        // Compact 5-line predators step down one font tier and cap at mid scale (2)
        let char_scale = if row_count >= 5 {
            z_to_scale_idx(sz).saturating_sub(1).min(2)
        } else {
            z_to_scale_idx(sz)
        };
        let (char_cw, char_ch) = cell_sizes[char_scale];
        let char_alpha = (112.0 + sz * 143.0).clamp(112.0, 255.0) as u8;

        let nx = -tz;
        let wave_env = 0.10 + 0.90 * s.powf(wave_power);
        let pitch_y = (0.5 - s) * 2.0 * pitch * max_pitch_px;

        for row_idx in 0..row_count {
            if col_idx >= row_lens[row_idx] {
                continue;
            }
            let ch = char_grid[row_idx][col_idx];
            if ch == ' ' {
                continue;
            }

            let row_offset = (row_idx as f32) - center_row;
            // For 5-line predators, keep the caudal tail in-phase while dorsal/pectoral fins lag smoothly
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
