//! 32-bit premultiplied DIBSection layered canvas with coalesced dirty-rect clearing,
//! hardware opacity compositing, and fast SrcOver glyph alpha-blitting.

use std::mem::size_of;
use std::ptr::null;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BLENDFUNCTION, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    UpdateLayeredWindowIndirect, ULW_ALPHA, UPDATELAYEREDWINDOWINFO,
};

use super::atlas::{create_top_down_dib, GlyphAtlasSet};
use crate::aquarium::{Aquarium, Rgb, ViewportRect};

#[derive(Debug, Clone, Copy)]
struct DirtyRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl DirtyRect {
    #[inline]
    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    #[inline]
    fn area(self) -> i64 {
        (self.right - self.left).max(0) as i64 * (self.bottom - self.top).max(0) as i64
    }

    #[inline]
    fn near_or_overlaps(self, other: Self, pad: i32) -> bool {
        self.left <= other.right + pad
            && self.right + pad >= other.left
            && self.top <= other.bottom + pad
            && self.bottom + pad >= other.top
    }
}

/// Push a dirty rect while coalescing adjacent glyphs from the same entity (e.g. a 120-glyph shark
/// collapses into 1-3 tight boxes instead of 120 overlapping rects cleared redundantly next frame).
#[inline]
fn push_coalesced_rect(rects: &mut Vec<DirtyRect>, rect: DirtyRect) {
    let check_start = rects.len().saturating_sub(4);
    for slot in &mut rects[check_start..] {
        if slot.near_or_overlaps(rect, 24) {
            let merged = slot.union(rect);
            let combined_area = slot.area() + rect.area();
            if merged.area() <= combined_area * 2 + 512 {
                *slot = merged;
                return;
            }
        }
    }
    rects.push(rect);
}

/// Single 32-bit premultiplied DIBSection canvas with coalesced dirty-rect clearing & alpha blending.
pub(super) struct LayeredCanvas {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    pub width: i32,
    pub height: i32,
    prev_rects: Vec<DirtyRect>,
    curr_rects: Vec<DirtyRect>,
    bg_pixel: u32,
    pub force_full_update: bool,
}

impl LayeredCanvas {
    pub fn new(width: i32, height: i32, ghost_mode: bool) -> Result<Self, String> {
        let width = width.max(320);
        let height = height.max(240);
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            if mem_dc.is_invalid() {
                return Err("CreateCompatibleDC failed for LayeredCanvas".into());
            }
            let (bitmap, bits) = create_top_down_dib(mem_dc, width, height)?;
            let old_bmp = SelectObject(mem_dc, HGDIOBJ(bitmap.0));

            let mut canvas = Self {
                mem_dc,
                bitmap,
                old_bmp,
                bits,
                width,
                height,
                prev_rects: Vec::with_capacity(192),
                curr_rects: Vec::with_capacity(192),
                bg_pixel: if ghost_mode { 0x0000_0000 } else { 0x0100_0000 },
                force_full_update: true,
            };
            canvas.clear_all();
            Ok(canvas)
        }
    }

    /// Update invisible hit-test alpha when switching between Ghost Mode and Feeding Mode.
    pub fn set_ghost_mode(&mut self, ghost_mode: bool) {
        let new_bg = if ghost_mode { 0x0000_0000 } else { 0x0100_0000 };
        if self.bg_pixel != new_bg {
            self.bg_pixel = new_bg;
            self.force_full_update = true;
            self.prev_rects.clear();
            self.clear_all();
        }
    }

    pub fn clear_all(&mut self) {
        let len = (self.width as usize) * (self.height as usize);
        unsafe {
            let pixels = std::slice::from_raw_parts_mut(self.bits, len);
            pixels.fill(self.bg_pixel);
        }
    }

    /// Clear canvas to fully transparent and push one clean blank frame (used by Pause & Hide).
    pub fn present_blank(&mut self, hwnd: HWND, work: RECT) {
        let len = (self.width as usize) * (self.height as usize);
        unsafe {
            let pixels = std::slice::from_raw_parts_mut(self.bits, len);
            pixels.fill(0x0000_0000);
        }
        self.prev_rects.clear();
        self.curr_rects.clear();
        self.force_full_update = true;

        let win_origin = POINT {
            x: work.left,
            y: work.top,
        };
        let src_pt = POINT { x: 0, y: 0 };
        let win_size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC::default(),
            pptDst: &win_origin,
            psize: &win_size,
            hdcSrc: self.mem_dc,
            pptSrc: &src_pt,
            crKey: COLORREF(0),
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: null(),
        };
        unsafe {
            let _ = UpdateLayeredWindowIndirect(hwnd, &info);
        }
    }

    pub fn render_and_present(
        &mut self,
        hwnd: HWND,
        work: RECT,
        aquarium: &Aquarium,
        atlases: &mut GlyphAtlasSet,
        ghost_mode: bool,
        opacity_pct: u8,
    ) {
        let win_origin = POINT {
            x: work.left,
            y: work.top,
        };
        let viewport = ViewportRect {
            left: work.left as f32,
            top: work.top as f32,
            right: work.right as f32,
            bottom: work.bottom as f32,
        };
        let w = self.width;
        let h = self.height;
        let bg = self.bg_pixel;
        let cell_sizes = atlases.cell_sizes();
        let len = (w as usize) * (h as usize);

        let mut union_dirty: Option<DirtyRect> = None;

        // 1. Clear only previous frame's coalesced dirty rectangles
        unsafe {
            let pixels = std::slice::from_raw_parts_mut(self.bits, len);
            if self.force_full_update {
                pixels.fill(bg);
            } else {
                for r in &self.prev_rects {
                    let x0 = r.left.clamp(0, w) as usize;
                    let x1 = r.right.clamp(0, w) as usize;
                    let y0 = r.top.clamp(0, h) as usize;
                    let y1 = r.bottom.clamp(0, h) as usize;
                    if x0 < x1 && y0 < y1 {
                        for row in y0..y1 {
                            let start = row * (w as usize) + x0;
                            let end = row * (w as usize) + x1;
                            pixels[start..end].fill(bg);
                        }
                        union_dirty = Some(match union_dirty {
                            Some(acc) => acc.union(*r),
                            None => *r,
                        });
                    }
                }
            }
        }

        // 2. Blit every visible glyph across all 5 perspective depth scales
        self.curr_rects.clear();
        let bits_ptr = self.bits;
        let curr_rects = &mut self.curr_rects;
        let min_alpha = if ghost_mode { 0u8 } else { 1u8 };

        aquarium.emit_draw_commands_for_viewport(
            viewport,
            cell_sizes,
            ghost_mode,
            |x, y, text, rgb, alpha, scale_idx| {
                let char_count = text.chars().count() as i32;
                if char_count == 0 || alpha == 0 {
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
                let (shadow_off, shadow_factor) = if scale_idx >= 4 {
                    (2, 164u32)
                } else if scale_idx == 3 {
                    (2, 148u32)
                } else {
                    (1, 130u32)
                };
                let pad_shadow = if draw_shadow { shadow_off } else { 0 };
                let rect = DirtyRect {
                    left: (x - 1).clamp(0, w),
                    top: (y - 1).clamp(0, h),
                    right: (x + char_count * cw + pad_shadow + 2).clamp(0, w),
                    bottom: (y + ch + pad_shadow + 2).clamp(0, h),
                };
                if rect.left >= rect.right || rect.top >= rect.bottom {
                    return;
                }

                push_coalesced_rect(curr_rects, rect);
                union_dirty = Some(match union_dirty {
                    Some(acc) => acc.union(rect),
                    None => rect,
                });

                let pixels = unsafe { std::slice::from_raw_parts_mut(bits_ptr, len) };
                let shadow_alpha = ((alpha as u32 * shadow_factor) / 255) as u8;

                for (idx, glyph_ch) in text.chars().enumerate() {
                    if glyph_ch == ' ' {
                        continue;
                    }
                    let gx = x + (idx as i32) * cw;
                    if gx + cw + pad_shadow <= 0 || gx >= w {
                        continue;
                    }

                    let mask = atlas.glyph_mask(glyph_ch);
                    if draw_shadow {
                        blit_mask_premul(
                            pixels,
                            w,
                            h,
                            gx + shadow_off,
                            y + shadow_off,
                            cw,
                            ch,
                            mask,
                            (0, 0, 0),
                            shadow_alpha,
                            min_alpha,
                        );
                    }
                    blit_mask_premul(pixels, w, h, gx, y, cw, ch, mask, rgb, alpha, min_alpha);
                }
            },
        );

        // 3. Present to DWM with zero-CPU-cost hardware opacity via SourceConstantAlpha
        if self.force_full_update || union_dirty.is_some() {
            let src_pt = POINT { x: 0, y: 0 };
            let win_size = SIZE { cx: w, cy: h };
            let const_alpha = ((opacity_pct.clamp(25, 100) as u32 * 255) / 100) as u8;
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: const_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let dirty_win_rect = union_dirty.map(|r| RECT {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            });

            let info = UPDATELAYEREDWINDOWINFO {
                cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                hdcDst: HDC::default(),
                pptDst: &win_origin,
                psize: &win_size,
                hdcSrc: self.mem_dc,
                pptSrc: &src_pt,
                crKey: COLORREF(0),
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: if self.force_full_update {
                    null()
                } else {
                    match &dirty_win_rect {
                        Some(r) => r as *const RECT,
                        None => null(),
                    }
                },
            };

            unsafe {
                let _ = UpdateLayeredWindowIndirect(hwnd, &info);
            }
            self.force_full_update = false;
        }

        std::mem::swap(&mut self.prev_rects, &mut self.curr_rects);
        self.curr_rects.clear();
    }
}

impl Drop for LayeredCanvas {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old_bmp);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

/// Exact fast `x / 255` rounded to nearest integer for `0 <= x <= 65025`.
#[inline(always)]
fn div255_round(x: u32) -> u32 {
    let t = x + 128;
    (t + (t >> 8)) >> 8
}

/// Premultiplied SrcOver alpha-blitting of a single 8-bit glyph coverage mask into the DIB.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn blit_mask_premul(
    pixels: &mut [u32],
    fb_w: i32,
    fb_h: i32,
    dst_x: i32,
    dst_y: i32,
    glyph_w: i32,
    glyph_h: i32,
    mask: &[u8],
    rgb: Rgb,
    line_alpha: u8,
    min_alpha: u8,
) {
    let start_row = (-dst_y).max(0);
    let end_row = (fb_h - dst_y).min(glyph_h);
    let start_col = (-dst_x).max(0);
    let end_col = (fb_w - dst_x).min(glyph_w);
    if start_row >= end_row || start_col >= end_col {
        return;
    }

    let r_u32 = rgb.0 as u32;
    let g_u32 = rgb.1 as u32;
    let b_u32 = rgb.2 as u32;
    let la = line_alpha as u32;
    let gw = glyph_w as usize;
    let fbw = fb_w as usize;
    let min_a = min_alpha as u32;

    for row in start_row..end_row {
        let fb_row_offset = ((dst_y + row) as usize) * fbw;
        let mask_row_offset = (row as usize) * gw;

        for col in start_col..end_col {
            let cov = mask[mask_row_offset + (col as usize)] as u32;
            if cov == 0 {
                continue;
            }

            let sa = div255_round(cov * la);
            if sa == 0 {
                continue;
            }

            let sr = div255_round(r_u32 * sa);
            let sg = div255_round(g_u32 * sa);
            let sb = div255_round(b_u32 * sa);

            let idx = fb_row_offset + ((dst_x + col) as usize);
            let dst = pixels[idx];
            let da = (dst >> 24) & 0xFF;

            if da <= 1 {
                let oa = sa.max(min_a);
                pixels[idx] = (oa << 24) | (sr << 16) | (sg << 8) | sb;
            } else {
                let inv_a = 255 - sa;
                let dr = (dst >> 16) & 0xFF;
                let dg = (dst >> 8) & 0xFF;
                let db = dst & 0xFF;

                let oa = (sa + div255_round(da * inv_a)).min(255).max(min_a);
                let or = (sr + div255_round(dr * inv_a)).min(oa);
                let og = (sg + div255_round(dg * inv_a)).min(oa);
                let ob = (sb + div255_round(db * inv_a)).min(oa);

                pixels[idx] = (oa << 24) | (or << 16) | (og << 8) | ob;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_rect_coalescing_merges_adjacent_glyphs_but_keeps_distant_separate() {
        let mut rects = Vec::new();
        // Simulate 10 adjacent characters of a swimming fish
        for i in 0..10 {
            push_coalesced_rect(
                &mut rects,
                DirtyRect {
                    left: 100 + i * 10,
                    top: 200,
                    right: 112 + i * 10,
                    bottom: 220,
                },
            );
        }
        assert_eq!(
            rects.len(),
            1,
            "Adjacent glyphs of one fish should coalesce into a single dirty rect"
        );
        // Distant glyph on the far side of the screen stays separate
        push_coalesced_rect(
            &mut rects,
            DirtyRect {
                left: 1400,
                top: 800,
                right: 1412,
                bottom: 820,
            },
        );
        assert_eq!(rects.len(), 2);
    }
}
