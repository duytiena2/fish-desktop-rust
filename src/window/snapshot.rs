//! Headless BMP snapshot renderer using the production GDI `GlyphAtlasSet` and `Aquarium` engine.

use super::atlas::GlyphAtlasSet;
use super::canvas::blit_mask_premul;
use crate::aquarium::{Aquarium, DayNightMode, TankStyle, Theme, ViewportRect};

/// Render an offscreen 1280x720 BMP snapshot using the exact production GDI `GlyphAtlas` &
/// `Aquarium` simulation engine so visual quality can be inspected headlessly across modes.
pub fn render_snapshot_bmp(out_path: &str, theme: Theme, mode: &str) -> Result<(), String> {
    let w = 1280i32;
    let h = 720i32;
    let mut atlases = GlyphAtlasSet::new(96)?;
    let cell_sizes = atlases.cell_sizes();
    let vp = ViewportRect {
        left: 0.0,
        top: 0.0,
        right: w as f32,
        bottom: h as f32,
    };
    let mut aq = Aquarium::new_with_viewports(vec![vp], 20261215);
    aq.set_theme(theme);
    aq.set_mid_cell_width(atlases.mid_cell_width());
    aq.spawn_shiny_fish();

    match mode {
        "zen" => {
            aq.set_day_night_mode(DayNightMode::AlwaysDay);
            aq.set_tank_style(TankStyle::ZenMinimal);
        }
        "night" => {
            aq.set_day_night_mode(DayNightMode::AlwaysNight);
        }
        "celebrate" | "ok" => {
            aq.set_day_night_mode(DayNightMode::AlwaysDay);
            aq.push_alert("ok: cargo build done (30 tests passed)");
        }
        "error" | "err" => {
            aq.set_day_night_mode(DayNightMode::AlwaysDay);
            aq.push_alert("err: clippy check failed");
        }
        _ => {
            aq.set_day_night_mode(DayNightMode::AlwaysDay);
        }
    }

    aq.drop_food_at(560.0, 260.0, 5);
    aq.drop_food_at(780.0, 320.0, 4);

    let steps = match mode {
        "celebrate" | "ok" | "error" | "err" => 340,
        "night" => 520,
        _ => 220,
    };
    for _ in 0..steps {
        aq.update(1.0 / 60.0);
    }

    let mut pixels = vec![0u32; (w as usize) * (h as usize)];
    let is_night = mode == "night";
    for row in 0..h {
        let t = (row as f32) / (h as f32);
        let (r, g, b) = if is_night {
            (
                (5.0 + 4.0 * t) as u32,
                (10.0 + 10.0 * t) as u32,
                (26.0 + 18.0 * t) as u32,
            )
        } else {
            (
                (8.0 + 6.0 * t) as u32,
                (22.0 + 18.0 * t) as u32,
                (48.0 + 28.0 * t) as u32,
            )
        };
        let bg = (255u32 << 24) | (r << 16) | (g << 8) | b;
        let row_off = (row as usize) * (w as usize);
        pixels[row_off..row_off + (w as usize)].fill(bg);
    }

    aq.emit_draw_commands_for_viewport(
        vp,
        cell_sizes,
        true,
        |x, y, text, rgb, alpha, scale_idx| {
            if alpha == 0 {
                return;
            }
            let atlas = atlases.level_mut(scale_idx);
            let cw = atlas.cell_w;
            let ch = atlas.cell_h;
            let draw_shadow = scale_idx >= 2
                && text != "·"
                && text != "."
                && text != "°"
                && text != "◦"
                && text != "○";
            let (shadow_off, shadow_factor) = match scale_idx {
                0 | 1 => (1, 56u32),
                2 => (1, 130u32),
                3 => (2, 148u32),
                _ => (2, 164u32),
            };
            let shadow_alpha = ((alpha as u32 * shadow_factor) / 255) as u8;
            for (idx, glyph_ch) in text.chars().enumerate() {
                if glyph_ch == ' ' {
                    continue;
                }
                let gx = x + (idx as i32) * cw;
                let mask = atlas.glyph_mask(glyph_ch);
                if draw_shadow {
                    blit_mask_premul(
                        &mut pixels,
                        w,
                        h,
                        gx + shadow_off,
                        y + shadow_off,
                        cw,
                        ch,
                        mask,
                        (0, 0, 0),
                        shadow_alpha,
                        255,
                    );
                }
                blit_mask_premul(&mut pixels, w, h, gx, y, cw, ch, mask, rgb, alpha, 255);
            }
        },
    );

    write_bmp_24(out_path, w as u32, h as u32, &pixels)
}

fn write_bmp_24(path: &str, width: u32, height: u32, bgra: &[u32]) -> Result<(), String> {
    let row_stride = (width * 3).div_ceil(4) * 4;
    let img_size = row_stride * height;
    let file_size = 54 + img_size;
    let mut buf = Vec::with_capacity(file_size as usize);

    // BITMAPFILEHEADER (14 bytes)
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes());

    // BITMAPINFOHEADER (40 bytes)
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(width as i32).to_le_bytes());
    buf.extend_from_slice(&(height as i32).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&24u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&img_size.to_le_bytes());
    buf.extend_from_slice(&2835u32.to_le_bytes());
    buf.extend_from_slice(&2835u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    let pad = (row_stride - width * 3) as usize;
    for y in (0..height).rev() {
        let row_off = (y * width) as usize;
        for x in 0..width {
            let px = bgra[row_off + x as usize];
            let b = (px & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let r = ((px >> 16) & 0xFF) as u8;
            buf.push(b);
            buf.push(g);
            buf.push(r);
        }
        buf.extend(std::iter::repeat_n(0u8, pad));
    }

    std::fs::write(path, &buf).map_err(|e| format!("Failed to write BMP {path}: {e}"))
}
