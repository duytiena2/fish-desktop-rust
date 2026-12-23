//! Native Windows system tray icon (`Shell_NotifyIconW`), embedded procedural 32x32 fish icon,
//! dynamic status tooltip, and full hierarchical context menu.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_GRAYED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_NULL,
};

use super::atlas::create_top_down_dib;
use super::{AppState, DisplayMode, WM_TRAYICON};
use crate::aquarium::{DayNightMode, DensityPreset, TankStyle, Theme};
use crate::config::{autostart, PerformanceMode};
use crate::sharks::{SharkMode, SharkVariant};

pub(super) const IDM_TOGGLE_PAUSE: usize = 1000;
pub(super) const IDM_TOGGLE_GHOST: usize = 1001;
pub(super) const IDM_FEED_FISH: usize = 1002;
pub(super) const IDM_SPAWN_FISH: usize = 1003;
pub(super) const IDM_TOGGLE_CLICK_FEED: usize = 1004;
pub(super) const IDM_TOGGLE_PREDATOR: usize = 1005;
pub(super) const IDM_TOGGLE_CURSOR_INTERACT: usize = 1006;
pub(super) const IDM_SPAWN_SHINY: usize = 1007;
pub(super) const IDM_TOGGLE_AUTOSTART: usize = 1008;
pub(super) const IDM_TOGGLE_CAUSTICS: usize = 1009;
pub(super) const IDM_THEME_MATRIX: usize = 1010;
pub(super) const IDM_THEME_AMBER: usize = 1011;
pub(super) const IDM_THEME_OCEAN: usize = 1012;
pub(super) const IDM_DAYNIGHT_AUTO: usize = 1015;
pub(super) const IDM_DAYNIGHT_DAY: usize = 1016;
pub(super) const IDM_DAYNIGHT_NIGHT: usize = 1017;
pub(super) const IDM_PERF_SMOOTH: usize = 1018;
pub(super) const IDM_PERF_ECO: usize = 1019;
pub(super) const IDM_TEST_ALERT_OK: usize = 1021;
pub(super) const IDM_TEST_ALERT_ERR: usize = 1022;
pub(super) const IDM_TEST_BREAK_ALERT: usize = 1023;
pub(super) const IDM_TOGGLE_POMODORO: usize = 1024;
pub(super) const IDM_STYLE_FULL: usize = 1025;
pub(super) const IDM_STYLE_ZEN: usize = 1026;
pub(super) const IDM_POMODORO_25: usize = 1027;
pub(super) const IDM_POMODORO_45: usize = 1028;
pub(super) const IDM_POMODORO_60: usize = 1029;
pub(super) const IDM_DISPLAY_ALL: usize = 1030;
pub(super) const IDM_DISPLAY_BASE: usize = 1031;
pub(super) const MAX_DISPLAY_MENU_ITEMS: usize = 8;
pub(super) const IDM_SHARK_CYCLE: usize = 1040;
pub(super) const IDM_SHARK_SPAWN_EXTRA: usize = 1041;
pub(super) const IDM_SHARK_MODE_MIXED: usize = 1042;
pub(super) const IDM_SHARK_MODE_WHITE: usize = 1043;
pub(super) const IDM_SHARK_MODE_HAMMER: usize = 1044;
pub(super) const IDM_SHARK_MODE_TIGER: usize = 1045;
pub(super) const IDM_SHARK_MODE_MAKO: usize = 1046;
pub(super) const IDM_SHARK_MODE_ABYSSAL: usize = 1047;
pub(super) const IDM_TOGGLE_JELLYFISH: usize = 1048;
pub(super) const IDM_POMODORO_RESET: usize = 1049;
pub(super) const IDM_OPACITY_50: usize = 1050;
pub(super) const IDM_OPACITY_75: usize = 1051;
pub(super) const IDM_OPACITY_100: usize = 1052;
pub(super) const IDM_DENSITY_CALM: usize = 1055;
pub(super) const IDM_DENSITY_NORMAL: usize = 1056;
pub(super) const IDM_DENSITY_LIVELY: usize = 1057;
pub(super) const IDM_EXIT: usize = 1099;

/// Manages the native Windows system tray icon (`Shell_NotifyIconW`).
pub(super) struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, tooltip: &str) -> Self {
        let icon = create_procedural_fish_icon();
        let mut tray = Self {
            hwnd,
            icon,
            added: false,
        };
        tray.register(tooltip);
        tray
    }

    pub fn register(&mut self, tooltip: &str) {
        let nid = self.build_nid(tooltip);
        unsafe {
            self.added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    pub fn update_tooltip(&self, tooltip: &str) {
        if !self.added {
            return;
        }
        let nid = self.build_nid(tooltip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn build_nid(&self, tip: &str) -> NOTIFYICONDATAW {
        let mut tip_buf = [0u16; 128];
        for (slot, unit) in tip_buf.iter_mut().take(127).zip(tip.encode_utf16()) {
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

pub(super) fn format_tray_tooltip(state: &AppState) -> String {
    if state.paused {
        return "ASCII Aquarium (Paused & Hidden)".to_string();
    }
    if state.all_occluded {
        return format!(
            "ASCII Aquarium ({} | Auto-Throttled)",
            state.theme.display_name()
        );
    }
    let mode_tag = if state.ghost_mode { "Ghost" } else { "Feeding" };
    format!(
        "ASCII Aquarium | {} · {} FPS ({})",
        state.theme.display_name(),
        state.performance.target_fps(),
        mode_tag
    )
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(super) fn show_tray_menu(state: &AppState) {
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

        // Live status summary header (meals fed, shark hunts, Pomodoro countdown)
        let meals = state.aquarium.total_meals_fed();
        let hunts = state.aquarium.shark_meals_eaten();
        let status_label = if let Some(rem_secs) = state.aquarium.pomodoro_remaining_secs() {
            let mins = rem_secs.div_ceil(60);
            format!("Meals: {meals} · Hunts: {hunts} · Break: {mins}m")
        } else if state.all_occluded && !state.paused {
            format!("Meals: {meals} · Hunts: {hunts} · Idle (Throttled)")
        } else {
            format!("Meals: {meals} · Hunts: {hunts}")
        };
        let status_wide = to_wide_null(&status_label);
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(status_wide.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        let _ = AppendMenuW(
            menu,
            checked(state.paused),
            IDM_TOGGLE_PAUSE,
            w!("Pause && Hide Overlay\tCtrl+Alt+P"),
        );
        let _ = AppendMenuW(
            menu,
            checked(state.ghost_mode),
            IDM_TOGGLE_GHOST,
            w!("Toggle Click-Through (Ghost Mode)"),
        );
        let _ = AppendMenuW(
            menu,
            checked(state.click_desktop_to_feed),
            IDM_TOGGLE_CLICK_FEED,
            w!("Click Desktop to Feed"),
        );
        let _ = AppendMenuW(
            menu,
            checked(state.cursor_interact),
            IDM_TOGGLE_CURSOR_INTERACT,
            w!("Cursor Interaction (Ripple / Curiosity)"),
        );

        // Predator Shark submenu
        if let Ok(shark_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                shark_menu,
                checked(state.predator_enabled),
                IDM_TOGGLE_PREDATOR,
                w!("Enable Sharks"),
            );
            let _ = AppendMenuW(
                shark_menu,
                MF_STRING,
                IDM_SHARK_CYCLE,
                w!("Cycle Next Shark Variant"),
            );
            let _ = AppendMenuW(
                shark_menu,
                MF_STRING,
                IDM_SHARK_SPAWN_EXTRA,
                w!("Add Another Shark (up to 3)"),
            );
            let _ = AppendMenuW(shark_menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                shark_menu,
                checked(state.shark_mode == SharkMode::Mixed),
                IDM_SHARK_MODE_MIXED,
                w!("Mixed Species (Auto)"),
            );
            let _ = AppendMenuW(
                shark_menu,
                checked(state.shark_mode == SharkMode::Single(SharkVariant::GreatWhite)),
                IDM_SHARK_MODE_WHITE,
                w!("Great White (Balanced)"),
            );
            let _ = AppendMenuW(
                shark_menu,
                checked(state.shark_mode == SharkMode::Single(SharkVariant::Hammerhead)),
                IDM_SHARK_MODE_HAMMER,
                w!("Hammerhead (Wide Radar)"),
            );
            let _ = AppendMenuW(
                shark_menu,
                checked(state.shark_mode == SharkMode::Single(SharkVariant::TigerShark)),
                IDM_SHARK_MODE_TIGER,
                w!("Tiger Shark (Striped && Heavy)"),
            );
            let _ = AppendMenuW(
                shark_menu,
                checked(state.shark_mode == SharkMode::Single(SharkVariant::BlueMako)),
                IDM_SHARK_MODE_MAKO,
                w!("Blue Mako (High Speed)"),
            );
            let _ = AppendMenuW(
                shark_menu,
                checked(state.shark_mode == SharkMode::Single(SharkVariant::AbyssalNeon)),
                IDM_SHARK_MODE_ABYSSAL,
                w!("Abyssal Neon (Stealth Glow)"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, shark_menu.0 as usize, w!("Predator Shark"));
        }

        let _ = AppendMenuW(
            menu,
            checked(state.jellyfish_enabled),
            IDM_TOGGLE_JELLYFISH,
            w!("Show Jellyfish (3D Bioluminescent)"),
        );
        let _ = AppendMenuW(
            menu,
            checked(state.caustics_enabled),
            IDM_TOGGLE_CAUSTICS,
            w!("Daylight Water Caustics"),
        );
        let _ = AppendMenuW(menu, MF_STRING, IDM_FEED_FISH, w!("Feed Fish\tCtrl+Alt+F"));
        let _ = AppendMenuW(menu, MF_STRING, IDM_SPAWN_FISH, w!("Spawn Fish"));
        let _ = AppendMenuW(menu, MF_STRING, IDM_SPAWN_SHINY, w!("Spawn Shiny Fish"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        // Theme submenu
        if let Ok(theme_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                theme_menu,
                checked(state.theme == Theme::MatrixGreen),
                IDM_THEME_MATRIX,
                w!("Matrix Green"),
            );
            let _ = AppendMenuW(
                theme_menu,
                checked(state.theme == Theme::AmberTerminal),
                IDM_THEME_AMBER,
                w!("Amber Terminal"),
            );
            let _ = AppendMenuW(
                theme_menu,
                checked(state.theme == Theme::OceanCyan),
                IDM_THEME_OCEAN,
                w!("Ocean Cyan"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, theme_menu.0 as usize, w!("Switch Theme"));
        }

        // Tank Style submenu
        if let Ok(style_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                style_menu,
                checked(state.tank_style == TankStyle::FullEcosystem),
                IDM_STYLE_FULL,
                w!("Full Ecosystem"),
            );
            let _ = AppendMenuW(
                style_menu,
                checked(state.tank_style == TankStyle::ZenMinimal),
                IDM_STYLE_ZEN,
                w!("Zen Minimal (Calm && Clean)"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, style_menu.0 as usize, w!("Tank Style"));
        }

        // Fish Density submenu
        if let Ok(density_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                density_menu,
                checked(state.density == DensityPreset::Calm),
                IDM_DENSITY_CALM,
                w!("Calm (Low)"),
            );
            let _ = AppendMenuW(
                density_menu,
                checked(state.density == DensityPreset::Normal),
                IDM_DENSITY_NORMAL,
                w!("Normal (Balanced)"),
            );
            let _ = AppendMenuW(
                density_menu,
                checked(state.density == DensityPreset::Lively),
                IDM_DENSITY_LIVELY,
                w!("Lively (Dense)"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, density_menu.0 as usize, w!("Fish Density"));
        }

        // Opacity submenu
        if let Ok(opacity_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                opacity_menu,
                checked(state.opacity_pct == 50),
                IDM_OPACITY_50,
                w!("50% (Subtle)"),
            );
            let _ = AppendMenuW(
                opacity_menu,
                checked(state.opacity_pct == 75),
                IDM_OPACITY_75,
                w!("75% (Balanced)"),
            );
            let _ = AppendMenuW(
                opacity_menu,
                checked(state.opacity_pct == 100),
                IDM_OPACITY_100,
                w!("100% (Vivid)"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, opacity_menu.0 as usize, w!("Opacity"));
        }

        // Day/Night Lighting submenu
        if let Ok(dn_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                dn_menu,
                checked(state.day_night_mode == DayNightMode::Auto),
                IDM_DAYNIGHT_AUTO,
                w!("Auto (Real Time)"),
            );
            let _ = AppendMenuW(
                dn_menu,
                checked(state.day_night_mode == DayNightMode::AlwaysDay),
                IDM_DAYNIGHT_DAY,
                w!("Always Day"),
            );
            let _ = AppendMenuW(
                dn_menu,
                checked(state.day_night_mode == DayNightMode::AlwaysNight),
                IDM_DAYNIGHT_NIGHT,
                w!("Always Night (Bioluminescent)"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, dn_menu.0 as usize, w!("Day/Night Lighting"));
        }

        // Performance Mode submenu
        if let Ok(perf_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                perf_menu,
                checked(state.performance == PerformanceMode::Smooth60),
                IDM_PERF_SMOOTH,
                w!("Smooth (60 FPS + Auto-Throttle)"),
            );
            let _ = AppendMenuW(
                perf_menu,
                checked(state.performance == PerformanceMode::Eco30),
                IDM_PERF_ECO,
                w!("Eco (30 FPS - Low-End PC)"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, perf_menu.0 as usize, w!("Performance Mode"));
        }

        // Dev Companion submenu
        if let Ok(dev_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                dev_menu,
                checked(state.pomodoro_enabled),
                IDM_TOGGLE_POMODORO,
                w!("Enable Pomodoro Break Reminder"),
            );
            let _ = AppendMenuW(
                dev_menu,
                checked(state.pomodoro_minutes == 25),
                IDM_POMODORO_25,
                w!("Interval: 25 minutes"),
            );
            let _ = AppendMenuW(
                dev_menu,
                checked(state.pomodoro_minutes == 45),
                IDM_POMODORO_45,
                w!("Interval: 45 minutes"),
            );
            let _ = AppendMenuW(
                dev_menu,
                checked(state.pomodoro_minutes == 60),
                IDM_POMODORO_60,
                w!("Interval: 60 minutes"),
            );
            let _ = AppendMenuW(
                dev_menu,
                MF_STRING,
                IDM_POMODORO_RESET,
                w!("Reset Pomodoro Timer"),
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
            let _ = AppendMenuW(menu, MF_POPUP, dev_menu.0 as usize, w!("Dev Companion"));
        }

        // Display submenu
        if let Ok(display_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                display_menu,
                checked(state.display_mode == DisplayMode::AllMonitors),
                IDM_DISPLAY_ALL,
                w!("All Monitors"),
            );
            let _ = AppendMenuW(display_menu, MF_SEPARATOR, 0, PCWSTR::null());

            for (idx, mon) in state
                .monitors
                .iter()
                .take(MAX_DISPLAY_MENU_ITEMS)
                .enumerate()
            {
                let w_px = mon.work.right - mon.work.left;
                let h_px = mon.work.bottom - mon.work.top;
                let label = if mon.is_primary {
                    format!("Monitor {} (Primary {}x{})", idx + 1, w_px, h_px)
                } else {
                    format!("Monitor {} (Secondary {}x{})", idx + 1, w_px, h_px)
                };
                let wide = to_wide_null(&label);
                let _ = AppendMenuW(
                    display_menu,
                    checked(state.display_mode == DisplayMode::Single(idx)),
                    IDM_DISPLAY_BASE + idx,
                    PCWSTR(wide.as_ptr()),
                );
            }

            let _ = AppendMenuW(menu, MF_POPUP, display_menu.0 as usize, w!("Display"));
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
        let _ = SetForegroundWindow(state.controller_hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            Some(0),
            state.controller_hwnd,
            None,
        );
        let _ = PostMessageW(Some(state.controller_hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        for surface in &state.surfaces {
            surface.pin_to_bottom();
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
        let mut mask_bits = [0xFFu8; 32 * 4];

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
