//! Native Win32 layered overlay window, GDI monospace glyph renderer, and system tray controller.
//!
//! Architecture & Performance Design (<12 MB RAM, <1% CPU):
//! - Multi-Monitor Desktop-level Z-order: Owned by `Progman` and pinned to `HWND_BOTTOM`
//!   (never `WS_EX_TOPMOST`), spanning all connected monitors by default (or a chosen single
//!   monitor via tray menu), staying behind all open application windows and surviving `Win + D`.
//! - Shared `GlyphAtlas`: Uses GDI `ExtTextOutW` (`Cascadia Mono` / `Consolas`, `ANTIALIASED_QUALITY`)
//!   ONCE per unique glyph into a single ~25 KB 8-bit alpha coverage atlas shared across monitors.
//! - Per-Monitor `LayeredCanvas`: 32-bit premultiplied DIBSection + dirty-rect clearing &
//!   alpha-blitting + `UpdateLayeredWindowIndirect` (`prcDirty`) so DWM uploads only changed regions.
//! - `TrayIcon`: Native `Shell_NotifyIconW` with an embedded procedural 32x32 fish icon (zero external
//!   asset files) and context menu (Ghost Mode, Feed Fish, Spawn Fish, Switch Theme, Display,
//!   Test Alert, Exit).

#![cfg(windows)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM,
    LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    EnumDisplayMonitors, ExtTextOutW, GdiFlush, GetMonitorInfoW, GetTextFaceW, GetTextMetricsW,
    SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, ETO_OPTIONS, FF_MODERN, FIXED_PITCH, FW_SEMIBOLD, HBITMAP, HDC, HFONT,
    HGDIOBJ, HMONITOR, MONITORINFO, OUT_DEFAULT_PRECIS, TEXTMETRICW, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowExW,
    FindWindowW, GetClassNameW, GetCursorPos, GetMessageW, GetParent, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, IsWindow, KillTimer, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SendMessageTimeoutW,
    SetForegroundWindow, SetParent, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW,
    SystemParametersInfoW, TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx,
    UpdateLayeredWindowIndirect, WindowFromPoint, GWLP_USERDATA, GWL_EXSTYLE, GWL_STYLE, HHOOK,
    HICON, HWND_BOTTOM, HWND_TOP, ICONINFO, IDC_ARROW, MA_NOACTIVATE, MF_CHECKED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MONITORINFOF_PRIMARY, MSG, MSLLHOOKSTRUCT, SMTO_NORMAL,
    SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    ULW_ALPHA, UPDATELAYEREDWINDOWINFO, WH_MOUSE_LL, WINDOWPOS, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_MOUSEACTIVATE, WM_NCDESTROY, WM_NULL, WM_RBUTTONUP, WM_TIMER, WM_WINDOWPOSCHANGING,
    WNDCLASSEXW, WS_CHILD, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_POPUP, WS_VISIBLE,
};

use crate::aquarium::{Aquarium, DayNightMode, DepthPass, Rgb, TankStyle, Theme, ViewportRect};
use crate::config::{autostart, AppConfig, PerformanceMode};
use crate::ipc::IpcServer;

const TIMER_FRAME_ID: usize = 1;
const HOTKEY_FEED_ID: i32 = 1;
const WM_TRAYICON: u32 = WM_APP + 1;
const WM_DESKTOP_CLICK_FEED: u32 = WM_APP + 2;

const IDM_TOGGLE_GHOST: usize = 1001;
const IDM_FEED_FISH: usize = 1002;
const IDM_SPAWN_FISH: usize = 1003;
const IDM_TOGGLE_CLICK_FEED: usize = 1004;
const IDM_TOGGLE_PREDATOR: usize = 1005;
const IDM_TOGGLE_CURSOR_INTERACT: usize = 1006;
const IDM_SPAWN_SHINY: usize = 1007;
const IDM_TOGGLE_AUTOSTART: usize = 1008;
const IDM_TOGGLE_BEHIND_ICONS: usize = 1009;
const IDM_THEME_MATRIX: usize = 1010;
const IDM_THEME_AMBER: usize = 1011;
const IDM_THEME_OCEAN: usize = 1012;
const IDM_DAYNIGHT_AUTO: usize = 1015;
const IDM_DAYNIGHT_DAY: usize = 1016;
const IDM_DAYNIGHT_NIGHT: usize = 1017;
const IDM_PERF_SMOOTH: usize = 1018;
const IDM_PERF_ECO: usize = 1019;
const IDM_STYLE_FULL: usize = 1025;
const IDM_STYLE_ZEN: usize = 1026;
const IDM_TEST_ALERT_OK: usize = 1021;
const IDM_TEST_ALERT_ERR: usize = 1022;
const IDM_TEST_BREAK_ALERT: usize = 1023;
const IDM_TOGGLE_POMODORO: usize = 1024;
const IDM_DISPLAY_ALL: usize = 1030;
const IDM_DISPLAY_BASE: usize = 1031;
const MAX_DISPLAY_MENU_ITEMS: usize = 8;
const IDM_EXIT: usize = 1099;

const CONTROLLER_CLASS: PCWSTR = w!("AsciiAquariumController");
const SURFACE_CLASS: PCWSTR = w!("AsciiAquariumSurface");

static MOUSE_HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static MOUSE_HOOK_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);

/// Desired frame interval in milliseconds based on performance mode & optional `ASCII_AQUARIUM_FPS`.
/// Note: 15ms aligns cleanly with Windows' default 15.625ms timer quantum (eliminating 16ms -> 31.25ms skips).
fn frame_interval_ms(perf: PerformanceMode) -> u32 {
    let fps = std::env::var("ASCII_AQUARIUM_FPS")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .map(|f| f.clamp(24, 60))
        .unwrap_or_else(|| perf.target_fps());
    if fps >= 58 {
        15
    } else {
        (1000 / fps).clamp(15, 42)
    }
}

fn current_local_hour_f32() -> f32 {
    unsafe {
        let st = GetLocalTime();
        (st.wHour as f32) + (st.wMinute as f32) / 60.0
    }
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

#[derive(Debug, Clone, Copy)]
struct MonitorInfo {
    is_primary: bool,
    work: RECT,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DisplayMode {
    AllMonitors,
    Single(usize),
}

fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::with_capacity(4);
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(monitor_enum_proc),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }

    if monitors.is_empty() {
        monitors.push(MonitorInfo {
            is_primary: true,
            work: query_primary_work_area(),
        });
    } else {
        // Put the primary monitor at index 0, followed by secondary displays left-to-right
        monitors.sort_by_key(|m| (!m.is_primary, m.work.left, m.work.top));
    }
    monitors
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..zeroed()
    };
    if GetMonitorInfoW(hmonitor, &mut mi).as_bool() {
        let work = mi.rcWork;
        if work.right > work.left && work.bottom > work.top {
            let is_primary = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;
            list.push(MonitorInfo { is_primary, work });
        }
    }
    BOOL(1)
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
            for ch in [
                '°', 'º', '·', '•', '◦', '○', '◉', '╭', '╮', '╰', '╯', '─', '═', '├', '┤', '╱',
                '╲', '◢', '◣', '◤', '◥', '◀', '▶', '◁', '▷', '◂', '▸', '≈', '«', '»', '‹', '›',
                '▁', '▔',
            ] {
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

/// Five smooth perspective font scales (~140 KB total) so fish visibly shrink as they swim away
/// into the deep background and grow as they glide toward the foreground glass:
/// `0` = 10px (deepest far) -> `1` = 13px -> `2` = 16px (mid) -> `3` = 19px -> `4` = 23px (closest near).
struct GlyphAtlasSet {
    levels: [GlyphAtlas; 5],
}

impl GlyphAtlasSet {
    fn new(dpi: u32) -> Result<Self, String> {
        Ok(Self {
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
    fn cell_sizes(&self) -> [(f32, f32); 5] {
        [
            (self.levels[0].cell_w as f32, self.levels[0].cell_h as f32),
            (self.levels[1].cell_w as f32, self.levels[1].cell_h as f32),
            (self.levels[2].cell_w as f32, self.levels[2].cell_h as f32),
            (self.levels[3].cell_w as f32, self.levels[3].cell_h as f32),
            (self.levels[4].cell_w as f32, self.levels[4].cell_h as f32),
        ]
    }

    #[inline]
    fn level_mut(&mut self, scale_idx: usize) -> &mut GlyphAtlas {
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
    prev_rects: Vec<DirtyRect>,
    curr_rects: Vec<DirtyRect>,
    bg_pixel: u32,
    force_full_update: bool,
}

impl LayeredCanvas {
    fn new(width: i32, height: i32, ghost_mode: bool) -> Result<Self, String> {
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
                prev_rects: Vec::with_capacity(512),
                curr_rects: Vec::with_capacity(512),
                bg_pixel: if ghost_mode { 0x0000_0000 } else { 0x0100_0000 },
                force_full_update: true,
            };
            canvas.clear_all();
            Ok(canvas)
        }
    }

    /// Update invisible hit-test alpha when switching between Ghost Mode and Feeding Mode.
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
        work: RECT,
        aquarium: &Aquarium,
        atlases: &mut GlyphAtlasSet,
        ghost_mode: bool,
        pass: DepthPass,
        is_child: bool,
    ) -> bool {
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

        // 2. Blit every visible glyph matching `pass` across all 5 perspective depth scales
        self.curr_rects.clear();
        let bits_ptr = self.bits;
        let curr_rects = &mut self.curr_rects;
        let min_alpha = if ghost_mode { 0u8 } else { 1u8 };

        aquarium.emit_draw_commands_for_viewport_pass(
            viewport,
            cell_sizes,
            ghost_mode,
            pass,
            |x, y, text, rgb, alpha, scale_idx| {
                let char_count = text.chars().count() as i32;
                if char_count == 0 || alpha == 0 {
                    return;
                }
                let atlas = atlases.level_mut(scale_idx);
                let cw = atlas.cell_w;
                let ch = atlas.cell_h;
                // Skip drop shadow on far background planes (scales 0..=1), ambient motes, and translucent bubbles:
                // makes bubbles airy & background depth softer while cutting blit work by ~35%!
                let draw_shadow = scale_idx >= 2
                    && text != "·"
                    && text != "."
                    && text != "°"
                    && text != "◦"
                    && text != "○";
                let (shadow_off, shadow_factor) = if scale_idx >= 4 {
                    (2, 164u32) // closest foreground pop-out shadow
                } else if scale_idx == 3 {
                    (2, 148u32) // mid-near shadow
                } else {
                    (1, 130u32) // crisp mid-plane shadow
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

                curr_rects.push(rect);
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
                pptDst: if is_child { null() } else { &win_origin },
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

            let present_ok = unsafe { UpdateLayeredWindowIndirect(hwnd, &info).as_bool() };
            self.force_full_update = false;
            std::mem::swap(&mut self.prev_rects, &mut self.curr_rects);
            self.curr_rects.clear();
            return present_ok;
        }

        std::mem::swap(&mut self.prev_rects, &mut self.curr_rects);
        self.curr_rects.clear();
        true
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
            "ASCII Aquarium (Feeding Mode - Click Desktop)"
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
                    '#' => 0xFF00_E5FF,
                    '~' => 0xFF1D_E9B6,
                    'o' => 0xFF0A_192F,
                    _ => 0x0000_0000,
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

/// Host window placement for rendering the far/mid aquarium plane BEHIND Desktop icons.
#[derive(Debug, Clone, Copy)]
struct BehindIconsHost {
    parent: HWND,
    /// On Windows 11 24H2+, `SHELLDLL_DefView` and `WorkerW` are sibling children of `Progman`;
    /// inserting right after `SHELLDLL_DefView` sandwiches our back canvas cleanly between icons and wallpaper!
    insert_after: Option<HWND>,
}

/// Discover the Windows Desktop host behind `SHELLDLL_DefView` (supports both Win11 24H2+ and Win10/23H2).
unsafe fn find_behind_icons_host() -> Option<BehindIconsHost> {
    let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
    if progman.is_invalid() {
        return None;
    }

    // Undocumented Explorer message that separates the wallpaper `WorkerW` behind desktop icons
    let mut result = 0usize;
    let _ = SendMessageTimeoutW(
        progman,
        0x052C,
        WPARAM(0xD),
        LPARAM(0x1),
        SMTO_NORMAL,
        1000,
        Some(&mut result),
    );

    // Branch 1: Windows 11 24H2 / 25H2+ (Raised Desktop: Progman directly owns SHELLDLL_DefView & WorkerW)
    if let Ok(defview) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null())
    {
        if !defview.is_invalid() {
            if let Ok(workerw) = FindWindowExW(Some(progman), None, w!("WorkerW"), PCWSTR::null()) {
                if !workerw.is_invalid() {
                    return Some(BehindIconsHost {
                        parent: progman,
                        insert_after: Some(defview),
                    });
                }
            }
        }
    }

    // Branch 2: Windows 10 / Windows 11 23H2 (Classic top-level WorkerW siblings)
    let mut cur = HWND::default();
    while let Ok(worker) = FindWindowExW(None, Some(cur), w!("WorkerW"), PCWSTR::null()) {
        if worker.is_invalid() {
            break;
        }
        if let Ok(defview) =
            FindWindowExW(Some(worker), None, w!("SHELLDLL_DefView"), PCWSTR::null())
        {
            if !defview.is_invalid() {
                if let Ok(bg_worker) =
                    FindWindowExW(None, Some(worker), w!("WorkerW"), PCWSTR::null())
                {
                    if !bg_worker.is_invalid() {
                        return Some(BehindIconsHost {
                            parent: bg_worker,
                            insert_after: None,
                        });
                    }
                }
                break;
            }
        }
        cur = worker;
    }

    None
}

/// One desktop-level layered viewport per active monitor (sharing the unified `Aquarium`).
/// When `back_hwnd` + `back_canvas` are present, far/mid planes (`scale 0..=2`) render BEHIND desktop
/// icons while foreground planes (`scale 3..=4`) render IN FRONT of desktop icons for true 3D depth!
struct OverlaySurface {
    hwnd: HWND,
    work: RECT,
    canvas: LayeredCanvas,
    back_hwnd: Option<HWND>,
    back_canvas: Option<LayeredCanvas>,
}

impl OverlaySurface {
    fn new(
        hinstance: HINSTANCE,
        desktop_owner: Option<HWND>,
        behind_host: Option<BehindIconsHost>,
        work: RECT,
        ghost_mode: bool,
        state_ptr: *mut AppState,
    ) -> Result<Self, String> {
        let width = (work.right - work.left).max(320);
        let height = (work.bottom - work.top).max(240);

        let mut ex_style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if ghost_mode {
            ex_style |= WS_EX_TRANSPARENT;
        }

        unsafe {
            let hwnd = CreateWindowExW(
                ex_style,
                SURFACE_CLASS,
                w!("ASCII Aquarium"),
                WS_POPUP | WS_VISIBLE,
                work.left,
                work.top,
                width,
                height,
                desktop_owner,
                None,
                Some(hinstance),
                None,
            )
            .map_err(|e| format!("CreateWindowExW surface failed: {e}"))?;

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                work.left,
                work.top,
                width,
                height,
                SWP_NOACTIVATE,
            );

            let canvas = LayeredCanvas::new(width, height, ghost_mode)?;

            // Optionally create a child layered canvas sandwiched behind SHELLDLL_DefView (Desktop icons)
            let (back_hwnd, back_canvas) = if let Some(host) = behind_host {
                let mut parent_rect = RECT::default();
                let _ = GetWindowRect(host.parent, &mut parent_rect);
                let local_x = work.left - parent_rect.left;
                let local_y = work.top - parent_rect.top;

                // Create as top-level layered popup first, then reparent into Progman/WorkerW via
                // SetParent + WS_CHILD — the proven cross-process pattern used on Win10 & Win11 24H2+.
                let res = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    SURFACE_CLASS,
                    w!("ASCII Aquarium Back"),
                    WS_POPUP | WS_VISIBLE,
                    local_x,
                    local_y,
                    width,
                    height,
                    None,
                    None,
                    Some(hinstance),
                    None,
                );
                match res {
                    Ok(bhwnd) => {
                        let style = (GetWindowLongPtrW(bhwnd, GWL_STYLE) as u32 & !WS_POPUP.0)
                            | WS_CHILD.0
                            | WS_VISIBLE.0;
                        SetWindowLongPtrW(bhwnd, GWL_STYLE, style as isize);
                        let _ = SetParent(bhwnd, Some(host.parent));
                        SetWindowLongPtrW(bhwnd, GWLP_USERDATA, state_ptr as isize);
                        let _ = SetWindowPos(
                            bhwnd,
                            host.insert_after.or(Some(HWND_TOP)),
                            local_x,
                            local_y,
                            width,
                            height,
                            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                        );
                        match LayeredCanvas::new(width, height, true) {
                            Ok(bcanvas) => (Some(bhwnd), Some(bcanvas)),
                            Err(_) => {
                                let _ = DestroyWindow(bhwnd);
                                (None, None)
                            }
                        }
                    }
                    Err(_) => (None, None),
                }
            } else {
                (None, None)
            };

            Ok(Self {
                hwnd,
                work,
                canvas,
                back_hwnd,
                back_canvas,
            })
        }
    }

    fn disable_back_layer(&mut self) {
        if let Some(bhwnd) = self.back_hwnd.take() {
            unsafe {
                if IsWindow(Some(bhwnd)).as_bool() {
                    SetWindowLongPtrW(bhwnd, GWLP_USERDATA, 0);
                    let _ = DestroyWindow(bhwnd);
                }
            }
        }
        self.back_canvas = None;
        self.canvas.force_full_update = true;
    }

    fn pin_to_bottom(&self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

impl Drop for OverlaySurface {
    fn drop(&mut self) {
        self.disable_back_layer();
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

/// Owns all live application state stored in `GWLP_USERDATA` of the hidden controller window.
struct AppState {
    controller_hwnd: HWND,
    hinstance: HINSTANCE,
    desktop_owner: Option<HWND>,
    monitors: Vec<MonitorInfo>,
    display_mode: DisplayMode,
    surfaces: Vec<OverlaySurface>,
    aquarium: Aquarium,
    atlases: GlyphAtlasSet,
    theme: Theme,
    tank_style: TankStyle,
    performance: PerformanceMode,
    day_night_mode: DayNightMode,
    pomodoro_enabled: bool,
    ipc: IpcServer,
    tray: TrayIcon,
    ghost_mode: bool,
    swim_behind_icons: bool,
    click_desktop_to_feed: bool,
    cursor_interact: bool,
    predator_enabled: bool,
    smoothed_dt: f32,
    tick_counter: u32,
    last_tick: Instant,
    taskbar_created_msg: u32,
}

impl AppState {
    fn save_config(&self) {
        let cfg = AppConfig {
            theme: self.theme,
            tank_style: self.tank_style,
            performance: self.performance,
            ghost_mode: self.ghost_mode,
            swim_behind_icons: self.swim_behind_icons,
            click_desktop_to_feed: self.click_desktop_to_feed,
            cursor_interact: self.cursor_interact,
            predator_enabled: self.predator_enabled,
            day_night_mode: self.day_night_mode,
            pomodoro_enabled: self.pomodoro_enabled,
            single_monitor_idx: match self.display_mode {
                DisplayMode::AllMonitors => None,
                DisplayMode::Single(idx) => Some(idx),
            },
            total_meals_fed: self.aquarium.total_meals_fed(),
        };
        cfg.save();
    }

    fn apply_timer_rate(&self) {
        let interval = frame_interval_ms(self.performance);
        unsafe {
            let _ = SetTimer(Some(self.controller_hwnd), TIMER_FRAME_ID, interval, None);
        }
    }

    fn rebuild_surfaces(&mut self, initial_alert: Option<&str>, self_ptr: *mut AppState) {
        self.surfaces.clear();
        self.monitors = enumerate_monitors();

        let selected_indices: Vec<usize> = match self.display_mode {
            DisplayMode::AllMonitors => (0..self.monitors.len()).collect(),
            DisplayMode::Single(idx) => {
                if idx < self.monitors.len() {
                    vec![idx]
                } else {
                    self.display_mode = DisplayMode::AllMonitors;
                    (0..self.monitors.len()).collect()
                }
            }
        };

        let behind_host = if self.swim_behind_icons {
            unsafe { find_behind_icons_host() }
        } else {
            None
        };
        let mut active_viewports = Vec::with_capacity(selected_indices.len());
        for mon_idx in selected_indices {
            let mon = self.monitors[mon_idx];
            if let Ok(surface) = OverlaySurface::new(
                self.hinstance,
                self.desktop_owner,
                behind_host,
                mon.work,
                self.ghost_mode,
                self_ptr,
            ) {
                active_viewports.push(ViewportRect {
                    left: mon.work.left as f32,
                    top: mon.work.top as f32,
                    right: mon.work.right as f32,
                    bottom: mon.work.bottom as f32,
                });
                self.surfaces.push(surface);
            }
        }

        if !active_viewports.is_empty() {
            self.aquarium.reconfigure_viewports(active_viewports);
        }
        self.aquarium.set_theme(self.theme);
        self.aquarium.set_tank_style(self.tank_style);
        self.aquarium.set_day_night_mode(self.day_night_mode);
        self.aquarium.set_local_hour(current_local_hour_f32());
        self.aquarium.set_predator_enabled(self.predator_enabled);
        self.aquarium.set_cursor_interact(self.cursor_interact);
        self.aquarium.set_pomodoro_enabled(self.pomodoro_enabled);
        if let Some(alert) = initial_alert {
            self.aquarium.push_alert(alert);
        }
        self.render_all();
    }

    fn set_ghost_mode(&mut self, enabled: bool) {
        if self.ghost_mode == enabled {
            return;
        }
        self.ghost_mode = enabled;
        for surface in &mut self.surfaces {
            unsafe {
                let mut ex = GetWindowLongPtrW(surface.hwnd, GWL_EXSTYLE) as u32;
                if enabled {
                    ex |= WS_EX_TRANSPARENT.0;
                } else {
                    ex &= !WS_EX_TRANSPARENT.0;
                }
                ex |= WS_EX_NOACTIVATE.0;
                SetWindowLongPtrW(surface.hwnd, GWL_EXSTYLE, ex as isize);
                let _ = SetWindowPos(
                    surface.hwnd,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOACTIVATE,
                );
            }
            surface.canvas.set_ghost_mode(enabled);
        }
        self.tray.update_tooltip(enabled);
        self.render_all();
    }

    fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.aquarium.set_theme(theme);
        for surface in &mut self.surfaces {
            surface.canvas.force_full_update = true;
            if let Some(ref mut b) = surface.back_canvas {
                b.force_full_update = true;
            }
        }
        self.save_config();
    }

    fn show_tray_menu(&self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let checked = |on: bool| {
                if on {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING | MF_UNCHECKED
                }
            };

            let _ = AppendMenuW(
                menu,
                checked(self.ghost_mode),
                IDM_TOGGLE_GHOST,
                w!("Toggle Click-Through (Ghost Mode)"),
            );
            let _ = AppendMenuW(
                menu,
                checked(self.swim_behind_icons),
                IDM_TOGGLE_BEHIND_ICONS,
                w!("Swim Behind Desktop Icons (3D Layers)"),
            );
            let _ = AppendMenuW(
                menu,
                checked(self.click_desktop_to_feed),
                IDM_TOGGLE_CLICK_FEED,
                w!("Click Desktop to Feed"),
            );
            let _ = AppendMenuW(
                menu,
                checked(self.cursor_interact),
                IDM_TOGGLE_CURSOR_INTERACT,
                w!("Cursor Interaction (Ripple / Curiosity)"),
            );
            let _ = AppendMenuW(
                menu,
                checked(self.predator_enabled),
                IDM_TOGGLE_PREDATOR,
                w!("Predator Shark"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_FEED_FISH,
                w!("Feed Fish\tCtrl+Alt+F"),
            );
            let _ = AppendMenuW(menu, MF_STRING, IDM_SPAWN_FISH, w!("Spawn Fish"));
            let _ = AppendMenuW(menu, MF_STRING, IDM_SPAWN_SHINY, w!("Spawn Shiny Fish"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

            // Theme submenu
            if let Ok(theme_menu) = CreatePopupMenu() {
                let _ = AppendMenuW(
                    theme_menu,
                    checked(self.theme == Theme::MatrixGreen),
                    IDM_THEME_MATRIX,
                    w!("Matrix Green"),
                );
                let _ = AppendMenuW(
                    theme_menu,
                    checked(self.theme == Theme::AmberTerminal),
                    IDM_THEME_AMBER,
                    w!("Amber Terminal"),
                );
                let _ = AppendMenuW(
                    theme_menu,
                    checked(self.theme == Theme::OceanCyan),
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

            // Tank Style submenu (Full Ecosystem vs Zen Minimal)
            if let Ok(style_menu) = CreatePopupMenu() {
                let _ = AppendMenuW(
                    style_menu,
                    checked(self.tank_style == TankStyle::FullEcosystem),
                    IDM_STYLE_FULL,
                    w!("Full Ecosystem"),
                );
                let _ = AppendMenuW(
                    style_menu,
                    checked(self.tank_style == TankStyle::ZenMinimal),
                    IDM_STYLE_ZEN,
                    w!("Zen Minimal (Calm & Clean)"),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_POPUP,
                    style_menu.0 as usize,
                    w!("Tank Style"),
                );
            }

            // Day/Night Lighting submenu
            if let Ok(dn_menu) = CreatePopupMenu() {
                let _ = AppendMenuW(
                    dn_menu,
                    checked(self.day_night_mode == DayNightMode::Auto),
                    IDM_DAYNIGHT_AUTO,
                    w!("Auto (Real Time)"),
                );
                let _ = AppendMenuW(
                    dn_menu,
                    checked(self.day_night_mode == DayNightMode::AlwaysDay),
                    IDM_DAYNIGHT_DAY,
                    w!("Always Day"),
                );
                let _ = AppendMenuW(
                    dn_menu,
                    checked(self.day_night_mode == DayNightMode::AlwaysNight),
                    IDM_DAYNIGHT_NIGHT,
                    w!("Always Night (Bioluminescent)"),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_POPUP,
                    dn_menu.0 as usize,
                    w!("Day/Night Lighting"),
                );
            }

            // Performance Mode submenu (Eco 30 FPS vs Smooth 60 FPS)
            if let Ok(perf_menu) = CreatePopupMenu() {
                let _ = AppendMenuW(
                    perf_menu,
                    checked(self.performance == PerformanceMode::Smooth60),
                    IDM_PERF_SMOOTH,
                    w!("Smooth (60 FPS)"),
                );
                let _ = AppendMenuW(
                    perf_menu,
                    checked(self.performance == PerformanceMode::Eco30),
                    IDM_PERF_ECO,
                    w!("Eco (30 FPS - Low-End PC)"),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_POPUP,
                    perf_menu.0 as usize,
                    w!("Performance Mode"),
                );
            }

            // Dev Companion submenu (Pomodoro + IPC mood tests)
            if let Ok(dev_menu) = CreatePopupMenu() {
                let _ = AppendMenuW(
                    dev_menu,
                    checked(self.pomodoro_enabled),
                    IDM_TOGGLE_POMODORO,
                    w!("Pomodoro Break Reminder (45m)"),
                );
                let _ = AppendMenuW(dev_menu, MF_SEPARATOR, 0, PCWSTR::null());
                let _ = AppendMenuW(
                    dev_menu,
                    MF_STRING,
                    IDM_TEST_ALERT_OK,
                    w!("Test Celebration (OK)"),
                );
                let _ = AppendMenuW(
                    dev_menu,
                    MF_STRING,
                    IDM_TEST_ALERT_ERR,
                    w!("Test Error Alert (ERR)"),
                );
                let _ = AppendMenuW(
                    dev_menu,
                    MF_STRING,
                    IDM_TEST_BREAK_ALERT,
                    w!("Test Break Reminder (BREAK)"),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_POPUP,
                    dev_menu.0 as usize,
                    w!("Dev Companion"),
                );
            }

            // Display submenu (All Monitors / Monitor 1 / Monitor 2 ...)
            if let Ok(display_menu) = CreatePopupMenu() {
                let _ = AppendMenuW(
                    display_menu,
                    checked(self.display_mode == DisplayMode::AllMonitors),
                    IDM_DISPLAY_ALL,
                    w!("All Monitors"),
                );
                let _ = AppendMenuW(display_menu, MF_SEPARATOR, 0, PCWSTR::null());

                for (idx, mon) in self.monitors.iter().take(MAX_DISPLAY_MENU_ITEMS).enumerate() {
                    let w_px = mon.work.right - mon.work.left;
                    let h_px = mon.work.bottom - mon.work.top;
                    let label = if mon.is_primary {
                        format!("Monitor {} (Primary {}x{})", idx + 1, w_px, h_px)
                    } else {
                        format!("Monitor {} (Secondary {}x{})", idx + 1, w_px, h_px)
                    };
                    let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
                    let _ = AppendMenuW(
                        display_menu,
                        checked(self.display_mode == DisplayMode::Single(idx)),
                        IDM_DISPLAY_BASE + idx,
                        PCWSTR(wide.as_ptr()),
                    );
                }

                let _ = AppendMenuW(
                    menu,
                    MF_POPUP,
                    display_menu.0 as usize,
                    w!("Display"),
                );
            }

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                checked(autostart::is_enabled()),
                IDM_TOGGLE_AUTOSTART,
                w!("Start with Windows"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, w!("Exit"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.controller_hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                Some(0),
                self.controller_hwnd,
                None,
            );
            let _ = PostMessageW(Some(self.controller_hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);

            for surface in &self.surfaces {
                surface.pin_to_bottom();
            }
        }
    }

    fn handle_command(&mut self, cmd_id: usize, self_ptr: *mut AppState) {
        match cmd_id {
            IDM_TOGGLE_GHOST => {
                self.set_ghost_mode(!self.ghost_mode);
                self.save_config();
            }
            IDM_TOGGLE_BEHIND_ICONS => {
                self.swim_behind_icons = !self.swim_behind_icons;
                self.rebuild_surfaces(None, self_ptr);
                self.save_config();
            }
            IDM_TOGGLE_CLICK_FEED => {
                self.click_desktop_to_feed = !self.click_desktop_to_feed;
                self.save_config();
            }
            IDM_TOGGLE_CURSOR_INTERACT => {
                self.cursor_interact = !self.cursor_interact;
                self.aquarium.set_cursor_interact(self.cursor_interact);
                self.save_config();
            }
            IDM_TOGGLE_PREDATOR => {
                self.predator_enabled = !self.predator_enabled;
                self.aquarium.set_predator_enabled(self.predator_enabled);
                self.save_config();
            }
            IDM_FEED_FISH => self.aquarium.drop_food_from_top(),
            IDM_SPAWN_FISH => self.aquarium.spawn_random_fish(),
            IDM_SPAWN_SHINY => self.aquarium.spawn_shiny_fish(),
            IDM_THEME_MATRIX => self.set_theme(Theme::MatrixGreen),
            IDM_THEME_AMBER => self.set_theme(Theme::AmberTerminal),
            IDM_THEME_OCEAN => self.set_theme(Theme::OceanCyan),
            IDM_STYLE_FULL => {
                self.tank_style = TankStyle::FullEcosystem;
                self.aquarium.set_tank_style(self.tank_style);
                for surface in &mut self.surfaces {
                    surface.canvas.force_full_update = true;
                }
                self.save_config();
            }
            IDM_STYLE_ZEN => {
                self.tank_style = TankStyle::ZenMinimal;
                self.aquarium.set_tank_style(self.tank_style);
                for surface in &mut self.surfaces {
                    surface.canvas.force_full_update = true;
                }
                self.save_config();
            }
            IDM_DAYNIGHT_AUTO => {
                self.day_night_mode = DayNightMode::Auto;
                self.aquarium.set_day_night_mode(self.day_night_mode);
                self.save_config();
            }
            IDM_DAYNIGHT_DAY => {
                self.day_night_mode = DayNightMode::AlwaysDay;
                self.aquarium.set_day_night_mode(self.day_night_mode);
                self.save_config();
            }
            IDM_DAYNIGHT_NIGHT => {
                self.day_night_mode = DayNightMode::AlwaysNight;
                self.aquarium.set_day_night_mode(self.day_night_mode);
                self.save_config();
            }
            IDM_PERF_SMOOTH => {
                self.performance = PerformanceMode::Smooth60;
                self.apply_timer_rate();
                self.save_config();
            }
            IDM_PERF_ECO => {
                self.performance = PerformanceMode::Eco30;
                self.apply_timer_rate();
                self.save_config();
            }
            IDM_TOGGLE_POMODORO => {
                self.pomodoro_enabled = !self.pomodoro_enabled;
                self.aquarium.set_pomodoro_enabled(self.pomodoro_enabled);
                self.save_config();
            }
            IDM_TEST_ALERT_OK => self.aquarium.push_alert("ok: cargo build done"),
            IDM_TEST_ALERT_ERR => self.aquarium.push_alert("err: tests failed"),
            IDM_TEST_BREAK_ALERT => {
                self.aquarium
                    .push_alert("break: rest your eyes & sip water");
            }
            IDM_TOGGLE_AUTOSTART => {
                let next = !autostart::is_enabled();
                let _ = autostart::set_enabled(next);
            }
            IDM_DISPLAY_ALL => {
                self.display_mode = DisplayMode::AllMonitors;
                self.rebuild_surfaces(None, self_ptr);
                self.save_config();
            }
            id if (IDM_DISPLAY_BASE..IDM_DISPLAY_BASE + MAX_DISPLAY_MENU_ITEMS).contains(&id) => {
                self.display_mode = DisplayMode::Single(id - IDM_DISPLAY_BASE);
                self.rebuild_surfaces(None, self_ptr);
                self.save_config();
            }
            IDM_EXIT => {
                self.save_config();
                unsafe {
                    let _ = DestroyWindow(self.controller_hwnd);
                }
            }
            _ => {}
        }
    }

    fn on_tick(&mut self) {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_tick).as_secs_f32();
        // Frame pacing guard: skip redundant queued WM_TIMER ticks firing back-to-back (< 8ms)
        if raw_dt < 0.008 {
            return;
        }
        self.last_tick = now;
        self.tick_counter = self.tick_counter.wrapping_add(1);

        // Drain IPC alerts promptly
        let mut pending = Vec::new();
        self.ipc.drain_alerts(|msg| pending.push(msg));
        for msg in pending {
            self.aquarium.push_alert(msg);
        }

        // Poll desktop cursor gently every 6 frames (~10 Hz) to keep Win32 syscall overhead tiny
        if self.cursor_interact && (self.tick_counter % 6 == 0) {
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok()
                && unsafe { is_desktop_background_point(pt) }
            {
                self.aquarium
                    .set_desktop_cursor(Some((pt.x as f32, pt.y as f32)));
            } else {
                self.aquarium.set_desktop_cursor(None);
            }
        }

        if self.tick_counter % 240 == 0 {
            self.aquarium.set_local_hour(current_local_hour_f32());
        }

        // Exponentially smooth dt so transient Windows minimize / Win+D DWM spikes never stutter fish
        let clamped_dt = raw_dt.clamp(0.008, 0.034);
        self.smoothed_dt = self.smoothed_dt * 0.78 + clamped_dt * 0.22;
        self.aquarium.update(self.smoothed_dt);
        self.render_all();
    }

    fn render_all(&mut self) {
        for surface in &mut self.surfaces {
            if let (Some(bhwnd), Some(ref mut bcanvas)) = (surface.back_hwnd, &mut surface.back_canvas) {
                let ok = bcanvas.render_and_present(
                    bhwnd,
                    surface.work,
                    &self.aquarium,
                    &mut self.atlases,
                    true,
                    DepthPass::BehindIcons,
                    true,
                );
                if ok {
                    let _ = surface.canvas.render_and_present(
                        surface.hwnd,
                        surface.work,
                        &self.aquarium,
                        &mut self.atlases,
                        self.ghost_mode,
                        DepthPass::InFrontOfIcons,
                        false,
                    );
                    continue;
                }
                // Automatic graceful fallback if DWM rejects layered child presentation
                surface.disable_back_layer();
            }

            let _ = surface.canvas.render_and_present(
                surface.hwnd,
                surface.work,
                &self.aquarium,
                &mut self.atlases,
                self.ghost_mode,
                DepthPass::All,
                false,
            );
        }
    }

    fn feed_at_screen_point(&mut self, pt: POINT, count: usize) {
        self.aquarium.drop_food_at(pt.x as f32, pt.y as f32, count);
    }

    fn feed_at_cursor(&mut self, count: usize) {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            self.feed_at_screen_point(pt, count);
        } else {
            self.aquarium.drop_food_from_top();
        }
    }
}

fn read_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
}

/// Returns `true` strictly when `pt` lands on the Windows Desktop background (never on apps/taskbar).
unsafe fn is_desktop_background_point(pt: POINT) -> bool {
    let hwnd = WindowFromPoint(pt);
    if hwnd.is_invalid() {
        return false;
    }
    let cls = read_window_class(hwnd);
    if cls == "Progman" || cls == "WorkerW" || cls == "SHELLDLL_DefView" {
        return true;
    }
    if cls == "SysListView32" {
        if let Ok(parent) = GetParent(hwnd) {
            return read_window_class(parent) == "SHELLDLL_DefView";
        }
    }
    false
}

unsafe fn install_desktop_click_hook(controller_hwnd: HWND) {
    MOUSE_HOOK_TARGET_HWND.store(controller_hwnd.0 as isize, Ordering::Relaxed);
    if let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0) {
        MOUSE_HOOK_HANDLE.store(hook.0 as isize, Ordering::Relaxed);
    }
}

unsafe fn uninstall_desktop_click_hook() {
    MOUSE_HOOK_TARGET_HWND.store(0, Ordering::Relaxed);
    let raw = MOUSE_HOOK_HANDLE.swap(0, Ordering::Relaxed);
    if raw != 0 {
        let _ = UnhookWindowsHookEx(HHOOK(raw as *mut c_void));
    }
}

unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if n_code >= 0 && wparam.0 as u32 == WM_LBUTTONDOWN && lparam.0 != 0 {
        let target_raw = MOUSE_HOOK_TARGET_HWND.load(Ordering::Relaxed);
        if target_raw != 0 {
            let pt = (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt;
            if is_desktop_background_point(pt) {
                let target = HWND(target_raw as *mut c_void);
                let _ = PostMessageW(
                    Some(target),
                    WM_DESKTOP_CLICK_FEED,
                    WPARAM(pt.x as isize as usize),
                    LPARAM(pt.y as isize),
                );
            }
        }
    }
    CallNextHookEx(None, n_code, wparam, lparam)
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

/// Entry point for the Win32 multi-monitor overlay window & event loop.
pub fn run_overlay(
    theme_override: Option<Theme>,
    perf_override: Option<PerformanceMode>,
    initial_alert: Option<String>,
) -> Result<(), String> {
    unsafe {
        let mutex_handle: HANDLE =
            CreateMutexW(None, false, w!("Local\\AsciiAquariumDesktopOverlayMutex"))
                .unwrap_or_default();
        if !mutex_handle.is_invalid() && GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex_handle);
            return Ok(());
        }

        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinstance: HINSTANCE = GetModuleHandleW(None)
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?
            .into();

        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

        let ctrl_wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(controller_wnd_proc),
            hInstance: hinstance,
            lpszClassName: CONTROLLER_CLASS,
            ..zeroed()
        };
        if RegisterClassExW(&ctrl_wc) == 0 {
            if !mutex_handle.is_invalid() {
                let _ = CloseHandle(mutex_handle);
            }
            return Err("RegisterClassExW (controller) failed".into());
        }

        let surf_wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(surface_wnd_proc),
            hInstance: hinstance,
            hCursor: cursor,
            lpszClassName: SURFACE_CLASS,
            ..zeroed()
        };
        if RegisterClassExW(&surf_wc) == 0 {
            if !mutex_handle.is_invalid() {
                let _ = CloseHandle(mutex_handle);
            }
            return Err("RegisterClassExW (surface) failed".into());
        }

        // Hidden non-topmost tool window that owns the tray icon, timer, and multi-monitor surfaces
        let controller_hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CONTROLLER_CLASS,
            w!("ASCII Aquarium Controller"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        )
        .map_err(|e| format!("CreateWindowExW (controller) failed: {e}"))?;

        let cfg = AppConfig::load();
        let initial_theme = theme_override.unwrap_or(cfg.theme);
        let initial_perf = perf_override.unwrap_or(cfg.performance);
        let initial_display = match cfg.single_monitor_idx {
            Some(idx) => DisplayMode::Single(idx),
            None => DisplayMode::AllMonitors,
        };

        let dpi = GetDpiForSystem();
        let atlases = GlyphAtlasSet::new(dpi)?;
        let desktop_owner = FindWindowW(w!("Progman"), PCWSTR::null()).ok();
        let base_seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xCAFE_BABE_1234_5678);

        let initial_monitors = enumerate_monitors();
        let initial_viewports: Vec<ViewportRect> = initial_monitors
            .iter()
            .map(|m| ViewportRect {
                left: m.work.left as f32,
                top: m.work.top as f32,
                right: m.work.right as f32,
                bottom: m.work.bottom as f32,
            })
            .collect();
        let mut aquarium = Aquarium::new_with_viewports(initial_viewports, base_seed);
        aquarium.set_theme(initial_theme);
        aquarium.set_tank_style(cfg.tank_style);
        aquarium.set_day_night_mode(cfg.day_night_mode);
        aquarium.set_local_hour(current_local_hour_f32());
        aquarium.set_cursor_interact(cfg.cursor_interact);
        aquarium.set_predator_enabled(cfg.predator_enabled);
        aquarium.set_pomodoro_enabled(cfg.pomodoro_enabled);
        aquarium.set_total_meals_fed(cfg.total_meals_fed);

        let ipc = IpcServer::start();
        let tray = TrayIcon::new(controller_hwnd);
        let taskbar_created_msg = RegisterWindowMessageW(w!("TaskbarCreated"));

        let state = Box::new(AppState {
            controller_hwnd,
            hinstance,
            desktop_owner,
            monitors: initial_monitors,
            display_mode: initial_display,
            surfaces: Vec::with_capacity(4),
            aquarium,
            atlases,
            theme: initial_theme,
            tank_style: cfg.tank_style,
            performance: initial_perf,
            day_night_mode: cfg.day_night_mode,
            pomodoro_enabled: cfg.pomodoro_enabled,
            ipc,
            tray,
            ghost_mode: cfg.ghost_mode,
            swim_behind_icons: cfg.swim_behind_icons,
            click_desktop_to_feed: cfg.click_desktop_to_feed,
            cursor_interact: cfg.cursor_interact,
            predator_enabled: cfg.predator_enabled,
            smoothed_dt: 1.0 / (initial_perf.target_fps() as f32),
            tick_counter: 0,
            last_tick: Instant::now(),
            taskbar_created_msg,
        });

        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(controller_hwnd, GWLP_USERDATA, state_ptr as isize);

        // Spawn one desktop-level aquarium surface per connected monitor
        (*state_ptr).rebuild_surfaces(initial_alert.as_deref(), state_ptr);

        // Install lightweight desktop-click hook so left-clicking empty desktop drops food directly
        install_desktop_click_hook(controller_hwnd);

        let _ = RegisterHotKey(
            Some(controller_hwnd),
            HOTKEY_FEED_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'F' as u32,
        );

        (*state_ptr).apply_timer_rate();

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
            aq.push_alert("ok: cargo build done (15 tests passed)");
        }
        "error" | "err" => {
            aq.set_day_night_mode(DayNightMode::AlwaysDay);
            aq.push_alert("err: clippy check failed");
        }
        _ => {
            aq.set_day_night_mode(DayNightMode::AlwaysDay);
        }
    }

    // Drop food so fish swim diagonally, eat, and emit `*chomp*`/`gulp` popups
    aq.drop_food_at(560.0, 260.0, 5);
    aq.drop_food_at(780.0, 320.0, 4);

    // Advance simulation so fish undulate, whales swim cleanly into center frame, and popups appear
    let steps = match mode {
        "celebrate" | "ok" | "error" | "err" => 340,
        "night" => 520,
        _ => 220,
    };
    for _ in 0..steps {
        aq.update(1.0 / 60.0);
    }

    // Build deep ocean background gradient matching day or night ambience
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
    let row_stride = ((width * 3 + 3) / 4) * 4;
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
    buf.extend_from_slice(&(height as i32).to_le_bytes()); // bottom-up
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
        for _ in 0..pad {
            buf.push(0);
        }
    }

    std::fs::write(path, &buf).map_err(|e| format!("Failed to write BMP {path}: {e}"))
}

unsafe extern "system" fn controller_wnd_proc(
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
        state.tray.register(state.ghost_mode);
        if state.swim_behind_icons {
            state.desktop_owner = FindWindowW(w!("Progman"), PCWSTR::null()).ok();
            state.rebuild_surfaces(None, ptr);
        }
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
            state.handle_command(cmd_id, ptr);
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_FEED_ID => {
            state.feed_at_cursor(4);
            LRESULT(0)
        }
        WM_DESKTOP_CLICK_FEED => {
            if state.click_desktop_to_feed && state.ghost_mode {
                let pt = POINT {
                    x: wparam.0 as isize as i32,
                    y: lparam.0 as i32,
                };
                state.feed_at_screen_point(pt, 3);
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            state.rebuild_surfaces(None, ptr);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            uninstall_desktop_click_hook();
            let _ = KillTimer(Some(hwnd), TIMER_FRAME_ID);
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_FEED_ID);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            state.surfaces.clear();
            drop(Box::from_raw(ptr));
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn surface_wnd_proc(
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

    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            if !state.ghost_mode {
                state.feed_at_cursor(3);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if !state.ghost_mode {
                state.set_ghost_mode(true);
            }
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGING => {
            if lparam.0 != 0 {
                // Only pin top-level front overlay surfaces to HWND_BOTTOM; never push child back
                // surfaces below the WorkerW wallpaper inside Progman!
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                if (style & WS_CHILD.0) == 0 {
                    let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                    wp.hwndInsertAfter = HWND_BOTTOM;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(state.controller_hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
