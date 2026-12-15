//! ASCII Aquarium Desktop Overlay — Native Windows Entrypoint.
//!
//! Usage:
//! - Launch overlay:        `ascii-aquarium.exe [--theme matrix|amber|ocean]`
//! - Send webhook alert:    `ascii-aquarium.exe --send "cargo build done"`

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aquarium;
mod ipc;
#[cfg(windows)]
mod window;

use crate::aquarium::Theme;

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
    let mut initial_theme = Theme::OceanCyan;
    let mut initial_alert: Option<String> = None;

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
                        initial_theme = parsed;
                    }
                    i += 1;
                }
            }
            "--welcome" => {
                if let Some(val) = args.get(i + 1) {
                    initial_alert = Some(val.clone());
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    #[cfg(windows)]
    {
        if let Err(err) = window::run_overlay(initial_theme, initial_alert) {
            eprintln!("Overlay initialization failed: {err}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (initial_theme, initial_alert);
        eprintln!("ascii-aquarium overlay runs on Windows (Win32 API). Run `cargo test` for simulation tests.");
    }
}
