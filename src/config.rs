//! Lightweight zero-dependency persistence (`%APPDATA%\AsciiAquarium\config.ini`)
//! with atomic save and Windows Run-key auto-start management.

#![cfg_attr(not(windows), allow(dead_code))]

use std::fs;
use std::path::{Path, PathBuf};

use crate::aquarium::{DayNightMode, DensityPreset, TankStyle, Theme};
use crate::sharks::SharkMode;

/// FPS budget preset selectable from the tray menu (friendly for low-end PCs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerformanceMode {
    /// Smooth 60 FPS animation (auto-throttled when desktop is fully occluded).
    Smooth60,
    /// Power-saving 30 FPS for low-end / battery-constrained machines.
    Eco30,
}

impl PerformanceMode {
    pub fn target_fps(self) -> u32 {
        match self {
            PerformanceMode::Smooth60 => 60,
            PerformanceMode::Eco30 => 30,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            PerformanceMode::Smooth60 => "smooth",
            PerformanceMode::Eco30 => "eco",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "smooth" | "60" | "high" => Some(PerformanceMode::Smooth60),
            "eco" | "30" | "low" => Some(PerformanceMode::Eco30),
            _ => None,
        }
    }
}

/// Normalize opacity percentage to one of the supported presets (`50`, `75`, `100`).
pub fn clamp_opacity_pct(val: u8) -> u8 {
    if val <= 62 {
        50
    } else if val <= 87 {
        75
    } else {
        100
    }
}

/// Normalize Pomodoro duration in minutes to supported preset (`25`, `45`, `60`).
pub fn normalize_pomodoro_minutes(mins: u32) -> u32 {
    if mins <= 35 {
        25
    } else if mins <= 52 {
        45
    } else {
        60
    }
}

/// Persisted user preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub theme: Theme,
    pub tank_style: TankStyle,
    pub density: DensityPreset,
    pub opacity_pct: u8,
    pub performance: PerformanceMode,
    pub ghost_mode: bool,
    pub click_desktop_to_feed: bool,
    pub cursor_interact: bool,
    pub predator_enabled: bool,
    pub jellyfish_enabled: bool,
    pub caustics_enabled: bool,
    pub shark_mode: SharkMode,
    pub day_night_mode: DayNightMode,
    pub pomodoro_enabled: bool,
    pub pomodoro_minutes: u32,
    /// `None` = All Monitors, `Some(idx)` = single monitor index.
    pub single_monitor_idx: Option<usize>,
    /// Lifetime count of food pellets eaten (cozy stat).
    pub total_meals_fed: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: Theme::OceanCyan,
            tank_style: TankStyle::FullEcosystem,
            density: DensityPreset::Normal,
            opacity_pct: 100,
            performance: PerformanceMode::Smooth60,
            ghost_mode: true,
            click_desktop_to_feed: true,
            cursor_interact: true,
            predator_enabled: true,
            jellyfish_enabled: true,
            caustics_enabled: true,
            shark_mode: SharkMode::Mixed,
            day_night_mode: DayNightMode::Auto,
            pomodoro_enabled: false,
            pomodoro_minutes: 45,
            single_monitor_idx: None,
            total_meals_fed: 0,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("AsciiAquarium").join("config.ini"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(content) => Self::parse_ini(&content),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        let _ = self.save_to_path(&path);
    }

    /// Atomically persist config via a sibling temporary file + rename so crashes never truncate `config.ini`.
    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp_path = path.with_extension("ini.tmp");
        let content = self.to_ini();
        fs::write(&tmp_path, &content)?;
        if fs::rename(&tmp_path, path).is_err() {
            // Fallback on filesystems where rename over existing fails
            let _ = fs::remove_file(path);
            if let Err(err) = fs::rename(&tmp_path, path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(err);
            }
        }
        Ok(())
    }

    pub fn to_ini(&self) -> String {
        let theme_str = match self.theme {
            Theme::MatrixGreen => "matrix",
            Theme::AmberTerminal => "amber",
            Theme::OceanCyan => "ocean",
        };
        let dn_str = match self.day_night_mode {
            DayNightMode::Auto => "auto",
            DayNightMode::AlwaysDay => "day",
            DayNightMode::AlwaysNight => "night",
        };
        let disp_str = match self.single_monitor_idx {
            None => "all".to_string(),
            Some(i) => i.to_string(),
        };
        format!(
            "theme={}\ntank_style={}\ndensity={}\nopacity={}\nperformance={}\nghost_mode={}\nclick_desktop_to_feed={}\ncursor_interact={}\npredator_enabled={}\njellyfish_enabled={}\ncaustics_enabled={}\nshark_mode={}\nday_night_mode={}\npomodoro_enabled={}\npomodoro_minutes={}\ndisplay={}\ntotal_meals_fed={}\n",
            theme_str,
            self.tank_style.as_str(),
            self.density.as_str(),
            clamp_opacity_pct(self.opacity_pct),
            self.performance.as_str(),
            self.ghost_mode,
            self.click_desktop_to_feed,
            self.cursor_interact,
            self.predator_enabled,
            self.jellyfish_enabled,
            self.caustics_enabled,
            self.shark_mode.as_str(),
            dn_str,
            self.pomodoro_enabled,
            normalize_pomodoro_minutes(self.pomodoro_minutes),
            disp_str,
            self.total_meals_fed,
        )
    }

    pub fn parse_ini(raw: &str) -> Self {
        let mut cfg = Self::default();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            let Some((k, v)) = trimmed.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "theme" => match val.to_ascii_lowercase().as_str() {
                    "matrix" | "green" => cfg.theme = Theme::MatrixGreen,
                    "amber" | "terminal" => cfg.theme = Theme::AmberTerminal,
                    "ocean" | "cyan" => cfg.theme = Theme::OceanCyan,
                    _ => {}
                },
                "tank_style" => {
                    if let Some(style) = TankStyle::parse(val) {
                        cfg.tank_style = style;
                    }
                }
                "density" => {
                    if let Some(d) = DensityPreset::parse(val) {
                        cfg.density = d;
                    }
                }
                "opacity" => {
                    if let Ok(n) = val.parse::<u8>() {
                        cfg.opacity_pct = clamp_opacity_pct(n);
                    }
                }
                "performance" => {
                    if let Some(p) = PerformanceMode::parse(val) {
                        cfg.performance = p;
                    }
                }
                "ghost_mode" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.ghost_mode = b;
                    }
                }
                "click_desktop_to_feed" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.click_desktop_to_feed = b;
                    }
                }
                "cursor_interact" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.cursor_interact = b;
                    }
                }
                "predator_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.predator_enabled = b;
                    }
                }
                "jellyfish_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.jellyfish_enabled = b;
                    }
                }
                "caustics_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.caustics_enabled = b;
                    }
                }
                "shark_mode" => {
                    if let Some(mode) = SharkMode::parse(val) {
                        cfg.shark_mode = mode;
                    }
                }
                "day_night_mode" => match val.to_ascii_lowercase().as_str() {
                    "auto" => cfg.day_night_mode = DayNightMode::Auto,
                    "day" => cfg.day_night_mode = DayNightMode::AlwaysDay,
                    "night" => cfg.day_night_mode = DayNightMode::AlwaysNight,
                    _ => {}
                },
                "pomodoro_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.pomodoro_enabled = b;
                    }
                }
                "pomodoro_minutes" => {
                    if let Ok(m) = val.parse::<u32>() {
                        cfg.pomodoro_minutes = normalize_pomodoro_minutes(m);
                    }
                }
                "display" => {
                    if val.eq_ignore_ascii_case("all") {
                        cfg.single_monitor_idx = None;
                    } else if let Ok(idx) = val.parse::<usize>() {
                        cfg.single_monitor_idx = Some(idx);
                    }
                }
                "total_meals_fed" => {
                    if let Ok(n) = val.parse::<u64>() {
                        cfg.total_meals_fed = n;
                    }
                }
                _ => {}
            }
        }
        cfg
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Windows Registry HKCU Run-key auto-start helpers.
#[cfg(windows)]
pub mod autostart {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
    };

    const RUN_SUBKEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const VALUE_NAME: PCWSTR = w!("AsciiAquarium");

    pub fn is_enabled() -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                RUN_SUBKEY,
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let mut size = 0u32;
            let exists = RegQueryValueExW(hkey, VALUE_NAME, None, None, None, Some(&mut size))
                .is_ok()
                && size > 2;
            let _ = RegCloseKey(hkey);
            exists
        }
    }

    pub fn set_enabled(enable: bool) -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                RUN_SUBKEY,
                Some(0),
                KEY_SET_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let ok = if enable {
                if let Ok(exe_path) = std::env::current_exe() {
                    let cmd = format!("\"{}\"", exe_path.display());
                    let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                    let bytes = std::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * std::mem::size_of::<u16>(),
                    );
                    RegSetValueExW(hkey, VALUE_NAME, Some(0), REG_SZ, Some(bytes)).is_ok()
                } else {
                    false
                }
            } else {
                RegDeleteValueW(hkey, VALUE_NAME).is_ok()
            };
            let _ = RegCloseKey(hkey);
            ok
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_roundtrip_preserves_all_fields() {
        let orig = AppConfig {
            theme: Theme::AmberTerminal,
            tank_style: TankStyle::ZenMinimal,
            density: DensityPreset::Lively,
            opacity_pct: 75,
            performance: PerformanceMode::Eco30,
            ghost_mode: false,
            click_desktop_to_feed: false,
            cursor_interact: true,
            predator_enabled: false,
            jellyfish_enabled: false,
            caustics_enabled: false,
            shark_mode: SharkMode::Single(crate::sharks::SharkVariant::Hammerhead),
            day_night_mode: DayNightMode::AlwaysNight,
            pomodoro_enabled: true,
            pomodoro_minutes: 25,
            single_monitor_idx: Some(1),
            total_meals_fed: 42,
        };
        let raw = orig.to_ini();
        let parsed = AppConfig::parse_ini(&raw);
        assert_eq!(orig, parsed);
    }

    #[test]
    fn atomic_save_writes_and_replaces_cleanly() {
        let tmp_dir = std::env::temp_dir().join("ascii_aquarium_config_test");
        let path = tmp_dir.join("config.ini");
        let cfg1 = AppConfig {
            opacity_pct: 50,
            total_meals_fed: 11,
            ..AppConfig::default()
        };
        cfg1.save_to_path(&path).expect("initial save succeeds");
        let loaded1 = AppConfig::parse_ini(&fs::read_to_string(&path).unwrap());
        assert_eq!(loaded1.opacity_pct, 50);
        assert_eq!(loaded1.total_meals_fed, 11);

        let cfg2 = AppConfig {
            opacity_pct: 75,
            total_meals_fed: 99,
            ..AppConfig::default()
        };
        cfg2.save_to_path(&path).expect("overwrite save succeeds");
        let loaded2 = AppConfig::parse_ini(&fs::read_to_string(&path).unwrap());
        assert_eq!(loaded2.opacity_pct, 75);
        assert_eq!(loaded2.total_meals_fed, 99);
        assert!(!path.with_extension("ini.tmp").exists());

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
