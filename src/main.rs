//! ASCII Aquarium Desktop Overlay — Native Windows Entrypoint.
//!
//! Usage:
//! - Launch overlay:        `ascii-aquarium.exe [--theme matrix|amber|ocean] [--eco]`
//! - Send webhook alert:    `ascii-aquarium.exe --send "ok: cargo build done"`
//!                          `ascii-aquarium.exe --send "err: tests failed"`
//!                          `ascii-aquarium.exe --send "break: rest your eyes"`
//! - Render visual check:   `ascii-aquarium.exe --snapshot out.bmp [--mode day|night|celebrate|error]`

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aquarium;
mod config;
mod ipc;
mod jellyfish;
mod sharks;
mod species;
mod wildlife;
#[cfg(windows)]
mod window;

use crate::aquarium::Theme;
use crate::config::PerformanceMode;

fn parse_theme(value: &str) -> Option<Theme> {
    match value.to_ascii_lowercase().as_str() {
        "matrix" | "green" | "matrix-green" => Some(Theme::MatrixGreen),
        "amber" | "terminal" | "amber-terminal" => Some(Theme::AmberTerminal),
        "ocean" | "cyan" | "ocean-cyan" => Some(Theme::OceanCyan),
        _ => None,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut theme_override: Option<Theme> = None;
    let mut perf_override: Option<PerformanceMode> = None;
    let mut initial_alert: Option<String> = None;
    let mut snapshot_path: Option<String> = None;
    let mut snapshot_mode = String::from("day");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--send" | "--alert" | "-m" => {
                let message = args[i + 1..].join(" ");
                if let Err(err) = ipc::send_alert(&message) {
                    eprintln!("Failed to send alert: {err}");
                    std::process::exit(1);
                }
                return;
            }
            "--theme" | "-t" => {
                if let Some(val) = args.get(i + 1) {
                    if let Some(parsed) = parse_theme(val) {
                        theme_override = Some(parsed);
                    }
                    i += 1;
                }
            }
            "--eco" => {
                perf_override = Some(PerformanceMode::Eco30);
            }
            "--smooth" => {
                perf_override = Some(PerformanceMode::Smooth60);
            }
            "--welcome" => {
                if let Some(val) = args.get(i + 1) {
                    initial_alert = Some(val.clone());
                    i += 1;
                }
            }
            "--snapshot" => {
                if let Some(val) = args.get(i + 1) {
                    snapshot_path = Some(val.clone());
                    i += 1;
                }
            }
            "--mode" => {
                if let Some(val) = args.get(i + 1) {
                    snapshot_mode = val.to_ascii_lowercase();
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    #[cfg(windows)]
    {
        if let Some(out_path) = snapshot_path {
            let theme = theme_override.unwrap_or(Theme::OceanCyan);
            if let Err(err) = window::render_snapshot_bmp(&out_path, theme, &snapshot_mode) {
                eprintln!("Snapshot failed: {err}");
                std::process::exit(1);
            }
            return;
        }

        if let Err(err) = window::run_overlay(theme_override, perf_override, initial_alert) {
            eprintln!("Overlay initialization failed: {err}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (theme_override, perf_override, initial_alert, snapshot_path, snapshot_mode);
        eprintln!("ascii-aquarium overlay runs on Windows (Win32 API). Run `cargo test` for simulation tests.");
    }
}
