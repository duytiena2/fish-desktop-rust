//! Native Win32 layered overlay controller, multi-monitor surfaces, auto-throttle & event loop.
//!
//! Modular layout:
//! - `atlas`: 5-scale GDI monospace `GlyphAtlasSet` with O(1) `HashMap` Unicode cache
//! - `canvas`: 32-bit premultiplied DIBSection canvas with coalesced dirty-rect clearing & hardware opacity
//! - `occlusion`: per-monitor occlusion & lock-screen/fullscreen detection for auto-throttling
//! - `hook`: dynamic low-level desktop click hook (`WH_MOUSE_LL`)
//! - `tray`: system tray icon, dynamic tooltip & context menu
//! - `snapshot`: headless BMP visual-regression renderer

#![cfg(windows)]

mod atlas;
mod canvas;
mod hook;
mod occlusion;
mod snapshot;
mod tray;

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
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
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IsWindow, KillTimer, LoadCursorW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SystemParametersInfoW, TranslateMessage, GWLP_USERDATA, GWL_EXSTYLE, HWND_BOTTOM,
    IDC_ARROW, MA_NOACTIVATE, MONITORINFOF_PRIMARY, MSG, SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WINDOWPOS, WM_APP, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_ENDSESSION,
    WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_NCDESTROY,
    WM_QUERYENDSESSION, WM_RBUTTONUP, WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

pub use snapshot::render_snapshot_bmp;

use atlas::GlyphAtlasSet;
use canvas::LayeredCanvas;
use hook::{
    is_desktop_background_point, set_desktop_click_hook_enabled, uninstall_desktop_click_hook,
};
use occlusion::detect_surface_occlusion;
use tray::*;

use crate::aquarium::{Aquarium, DayNightMode, DensityPreset, TankStyle, Theme, ViewportRect};
use crate::config::{
    autostart, clamp_opacity_pct, normalize_pomodoro_minutes, AppConfig, PerformanceMode,
};
use crate::ipc::{IpcMessage, IpcServer};
use crate::sharks::{SharkMode, SharkVariant};

const TIMER_FRAME_ID: usize = 1;
const HOTKEY_FEED_ID: i32 = 1;
const HOTKEY_PAUSE_ID: i32 = 2;
const THROTTLE_TIMER_MS: u32 = 500;
const WM_TRAYICON: u32 = WM_APP + 1;
pub(super) const WM_DESKTOP_CLICK_FEED: u32 = WM_APP + 2;

const CONTROLLER_CLASS: PCWSTR = w!("AsciiAquariumController");
const SURFACE_CLASS: PCWSTR = w!("AsciiAquariumSurface");

/// Desired frame interval in milliseconds based on performance mode & optional `ASCII_AQUARIUM_FPS`.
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

/// One desktop-level layered viewport window per active monitor (sharing the unified `Aquarium`).
struct OverlaySurface {
    hwnd: HWND,
    work: RECT,
    canvas: LayeredCanvas,
    occluded: bool,
}

impl OverlaySurface {
    fn new(
        hinstance: HINSTANCE,
        desktop_owner: Option<HWND>,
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

            Ok(Self {
                hwnd,
                work,
                canvas,
                occluded: false,
            })
        }
    }

    pub fn pin_to_bottom(&self) {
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
    density: DensityPreset,
    opacity_pct: u8,
    performance: PerformanceMode,
    day_night_mode: DayNightMode,
    pomodoro_enabled: bool,
    pomodoro_minutes: u32,
    ipc: IpcServer,
    tray: TrayIcon,
    ghost_mode: bool,
    paused: bool,
    all_occluded: bool,
    click_desktop_to_feed: bool,
    cursor_interact: bool,
    predator_enabled: bool,
    jellyfish_enabled: bool,
    caustics_enabled: bool,
    shark_mode: SharkMode,
    smoothed_dt: f32,
    tick_counter: u32,
    last_tick: Instant,
    last_saved_meals: u64,
    active_timer_ms: u32,
    taskbar_created_msg: u32,
}

impl AppState {
    fn save_config(&mut self) {
        let meals = self.aquarium.total_meals_fed();
        self.last_saved_meals = meals;
        let cfg = AppConfig {
            theme: self.theme,
            tank_style: self.tank_style,
            density: self.density,
            opacity_pct: self.opacity_pct,
            performance: self.performance,
            ghost_mode: self.ghost_mode,
            click_desktop_to_feed: self.click_desktop_to_feed,
            cursor_interact: self.cursor_interact,
            predator_enabled: self.predator_enabled,
            jellyfish_enabled: self.jellyfish_enabled,
            caustics_enabled: self.caustics_enabled,
            shark_mode: self.shark_mode,
            day_night_mode: self.day_night_mode,
            pomodoro_enabled: self.pomodoro_enabled,
            pomodoro_minutes: self.pomodoro_minutes,
            single_monitor_idx: match self.display_mode {
                DisplayMode::AllMonitors => None,
                DisplayMode::Single(idx) => Some(idx),
            },
            total_meals_fed: meals,
        };
        cfg.save();
    }

    fn update_tooltip(&self) {
        let tip = format_tray_tooltip(self);
        self.tray.update_tooltip(&tip);
    }

    fn sync_mouse_hook(&self) {
        let want_hook = self.click_desktop_to_feed && self.ghost_mode && !self.paused;
        unsafe {
            set_desktop_click_hook_enabled(self.controller_hwnd, want_hook);
        }
    }

    fn apply_timer_rate(&mut self) {
        let desired = if self.paused || self.all_occluded {
            THROTTLE_TIMER_MS
        } else {
            frame_interval_ms(self.performance)
        };
        if self.active_timer_ms != desired {
            self.active_timer_ms = desired;
            unsafe {
                let _ = SetTimer(Some(self.controller_hwnd), TIMER_FRAME_ID, desired, None);
            }
        }
    }

    fn refresh_dpi_if_changed(&mut self) {
        let current_dpi = unsafe { GetDpiForSystem() }.max(96);
        if current_dpi != self.atlases.dpi {
            if let Ok(new_atlases) = GlyphAtlasSet::new(current_dpi) {
                self.atlases = new_atlases;
                self.aquarium
                    .set_mid_cell_width(self.atlases.mid_cell_width());
                for surface in &mut self.surfaces {
                    surface.canvas.force_full_update = true;
                }
            }
        }
    }

    fn rebuild_surfaces(&mut self, initial_alert: Option<&str>, self_ptr: *mut AppState) {
        self.refresh_dpi_if_changed();
        self.surfaces.clear();
        self.monitors = enumerate_monitors();
        self.desktop_owner = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()).ok() };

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

        let mut active_viewports = Vec::with_capacity(selected_indices.len());
        for mon_idx in selected_indices {
            let mon = self.monitors[mon_idx];
            if let Ok(surface) = OverlaySurface::new(
                self.hinstance,
                self.desktop_owner,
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
        self.aquarium.set_density(self.density);
        self.aquarium.set_day_night_mode(self.day_night_mode);
        self.aquarium.set_local_hour(current_local_hour_f32());
        self.aquarium.set_predator_enabled(self.predator_enabled);
        self.aquarium.set_jellyfish_enabled(self.jellyfish_enabled);
        self.aquarium.set_caustics_enabled(self.caustics_enabled);
        if self.aquarium.shark_mode() != self.shark_mode {
            self.aquarium.set_shark_mode(self.shark_mode);
        }
        self.aquarium.set_cursor_interact(self.cursor_interact);
        self.aquarium.set_pomodoro_minutes(self.pomodoro_minutes);
        self.aquarium.set_pomodoro_enabled(self.pomodoro_enabled);
        self.aquarium
            .set_mid_cell_width(self.atlases.mid_cell_width());
        if let Some(alert) = initial_alert {
            self.aquarium.push_alert(alert);
        }
        if self.paused {
            for surface in &mut self.surfaces {
                surface.canvas.present_blank(surface.hwnd, surface.work);
            }
        } else {
            self.render_all();
        }
    }

    fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        self.sync_mouse_hook();
        self.apply_timer_rate();
        if paused {
            for surface in &mut self.surfaces {
                surface.canvas.present_blank(surface.hwnd, surface.work);
            }
        } else {
            self.last_tick = Instant::now();
            for surface in &mut self.surfaces {
                surface.canvas.force_full_update = true;
            }
            self.render_all();
        }
        self.update_tooltip();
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
        self.sync_mouse_hook();
        self.update_tooltip();
        if !self.paused {
            self.render_all();
        }
    }

    fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.aquarium.set_theme(theme);
        for surface in &mut self.surfaces {
            surface.canvas.force_full_update = true;
        }
        self.update_tooltip();
        self.save_config();
    }

    fn set_opacity(&mut self, pct: u8) {
        let clamped = clamp_opacity_pct(pct);
        self.opacity_pct = clamped;
        for surface in &mut self.surfaces {
            surface.canvas.force_full_update = true;
        }
        if !self.paused {
            self.render_all();
        }
        self.save_config();
    }

    fn set_density(&mut self, density: DensityPreset) {
        self.density = density;
        self.aquarium.set_density(density);
        for surface in &mut self.surfaces {
            surface.canvas.force_full_update = true;
        }
        self.save_config();
    }

    fn handle_ipc_command(&mut self, raw_cmd: &str) {
        let lower = raw_cmd.trim().to_ascii_lowercase();
        let (verb, arg) = match lower.split_once(':') {
            Some((v, a)) => (v.trim(), Some(a.trim())),
            None => (lower.as_str(), None),
        };
        match (verb, arg) {
            ("feed", _) => self.aquarium.drop_food_from_top(),
            ("pause", _) | ("hide", _) => self.set_paused(true),
            ("resume", _) | ("show", _) => self.set_paused(false),
            ("toggle-pause", _) | ("toggle", _) => self.set_paused(!self.paused),
            ("spawn", _) => self.aquarium.spawn_random_fish(),
            ("shiny", _) => self.aquarium.spawn_shiny_fish(),
            ("shark", _) => {
                self.predator_enabled = true;
                self.aquarium.cycle_shark_variant();
                self.shark_mode = self.aquarium.shark_mode();
                self.save_config();
            }
            ("theme", Some("matrix" | "green")) => self.set_theme(Theme::MatrixGreen),
            ("theme", Some("amber" | "terminal")) => self.set_theme(Theme::AmberTerminal),
            ("theme", Some("ocean" | "cyan")) => self.set_theme(Theme::OceanCyan),
            ("style", Some("full" | "ecosystem")) => {
                self.tank_style = TankStyle::FullEcosystem;
                self.aquarium.set_tank_style(self.tank_style);
                for s in &mut self.surfaces {
                    s.canvas.force_full_update = true;
                }
                self.save_config();
            }
            ("style", Some("zen" | "minimal")) => {
                self.tank_style = TankStyle::ZenMinimal;
                self.aquarium.set_tank_style(self.tank_style);
                for s in &mut self.surfaces {
                    s.canvas.force_full_update = true;
                }
                self.save_config();
            }
            ("opacity", Some(val)) => {
                if let Ok(n) = val.parse::<u8>() {
                    self.set_opacity(n);
                }
            }
            ("density", Some(val)) => {
                if let Some(d) = DensityPreset::parse(val) {
                    self.set_density(d);
                }
            }
            ("pomodoro", Some("reset")) => self.aquarium.reset_pomodoro(),
            ("pomodoro", Some("on")) => {
                self.pomodoro_enabled = true;
                self.aquarium.set_pomodoro_enabled(true);
                self.save_config();
            }
            ("pomodoro", Some("off")) => {
                self.pomodoro_enabled = false;
                self.aquarium.set_pomodoro_enabled(false);
                self.save_config();
            }
            _ => {}
        }
    }

    fn handle_command(&mut self, cmd_id: usize, self_ptr: *mut AppState) {
        match cmd_id {
            IDM_TOGGLE_PAUSE => self.set_paused(!self.paused),
            IDM_TOGGLE_GHOST => {
                self.set_ghost_mode(!self.ghost_mode);
                self.save_config();
            }
            IDM_TOGGLE_CLICK_FEED => {
                self.click_desktop_to_feed = !self.click_desktop_to_feed;
                self.sync_mouse_hook();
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
            IDM_TOGGLE_JELLYFISH => {
                self.jellyfish_enabled = !self.jellyfish_enabled;
                self.aquarium.set_jellyfish_enabled(self.jellyfish_enabled);
                self.save_config();
            }
            IDM_TOGGLE_CAUSTICS => {
                self.caustics_enabled = !self.caustics_enabled;
                self.aquarium.set_caustics_enabled(self.caustics_enabled);
                self.save_config();
            }
            IDM_SHARK_CYCLE => {
                self.predator_enabled = true;
                self.aquarium.cycle_shark_variant();
                self.shark_mode = self.aquarium.shark_mode();
                self.save_config();
            }
            IDM_SHARK_SPAWN_EXTRA => {
                self.predator_enabled = true;
                self.aquarium.spawn_extra_shark();
                self.save_config();
            }
            IDM_SHARK_MODE_MIXED => {
                self.shark_mode = SharkMode::Mixed;
                self.aquarium.set_shark_mode(self.shark_mode);
                self.save_config();
            }
            IDM_SHARK_MODE_WHITE => {
                self.shark_mode = SharkMode::Single(SharkVariant::GreatWhite);
                self.aquarium.set_shark_mode(self.shark_mode);
                self.save_config();
            }
            IDM_SHARK_MODE_HAMMER => {
                self.shark_mode = SharkMode::Single(SharkVariant::Hammerhead);
                self.aquarium.set_shark_mode(self.shark_mode);
                self.save_config();
            }
            IDM_SHARK_MODE_TIGER => {
                self.shark_mode = SharkMode::Single(SharkVariant::TigerShark);
                self.aquarium.set_shark_mode(self.shark_mode);
                self.save_config();
            }
            IDM_SHARK_MODE_MAKO => {
                self.shark_mode = SharkMode::Single(SharkVariant::BlueMako);
                self.aquarium.set_shark_mode(self.shark_mode);
                self.save_config();
            }
            IDM_SHARK_MODE_ABYSSAL => {
                self.shark_mode = SharkMode::Single(SharkVariant::AbyssalNeon);
                self.aquarium.set_shark_mode(self.shark_mode);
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
            IDM_DENSITY_CALM => self.set_density(DensityPreset::Calm),
            IDM_DENSITY_NORMAL => self.set_density(DensityPreset::Normal),
            IDM_DENSITY_LIVELY => self.set_density(DensityPreset::Lively),
            IDM_OPACITY_50 => self.set_opacity(50),
            IDM_OPACITY_75 => self.set_opacity(75),
            IDM_OPACITY_100 => self.set_opacity(100),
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
                self.update_tooltip();
                self.save_config();
            }
            IDM_PERF_ECO => {
                self.performance = PerformanceMode::Eco30;
                self.apply_timer_rate();
                self.update_tooltip();
                self.save_config();
            }
            IDM_TOGGLE_POMODORO => {
                self.pomodoro_enabled = !self.pomodoro_enabled;
                self.aquarium.set_pomodoro_enabled(self.pomodoro_enabled);
                self.save_config();
            }
            IDM_POMODORO_25 => {
                self.pomodoro_minutes = 25;
                self.aquarium.set_pomodoro_minutes(25);
                self.save_config();
            }
            IDM_POMODORO_45 => {
                self.pomodoro_minutes = 45;
                self.aquarium.set_pomodoro_minutes(45);
                self.save_config();
            }
            IDM_POMODORO_60 => {
                self.pomodoro_minutes = 60;
                self.aquarium.set_pomodoro_minutes(60);
                self.save_config();
            }
            IDM_POMODORO_RESET => {
                self.aquarium.reset_pomodoro();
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

    fn refresh_occlusion(&mut self) {
        if self.surfaces.is_empty() {
            return;
        }
        let hwnds: Vec<HWND> = self.surfaces.iter().map(|s| s.hwnd).collect();
        let works: Vec<RECT> = self.surfaces.iter().map(|s| s.work).collect();
        let occ = detect_surface_occlusion(&hwnds, &works);
        let mut all_hidden = true;
        for (surface, &is_occ) in self.surfaces.iter_mut().zip(occ.iter()) {
            if surface.occluded && !is_occ {
                surface.canvas.force_full_update = true;
            }
            surface.occluded = is_occ;
            if !is_occ {
                all_hidden = false;
            }
        }
        if self.all_occluded != all_hidden {
            self.all_occluded = all_hidden;
            self.apply_timer_rate();
            self.update_tooltip();
            if !all_hidden {
                self.last_tick = Instant::now();
            }
        }
    }

    fn drain_ipc_messages(&mut self) {
        let mut pending = Vec::new();
        self.ipc.drain_messages(|msg| pending.push(msg));
        for msg in pending {
            match msg {
                IpcMessage::Alert(text) => self.aquarium.push_alert(text),
                IpcMessage::Command(cmd) => self.handle_ipc_command(&cmd),
            }
        }
    }

    fn on_tick(&mut self) {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_tick).as_secs_f32();

        self.drain_ipc_messages();

        // While paused, only tick Pomodoro/IPC on the slow 500ms timer
        if self.paused {
            self.last_tick = now;
            self.aquarium.tick_background_timers(raw_dt);
            return;
        }

        // Check per-monitor occlusion roughly twice per second (or every wake tick while throttled)
        let occ_interval = if self.all_occluded {
            1
        } else if self.performance == PerformanceMode::Eco30 {
            15
        } else {
            30
        };
        if self.tick_counter.is_multiple_of(occ_interval) {
            self.refresh_occlusion();
        }

        if self.all_occluded {
            self.last_tick = now;
            self.tick_counter = self.tick_counter.wrapping_add(1);
            self.aquarium.tick_background_timers(raw_dt);
            return;
        }

        // Frame pacing guard: skip redundant queued WM_TIMER ticks firing back-to-back (< 8ms)
        if raw_dt < 0.008 {
            return;
        }
        self.last_tick = now;
        self.tick_counter = self.tick_counter.wrapping_add(1);

        // Poll desktop cursor gently every 6 frames (~10 Hz)
        if self.cursor_interact && self.tick_counter.is_multiple_of(6) {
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

        if self.tick_counter.is_multiple_of(240) {
            self.aquarium.set_local_hour(current_local_hour_f32());
            // Persist cozy meal counter periodically so abrupt power-offs don't lose progress
            if self.aquarium.total_meals_fed() != self.last_saved_meals {
                self.save_config();
            }
        }

        let clamped_dt = raw_dt.clamp(0.008, 0.034);
        self.smoothed_dt = self.smoothed_dt * 0.78 + clamped_dt * 0.22;
        self.aquarium.update(self.smoothed_dt);
        self.render_all();
    }

    fn render_all(&mut self) {
        for surface in &mut self.surfaces {
            if surface.occluded {
                continue;
            }
            surface.canvas.render_and_present(
                surface.hwnd,
                surface.work,
                &self.aquarium,
                &mut self.atlases,
                self.ghost_mode,
                self.opacity_pct,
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
        let initial_opacity = clamp_opacity_pct(cfg.opacity_pct);
        let initial_pomo_mins = normalize_pomodoro_minutes(cfg.pomodoro_minutes);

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
        aquarium.set_density(cfg.density);
        aquarium.set_day_night_mode(cfg.day_night_mode);
        aquarium.set_local_hour(current_local_hour_f32());
        aquarium.set_cursor_interact(cfg.cursor_interact);
        aquarium.set_predator_enabled(cfg.predator_enabled);
        aquarium.set_jellyfish_enabled(cfg.jellyfish_enabled);
        aquarium.set_caustics_enabled(cfg.caustics_enabled);
        aquarium.set_shark_mode(cfg.shark_mode);
        aquarium.set_pomodoro_minutes(initial_pomo_mins);
        aquarium.set_pomodoro_enabled(cfg.pomodoro_enabled);
        aquarium.set_total_meals_fed(cfg.total_meals_fed);
        aquarium.set_mid_cell_width(atlases.mid_cell_width());

        let ipc = IpcServer::start();
        let initial_tip = format!(
            "ASCII Aquarium | {} · {} FPS ({})",
            initial_theme.display_name(),
            initial_perf.target_fps(),
            if cfg.ghost_mode { "Ghost" } else { "Feeding" }
        );
        let tray = TrayIcon::new(controller_hwnd, &initial_tip);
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
            density: cfg.density,
            opacity_pct: initial_opacity,
            performance: initial_perf,
            day_night_mode: cfg.day_night_mode,
            pomodoro_enabled: cfg.pomodoro_enabled,
            pomodoro_minutes: initial_pomo_mins,
            ipc,
            tray,
            ghost_mode: cfg.ghost_mode,
            paused: false,
            all_occluded: false,
            click_desktop_to_feed: cfg.click_desktop_to_feed,
            cursor_interact: cfg.cursor_interact,
            predator_enabled: cfg.predator_enabled,
            jellyfish_enabled: cfg.jellyfish_enabled,
            caustics_enabled: cfg.caustics_enabled,
            shark_mode: cfg.shark_mode,
            smoothed_dt: 1.0 / (initial_perf.target_fps() as f32),
            tick_counter: 0,
            last_tick: Instant::now(),
            last_saved_meals: cfg.total_meals_fed,
            active_timer_ms: 0,
            taskbar_created_msg,
        });

        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(controller_hwnd, GWLP_USERDATA, state_ptr as isize);

        (*state_ptr).rebuild_surfaces(initial_alert.as_deref(), state_ptr);
        (*state_ptr).sync_mouse_hook();

        let _ = RegisterHotKey(
            Some(controller_hwnd),
            HOTKEY_FEED_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'F' as u32,
        );
        let _ = RegisterHotKey(
            Some(controller_hwnd),
            HOTKEY_PAUSE_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'P' as u32,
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
        let tip = format_tray_tooltip(state);
        state.tray.register(&tip);
        // Explorer.exe restarted: re-acquire Progman owner and rebuild any closed surfaces
        let new_progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok();
        let any_surface_dead = state
            .surfaces
            .iter()
            .any(|s| !IsWindow(Some(s.hwnd)).as_bool());
        if new_progman != state.desktop_owner || any_surface_dead {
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
                WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(state),
                WM_LBUTTONDBLCLK => {
                    state.set_ghost_mode(!state.ghost_mode);
                    state.save_config();
                }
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
            if !state.paused {
                state.feed_at_cursor(4);
            }
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_PAUSE_ID => {
            state.set_paused(!state.paused);
            LRESULT(0)
        }
        WM_DESKTOP_CLICK_FEED => {
            if state.click_desktop_to_feed && state.ghost_mode && !state.paused {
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
        WM_QUERYENDSESSION => {
            state.save_config();
            LRESULT(1)
        }
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                state.save_config();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            state.save_config();
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            uninstall_desktop_click_hook();
            let _ = KillTimer(Some(hwnd), TIMER_FRAME_ID);
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_FEED_ID);
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PAUSE_ID);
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
            if !state.ghost_mode && !state.paused {
                state.feed_at_cursor(3);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if !state.ghost_mode {
                state.set_ghost_mode(true);
                state.save_config();
            }
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGING => {
            if lparam.0 != 0 {
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_BOTTOM;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            state.save_config();
            let _ = DestroyWindow(state.controller_hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
