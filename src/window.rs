//! Native Win32 layered overlay window, GDI monospace glyph renderer, and system tray controller.
//!
//! Architecture & Performance Design (<12 MB RAM, <1% CPU):
//! - Per-Monitor DPI-Aware V2 borderless layered window (`WS_EX_LAYERED | WS_EX_TRANSPARENT |
//!   WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) spanning the primary monitor work area.
//! - `GlyphAtlas`: Uses GDI `ExtTextOutW` (`Cascadia Mono` / `Consolas`, `ANTIALIASED_QUALITY`)
//!   ONCE per unique glyph into a tiny ~25 KB 8-bit alpha coverage atlas.
//! - `LayeredCanvas`: Single 32-bit premultiplied DIBSection + dirty-rect clearing & alpha-blitting
//!   + `UpdateLayeredWindowIndirect` (`prcDirty`) so DWM uploads only changed screen regions.
//! - `TrayIcon`: Native `Shell_NotifyIconW` with an embedded procedural 32x32 fish icon (zero external
//!   asset files) and context menu (Ghost Mode, Feed Fish, Spawn Fish, Switch Theme, Always On Top,
//!   Test Alert, Exit).

#![cfg(windows)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM,
    LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    ExtTextOutW, GdiFlush, GetTextFaceW, GetTextMetricsW, SelectObject, SetBkMode, SetTextColor,
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, ETO_OPTIONS, FF_MODERN,
    FIXED_PITCH, FW_SEMIBOLD, HBITMAP, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, TEXTMETRICW,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_ESCAPE,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SystemParametersInfoW, TrackPopupMenu, TranslateMessage, UpdateLayeredWindowIndirect,
    GWLP_USERDATA, GWL_EXSTYLE, HICON, HWND_BOTTOM, HWND_TOPMOST, ICONINFO, IDC_ARROW, MF_CHECKED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SM_CXSCREEN, SM_CYSCREEN,
    SPI_GETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_BOTTOMALIGN, TPM_LEFTALIGN, ULW_ALPHA,
    UPDATELAYEREDWINDOWINFO, WINDOWPOS, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DISPLAYCHANGE,
    WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_NCDESTROY, WM_NULL, WM_RBUTTONUP,
    WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

use crate::aquarium::{Aquarium, Rgb, Theme};
use crate::ipc::IpcServer;

const TIMER_FRAME_ID: usize = 1;
const HOTKEY_FEED_ID: i32 = 1;
const WM_TRAYICON: u32 = WM_APP + 1;

const IDM_TOGGLE_GHOST: usize = 1001;
const IDM_FEED_FISH: usize = 1002;
const IDM_SPAWN_FISH: usize = 1003;
const IDM_THEME_MATRIX: usize = 1010;
const IDM_THEME_AMBER: usize = 1011;
const IDM_THEME_OCEAN: usize = 1012;
const IDM_TOGGLE_TOPMOST: usize = 1020;
const IDM_TEST_ALERT: usize = 1021;
const IDM_EXIT: usize = 1099;

/// Desired frame interval in milliseconds (~30 FPS default, override via `ASCII_AQUARIUM_FPS=30..60`).
fn configured_frame_interval_ms() -> u32 {
    let fps = std::env::var("ASCII_AQUARIUM_FPS")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .map(|f| f.clamp(24, 60))
        .unwrap_or(30);
    (1000 / fps).max(16)
}

#[derive(Debug, Clone, Copy)]
struct DirtyRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl DirtyRect {
    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// GDI-backed monospace glyph coverage cache (Cascadia Mono -> Consolas).
/// Rasterizes each unique glyph once into an 8-bit alpha mask (~25 KB total).
struct GlyphAtlas {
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
    unicode_cache: Vec<(char, Vec<u8>)>,
}

impl GlyphAtlas {
    fn new(dpi: u32) -> Result<Self, String> {
        unsafe {
            let scratch_dc = CreateCompatibleDC(None);
            if scratch_dc.is_invalid() {
                return Err("CreateCompatibleDC failed for GlyphAtlas".into());
            }

            let font_height = -(((16 * dpi.max(96)) / 96) as i32).max(14);
            let font = create_best_monospace_font(scratch_dc, font_height);
            if font.is_invalid() {
                let _ = DeleteDC(scratch_dc);
                return Err("CreateFontW failed".into());
            }

            let old_font = SelectObject(scratch_dc, HGDIOBJ(font.0));
            let mut tm: TEXTMETRICW = zeroed();
            let _ = GetTextMetricsW(scratch_dc, &mut tm);
            let cell_w = tm.tmAveCharWidth.max(8);
            let cell_h = tm.tmHeight.max(14);
            let scratch_w = (cell_w * 2).max(24);
            let scratch_h = (cell_h + 4).max(24);

            let (scratch_bmp, scratch_bits) = create_top_down_dib(scratch_dc, scratch_w, scratch_h)?;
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
                unicode_cache: Vec::with_capacity(16),
            };

            // Pre-warm printable ASCII + aquatic symbols for zero-latency first frames
            for byte in 0x20u8..=0x7Eu8 {
                let _ = atlas.glyph_mask(byte as char);
            }
            for ch in ['°', 'º', '·', '•'] {
                let _ = atlas.glyph_mask(ch);
            }

            Ok(atlas)
        }
    }

    fn glyph_mask(&mut self, ch: char) -> &[u8] {
        let code = ch as u32;
        if (0x20..=0x7E).contains(&code) {
            let idx = (code - 0x20) as usize;
            if self.ascii_cache[idx].is_none() {
                self.ascii_cache[idx] = Some(self.rasterize(ch));
            }
            return self.ascii_cache[idx].as_deref().unwrap();
        }

        if let Some(pos) = self.unicode_cache.iter().position(|(c, _)| *c == ch) {
            return &self.unicode_cache[pos].1;
        }

        let mask = self.rasterize(ch);
        if self.unicode_cache.len() >= 256 {
            self.unicode_cache.remove(0);
        }
        self.unicode_cache.push((ch, mask));
        &self.unicode_cache.last().unwrap().1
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
                    // White ANTIALIASED_QUALITY glyph on black -> luminance equals coverage alpha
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
unsafe fn create_top_down_dib(
    dc: HDC,
    width: i32,
    height: i32,
) -> Result<(HBITMAP, *mut u32), String> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // negative height => top-down scanline order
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

/// Single 32-bit premultiplied DIBSection canvas with dirty-rect clearing & alpha blending.
struct LayeredCanvas {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    pub width: i32,
    pub height: i32,
    pub atlas: GlyphAtlas,
    prev_rects: Vec<DirtyRect>,
    curr_rects: Vec<DirtyRect>,
    bg_pixel: u32,
    force_full_update: bool,
}

impl LayeredCanvas {
    fn new(width: i32, height: i32, dpi: u32) -> Result<Self, String> {
        let width = width.max(320);
        let height = height.max(240);
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            if mem_dc.is_invalid() {
                return Err("CreateCompatibleDC failed for LayeredCanvas".into());
            }
            let (bitmap, bits) = create_top_down_dib(mem_dc, width, height)?;
            let old_bmp = SelectObject(mem_dc, HGDIOBJ(bitmap.0));
            let atlas = GlyphAtlas::new(dpi)?;

            let mut canvas = Self {
                mem_dc,
                bitmap,
                old_bmp,
                bits,
                width,
                height,
                atlas,
                prev_rects: Vec::with_capacity(128),
                curr_rects: Vec::with_capacity(128),
                bg_pixel: 0x0000_0000,
                force_full_update: true,
            };
            canvas.clear_all();
            Ok(canvas)
        }
    }

    /// Update invisible hit-test alpha when switching between Ghost Mode and Feeding Mode.
    ///
    /// Note: Windows `UpdateLayeredWindow` (`ULW_ALPHA`) passes mouse clicks through pixels
    /// with `alpha == 0` even when `WS_EX_TRANSPARENT` is removed. Filling `alpha = 1` (0.39%
    /// opacity, visually invisible) lets the overlay receive `WM_LBUTTONDOWN` anywhere on screen.
    fn set_ghost_mode(&mut self, ghost_mode: bool) {
        let new_bg = if ghost_mode { 0x0000_0000 } else { 0x0100_0000 };
        if self.bg_pixel != new_bg {
            self.bg_pixel = new_bg;
            self.force_full_update = true;
            self.prev_rects.clear();
            self.clear_all();
        }
    }

    fn clear_all(&mut self) {
        let len = (self.width as usize) * (self.height as usize);
        unsafe {
            let pixels = std::slice::from_raw_parts_mut(self.bits, len);
            pixels.fill(self.bg_pixel);
        }
    }

    fn render_and_present(
        &mut self,
        hwnd: HWND,
        win_origin: POINT,
        aquarium: &Aquarium,
        ghost_mode: bool,
    ) {
        let w = self.width;
        let h = self.height;
        let bg = self.bg_pixel;
        let cw = self.atlas.cell_w;
        let ch = self.atlas.cell_h;
        let len = (w as usize) * (h as usize);

        let mut union_dirty: Option<DirtyRect> = None;

        // 1. Clear only previous frame's dirty rectangles (O(dirty_pixels), not full-screen!)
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

        // 2. Blit every visible ASCII text line from the pre-baked GDI glyph atlas
        self.curr_rects.clear();
        let bits_ptr = self.bits;
        let atlas = &mut self.atlas;
        let curr_rects = &mut self.curr_rects;
        let min_alpha = if ghost_mode { 0u8 } else { 1u8 };

        aquarium.emit_draw_commands(cw as f32, ch as f32, ghost_mode, |x, y, text, rgb, alpha| {
            let char_count = text.chars().count() as i32;
            if char_count == 0 || alpha == 0 {
                return;
            }
            let rect = DirtyRect {
                left: (x - 1).clamp(0, w),
                top: (y - 1).clamp(0, h),
                right: (x + char_count * cw + 2).clamp(0, w),
                bottom: (y + ch + 2).clamp(0, h),
            };
            if rect.left >= rect.right || rect.top >= rect.bottom {
                return;
            }

            curr_rects.push(rect);
            union_dirty = Some(match union_dirty {
                Some(acc) => acc.union(rect),
                None => rect,
            });

            let pixels = unsafe { std::slice::from_raw_parts_mut(bits_ptr, len) };
            let shadow_alpha = ((alpha as u32 * 145) / 255) as u8;

            for (idx, glyph_ch) in text.chars().enumerate() {
                if glyph_ch == ' ' {
                    continue;
                }
                let gx = x + (idx as i32) * cw;
                if gx + cw + 1 <= 0 || gx >= w {
                    continue;
                }

                let mask = atlas.glyph_mask(glyph_ch);
                // 1px soft dark drop shadow for sharp legibility over light wallpapers
                blit_mask_premul(
                    pixels,
                    w,
                    h,
                    gx + 1,
                    y + 1,
                    cw,
                    ch,
                    mask,
                    (0, 0, 0),
                    shadow_alpha,
                    min_alpha,
                );
                // Crisp foreground monospace glyph
                blit_mask_premul(pixels, w, h, gx, y, cw, ch, mask, rgb, alpha, min_alpha);
            }
        });

        // 3. Present to DWM using UpdateLayeredWindowIndirect (only uploading dirty sub-rect)
        if self.force_full_update || union_dirty.is_some() {
            let src_pt = POINT { x: 0, y: 0 };
            let win_size = SIZE { cx: w, cy: h };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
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
fn blit_mask_premul(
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

/// Manages the native Windows system tray icon (`Shell_NotifyIconW`).
struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    fn new(hwnd: HWND) -> Self {
        let icon = create_procedural_fish_icon();
        let mut tray = Self {
            hwnd,
            icon,
            added: false,
        };
        tray.register(true);
        tray
    }

    fn register(&mut self, ghost_mode: bool) {
        let nid = self.build_nid(ghost_mode);
        unsafe {
            self.added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    fn update_tooltip(&self, ghost_mode: bool) {
        if !self.added {
            return;
        }
        let nid = self.build_nid(ghost_mode);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn build_nid(&self, ghost_mode: bool) -> NOTIFYICONDATAW {
        let tip = if ghost_mode {
            "ASCII Aquarium (Ghost Mode: ON)"
        } else {
            "ASCII Aquarium (Feeding Mode - Click to Feed)"
        };
        let mut tip_buf = [0u16; 128];
        for (slot, unit) in tip_buf.iter_mut().zip(tip.encode_utf16()) {
            *slot = unit;
        }
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: self.icon,
            szTip: tip_buf,
            ..unsafe { zeroed() }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let nid = NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: 1,
                    ..zeroed()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            if !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

/// Build a crisp 32x32 RGBA pixel-art cyan fish tray icon via DIBSection + proper 1bpp AND mask.
fn create_procedural_fish_icon() -> HICON {
    // 16x16 pattern scaled 2x -> 32x32 so tray icon stays crisp on high-DPI Windows displays
    const PATTERN: [&str; 16] = [
        "................",
        "................",
        "......~~~~......",
        ".....~~~~~~.....",
        ".~....####......",
        ".~~..#######....",
        ".~~~#########...",
        "..##########o#..",
        "..############..",
        ".~~~#########...",
        ".~~..#######....",
        ".~....####......",
        ".....~~~~~~.....",
        "......~~~~......",
        "................",
        "................",
    ];

    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return HICON::default();
        }
        let Ok((color_bmp, bits)) = create_top_down_dib(dc, 32, 32) else {
            let _ = DeleteDC(dc);
            return HICON::default();
        };

        let pixels = std::slice::from_raw_parts_mut(bits, 32 * 32);
        let mut mask_bits = [0xFFu8; 32 * 4]; // 32x32 1bpp: 1 = transparent, 0 = opaque

        for (py, row) in PATTERN.iter().enumerate() {
            for (px, ch) in row.chars().enumerate() {
                let color = match ch {
                    '#' => 0xFF00_E5FF, // bright ocean cyan
                    '~' => 0xFF1D_E9B6, // aqua-emerald fins
                    'o' => 0xFF0A_192F, // dark pupil
                    _ => 0x0000_0000,   // transparent
                };
                let opaque = color != 0;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let y = py * 2 + dy;
                        let x = px * 2 + dx;
                        pixels[y * 32 + x] = color;
                        if opaque {
                            let byte_idx = y * 4 + (x / 8);
                            let bit_mask = 0x80u8 >> (x % 8);
                            mask_bits[byte_idx] &= !bit_mask;
                        }
                    }
                }
            }
        }

        let mask_bmp = CreateBitmap(32, 32, 1, 1, Some(mask_bits.as_ptr() as *const c_void));
        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&icon_info).unwrap_or_default();
        let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
        let _ = DeleteDC(dc);
        icon
    }
}

/// Owns all live application state stored in `GWLP_USERDATA`.
struct AppState {
    hwnd: HWND,
    work_origin: POINT,
    aquarium: Aquarium,
    canvas: LayeredCanvas,
    ipc: IpcServer,
    tray: TrayIcon,
    ghost_mode: bool,
    always_on_top: bool,
    last_tick: Instant,
    taskbar_created_msg: u32,
}

impl AppState {
    fn set_ghost_mode(&mut self, enabled: bool) {
        if self.ghost_mode == enabled {
            return;
        }
        self.ghost_mode = enabled;
        unsafe {
            let mut ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            if enabled {
                ex |= WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0;
            } else {
                ex &= !(WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0);
            }
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex as isize);
            let _ = SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
            );
            if !enabled {
                // Allow ESC key to exit Feeding Mode smoothly
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        self.canvas.set_ghost_mode(enabled);
        self.tray.update_tooltip(enabled);
        self.render_now();
    }

    fn set_always_on_top(&mut self, topmost: bool) {
        self.always_on_top = topmost;
        let insert_after = if topmost { HWND_TOPMOST } else { HWND_BOTTOM };
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(insert_after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn show_tray_menu(&self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let ghost_flags = if self.ghost_mode {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let topmost_flags = if self.always_on_top {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };

            let _ = AppendMenuW(
                menu,
                ghost_flags,
                IDM_TOGGLE_GHOST,
                w!("Toggle Click-Through (Ghost Mode)"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_FEED_FISH,
                w!("Feed Fish\tCtrl+Alt+F"),
            );
            let _ = AppendMenuW(menu, MF_STRING, IDM_SPAWN_FISH, w!("Spawn Fish"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

            // Cascading theme submenu
            if let Ok(theme_menu) = CreatePopupMenu() {
                let cur = self.aquarium.theme();
                let flag = |t: Theme| {
                    if cur == t {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING | MF_UNCHECKED
                    }
                };
                let _ = AppendMenuW(
                    theme_menu,
                    flag(Theme::MatrixGreen),
                    IDM_THEME_MATRIX,
                    w!("Matrix Green"),
                );
                let _ = AppendMenuW(
                    theme_menu,
                    flag(Theme::AmberTerminal),
                    IDM_THEME_AMBER,
                    w!("Amber Terminal"),
                );
                let _ = AppendMenuW(
                    theme_menu,
                    flag(Theme::OceanCyan),
                    IDM_THEME_OCEAN,
                    w!("Ocean Cyan"),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_POPUP,
                    theme_menu.0 as usize,
                    w!("Switch Theme"),
                );
            }

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, topmost_flags, IDM_TOGGLE_TOPMOST, w!("Always On Top"));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_TEST_ALERT,
                w!("Test Whale Banner Alert"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, w!("Exit"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                Some(0),
                self.hwnd,
                None,
            );
            // Required Win32 idiom so clicking outside cleanly dismisses the tray popup menu
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }
    }

    fn handle_command(&mut self, cmd_id: usize) {
        match cmd_id {
            IDM_TOGGLE_GHOST => self.set_ghost_mode(!self.ghost_mode),
            IDM_FEED_FISH => self.aquarium.drop_food_from_top(),
            IDM_SPAWN_FISH => self.aquarium.spawn_random_fish(),
            IDM_THEME_MATRIX => {
                self.aquarium.set_theme(Theme::MatrixGreen);
                self.canvas.force_full_update = true;
            }
            IDM_THEME_AMBER => {
                self.aquarium.set_theme(Theme::AmberTerminal);
                self.canvas.force_full_update = true;
            }
            IDM_THEME_OCEAN => {
                self.aquarium.set_theme(Theme::OceanCyan);
                self.canvas.force_full_update = true;
            }
            IDM_TOGGLE_TOPMOST => self.set_always_on_top(!self.always_on_top),
            IDM_TEST_ALERT => self.aquarium.push_alert("cargo build done"),
            IDM_EXIT => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
            _ => {}
        }
    }

    fn handle_display_change(&mut self) {
        let work = query_primary_work_area();
        let w = (work.right - work.left).max(320);
        let h = (work.bottom - work.top).max(240);
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };

        if let Ok(mut new_canvas) = LayeredCanvas::new(w, h, dpi) {
            new_canvas.set_ghost_mode(self.ghost_mode);
            self.canvas = new_canvas;
            self.work_origin = POINT {
                x: work.left,
                y: work.top,
            };
            self.aquarium.resize(w as f32, h as f32);
            let insert_after = if self.always_on_top {
                HWND_TOPMOST
            } else {
                HWND_BOTTOM
            };
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(insert_after),
                    work.left,
                    work.top,
                    w,
                    h,
                    SWP_NOACTIVATE,
                );
            }
            self.render_now();
        }
    }

    fn on_tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;

        // Drain any incoming Named Pipe / UDP alert messages
        self.ipc.drain_alerts(|msg| self.aquarium.push_alert(msg));

        self.aquarium.update(dt);
        self.render_now();
    }

    fn render_now(&mut self) {
        self.canvas
            .render_and_present(self.hwnd, self.work_origin, &self.aquarium, self.ghost_mode);
    }
}

fn query_primary_work_area() -> RECT {
    unsafe {
        let mut rect = RECT::default();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && rect.right > rect.left
            && rect.bottom > rect.top
        {
            return rect;
        }
        RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN).max(800),
            bottom: GetSystemMetrics(SM_CYSCREEN).max(600),
        }
    }
}

/// Entry point for the Win32 overlay window & event loop.
pub fn run_overlay(initial_theme: Theme, initial_alert: Option<String>) -> Result<(), String> {
    unsafe {
        // Prevent duplicate overlay instances competing for the same Named Pipe & tray slot
        let mutex_handle: HANDLE =
            CreateMutexW(None, false, w!("Local\\AsciiAquariumDesktopOverlayMutex"))
                .unwrap_or_default();
        if !mutex_handle.is_invalid() && GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex_handle);
            return Ok(());
        }

        // Enable Per-Monitor DPI Awareness V2 for native 1:1 razor-sharp monospace pixels
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinstance: HINSTANCE = GetModuleHandleW(None)
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?
            .into();

        let class_name = w!("AsciiAquariumLayeredOverlay");
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            hCursor: cursor,
            lpszClassName: class_name,
            ..zeroed()
        };
        if RegisterClassExW(&wc) == 0 {
            if !mutex_handle.is_invalid() {
                let _ = CloseHandle(mutex_handle);
            }
            return Err("RegisterClassExW failed".into());
        }

        let work = query_primary_work_area();
        let width = (work.right - work.left).max(320);
        let height = (work.bottom - work.top).max(240);

        let ex_style = WS_EX_LAYERED
            | WS_EX_TRANSPARENT
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | WS_EX_TOPMOST;

        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            w!("ASCII Aquarium"),
            WS_POPUP | WS_VISIBLE,
            work.left,
            work.top,
            width,
            height,
            None,
            None,
            Some(hinstance),
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        let dpi = GetDpiForWindow(hwnd);
        let canvas = LayeredCanvas::new(width, height, dpi)?;

        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xCAFE_BABE_1234_5678);
        let mut aquarium = Aquarium::new(width as f32, height as f32, seed);
        aquarium.set_theme(initial_theme);
        if let Some(msg) = initial_alert {
            aquarium.push_alert(msg);
        }

        let ipc = IpcServer::start();
        let tray = TrayIcon::new(hwnd);
        let taskbar_created_msg = RegisterWindowMessageW(w!("TaskbarCreated"));

        let mut state = Box::new(AppState {
            hwnd,
            work_origin: POINT {
                x: work.left,
                y: work.top,
            },
            aquarium,
            canvas,
            ipc,
            tray,
            ghost_mode: true,
            always_on_top: true,
            last_tick: Instant::now(),
            taskbar_created_msg,
        });

        // Perform initial full layered draw before entering the timer loop
        state.render_now();

        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        // Global shortcut Ctrl+Alt+F feeds fish at cursor even while Ghost Mode is active
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_FEED_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'F' as u32,
        );

        let interval_ms = configured_frame_interval_ms();
        let _ = SetTimer(Some(hwnd), TIMER_FRAME_ID, interval_ms, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !mutex_handle.is_invalid() {
            let _ = CloseHandle(mutex_handle);
        }
        Ok(())
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    if msg == state.taskbar_created_msg && state.taskbar_created_msg != 0 {
        // Explorer restarted: seamlessly restore the system tray icon
        state.tray.register(state.ghost_mode);
        return LRESULT(0);
    }

    match msg {
        WM_TIMER if wparam.0 == TIMER_FRAME_ID => {
            state.on_tick();
            LRESULT(0)
        }
        WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_RBUTTONUP | WM_CONTEXTMENU => state.show_tray_menu(),
                WM_LBUTTONDBLCLK => state.set_ghost_mode(!state.ghost_mode),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd_id = wparam.0 & 0xFFFF;
            state.handle_command(cmd_id);
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_FEED_ID => {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                let local_x = (pt.x - state.work_origin.x) as f32;
                let local_y = (pt.y - state.work_origin.y) as f32;
                state.aquarium.drop_food_at(local_x, local_y, 4);
            } else {
                state.aquarium.drop_food_from_top();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !state.ghost_mode {
                let x = (lparam.0 as i16) as f32;
                let y = ((lparam.0 >> 16) as i16) as f32;
                state.aquarium.drop_food_at(x, y, 3);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if !state.ghost_mode {
                // Quick-exit Feeding Mode back to Ghost Mode on right-click
                state.set_ghost_mode(true);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if !state.ghost_mode && wparam.0 as u16 == VK_ESCAPE.0 {
                state.set_ghost_mode(true);
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            state.handle_display_change();
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGING => {
            if !state.always_on_top && lparam.0 != 0 {
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_BOTTOM;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            let _ = KillTimer(Some(hwnd), TIMER_FRAME_ID);
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_FEED_ID);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
