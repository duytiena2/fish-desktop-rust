//! GDI-backed monospace glyph coverage cache (Cascadia Mono -> Consolas) across 5 perspective scales.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, ExtTextOutW,
    GdiFlush, GetTextFaceW, GetTextMetricsW, SelectObject, SetBkMode, SetTextColor,
    ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DIB_RGB_COLORS, ETO_OPTIONS, FF_MODERN, FIXED_PITCH, FW_SEMIBOLD, HBITMAP,
    HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, TEXTMETRICW, TRANSPARENT,
};

/// Single font-size 8-bit alpha coverage atlas (~25 KB).
pub(super) struct GlyphAtlas {
    scratch_dc: HDC,
    scratch_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    font: HFONT,
    old_font: HGDIOBJ,
    scratch_bits: *mut u32,
    scratch_w: i32,
    scratch_h: i32,
    pub cell_w: i32,
    pub cell_h: i32,
    ascii_cache: Vec<Option<Vec<u8>>>,
    unicode_cache: HashMap<char, Vec<u8>>,
}

impl GlyphAtlas {
    fn new_with_size(dpi: u32, base_px: u32) -> Result<Self, String> {
        unsafe {
            let scratch_dc = CreateCompatibleDC(None);
            if scratch_dc.is_invalid() {
                return Err("CreateCompatibleDC failed for GlyphAtlas".into());
            }

            let min_h = (base_px as i32).max(10);
            let font_height = -(((base_px * dpi.max(96)) / 96) as i32).max(min_h);
            let font = create_best_monospace_font(scratch_dc, font_height);
            if font.is_invalid() {
                let _ = DeleteDC(scratch_dc);
                return Err("CreateFontW failed".into());
            }

            let old_font = SelectObject(scratch_dc, HGDIOBJ(font.0));
            let mut tm: TEXTMETRICW = zeroed();
            let _ = GetTextMetricsW(scratch_dc, &mut tm);
            let cell_w = tm.tmAveCharWidth.max(6);
            let cell_h = tm.tmHeight.max(10);
            let scratch_w = (cell_w * 2).max(24);
            let scratch_h = (cell_h + 4).max(24);

            let (scratch_bmp, scratch_bits) =
                create_top_down_dib(scratch_dc, scratch_w, scratch_h)?;
            let old_bmp = SelectObject(scratch_dc, HGDIOBJ(scratch_bmp.0));

            SetBkMode(scratch_dc, TRANSPARENT);
            SetTextColor(scratch_dc, COLORREF(0x00FF_FFFF));

            let mut atlas = Self {
                scratch_dc,
                scratch_bmp,
                old_bmp,
                font,
                old_font,
                scratch_bits,
                scratch_w,
                scratch_h,
                cell_w,
                cell_h,
                ascii_cache: vec![None; 96],
                unicode_cache: HashMap::with_capacity(64),
            };

            // Pre-warm printable ASCII + all aquatic/shark/jellyfish Unicode symbols
            for byte in 0x20u8..=0x7Eu8 {
                let _ = atlas.glyph_mask(byte as char);
            }
            for ch in [
                '°', 'º', '·', '•', '◦', '○', '◉', '✦', '╭', '╮', '╰', '╯', '─', '═', '╠', '╣',
                '├', '┤', '╱', '╲', '◢', '◣', '◤', '◥', '◀', '▶', '◁', '▷', '◂', '▸', '≈', '«',
                '»', '‹', '›', '▁', '▔',
            ] {
                let _ = atlas.glyph_mask(ch);
            }

            Ok(atlas)
        }
    }

    pub fn glyph_mask(&mut self, ch: char) -> &[u8] {
        let code = ch as u32;
        if (0x20..=0x7E).contains(&code) {
            let idx = (code - 0x20) as usize;
            if self.ascii_cache[idx].is_none() {
                self.ascii_cache[idx] = Some(self.rasterize(ch));
            }
            return self.ascii_cache[idx].as_deref().unwrap();
        }

        if !self.unicode_cache.contains_key(&ch) {
            if self.unicode_cache.len() >= 512 {
                self.unicode_cache.clear();
            }
            let mask = self.rasterize(ch);
            self.unicode_cache.insert(ch, mask);
        }
        self.unicode_cache.get(&ch).unwrap()
    }

    fn rasterize(&self, ch: char) -> Vec<u8> {
        let cw = self.cell_w as usize;
        let ch_px = self.cell_h as usize;
        let sw = self.scratch_w as usize;
        let sh = self.scratch_h as usize;

        unsafe {
            let scratch_slice = std::slice::from_raw_parts_mut(self.scratch_bits, sw * sh);
            scratch_slice.fill(0);

            let mut utf16 = [0u16; 3];
            let encoded = ch.encode_utf16(&mut utf16);
            let encoded_len = encoded.len() as u32;
            let _ = ExtTextOutW(
                self.scratch_dc,
                0,
                0,
                ETO_OPTIONS(0),
                None,
                PCWSTR(utf16.as_ptr()),
                encoded_len,
                None,
            );
            let _ = GdiFlush();

            let mut mask = vec![0u8; cw * ch_px];
            for row in 0..ch_px {
                let src_row = row * sw;
                let dst_row = row * cw;
                for col in 0..cw {
                    let px = scratch_slice[src_row + col];
                    let cov = ((px >> 8) & 0xFF) as u8;
                    mask[dst_row + col] = cov;
                }
            }
            mask
        }
    }
}

impl Drop for GlyphAtlas {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.scratch_dc, self.old_bmp);
            let _ = SelectObject(self.scratch_dc, self.old_font);
            let _ = DeleteObject(HGDIOBJ(self.scratch_bmp.0));
            let _ = DeleteObject(HGDIOBJ(self.font.0));
            let _ = DeleteDC(self.scratch_dc);
        }
    }
}

/// Five smooth perspective font scales (~140 KB total):
/// `0` = 10px (deepest far) -> `1` = 13px -> `2` = 16px (mid) -> `3` = 19px -> `4` = 23px (closest near).
pub(super) struct GlyphAtlasSet {
    pub dpi: u32,
    levels: [GlyphAtlas; 5],
}

impl GlyphAtlasSet {
    pub fn new(dpi: u32) -> Result<Self, String> {
        let dpi = dpi.max(96);
        Ok(Self {
            dpi,
            levels: [
                GlyphAtlas::new_with_size(dpi, 10)?,
                GlyphAtlas::new_with_size(dpi, 13)?,
                GlyphAtlas::new_with_size(dpi, 16)?,
                GlyphAtlas::new_with_size(dpi, 19)?,
                GlyphAtlas::new_with_size(dpi, 23)?,
            ],
        })
    }

    #[inline]
    pub fn cell_sizes(&self) -> [(f32, f32); 5] {
        [
            (self.levels[0].cell_w as f32, self.levels[0].cell_h as f32),
            (self.levels[1].cell_w as f32, self.levels[1].cell_h as f32),
            (self.levels[2].cell_w as f32, self.levels[2].cell_h as f32),
            (self.levels[3].cell_w as f32, self.levels[3].cell_h as f32),
            (self.levels[4].cell_w as f32, self.levels[4].cell_h as f32),
        ]
    }

    #[inline]
    pub fn mid_cell_width(&self) -> f32 {
        self.levels[2].cell_w as f32
    }

    #[inline]
    pub fn level_mut(&mut self, scale_idx: usize) -> &mut GlyphAtlas {
        &mut self.levels[scale_idx.min(4)]
    }
}

/// Try `Cascadia Mono` first, gracefully falling back to `Consolas`.
unsafe fn create_best_monospace_font(dc: HDC, height: i32) -> HFONT {
    let make_font = |name: PCWSTR| {
        CreateFontW(
            height,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            (FIXED_PITCH.0 | FF_MODERN.0) as u32,
            name,
        )
    };

    let cascadia = make_font(w!("Cascadia Mono"));
    if !cascadia.is_invalid() {
        let prev = SelectObject(dc, HGDIOBJ(cascadia.0));
        let mut face = [0u16; 64];
        let len = GetTextFaceW(dc, Some(&mut face)) as usize;
        let _ = SelectObject(dc, prev);
        let resolved = String::from_utf16_lossy(&face[..len.min(face.len())]);
        if resolved.to_ascii_lowercase().contains("cascadia") {
            return cascadia;
        }
        let _ = DeleteObject(HGDIOBJ(cascadia.0));
    }

    make_font(w!("Consolas"))
}

/// Allocate a 32-bit top-down BGRA DIBSection mapped directly into process memory.
pub(super) unsafe fn create_top_down_dib(
    dc: HDC,
    width: i32,
    height: i32,
) -> Result<(HBITMAP, *mut u32), String> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..zeroed()
        },
        ..zeroed()
    };

    let mut bits: *mut c_void = null_mut();
    let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        .map_err(|e| format!("CreateDIBSection failed: {e}"))?;
    if bits.is_null() {
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        return Err("CreateDIBSection returned null pixel buffer".into());
    }
    Ok((bmp, bits as *mut u32))
}
