//! ASCII Aquarium Desktop Overlay — Native Windows Entrypoint.
//!
//! Usage:
//! - Launch overlay: `ascii-aquarium.exe [--theme matrix|amber|ocean] [--eco|--smooth]`
//! - Send webhook alert: `ascii-aquarium.exe --send "ok: cargo build done"`
//!   (`err: tests failed`, `break: rest your eyes`)
//! - Remote command: `ascii-aquarium.exe --cmd feed` (`pause`, `resume`, `theme:matrix`, `style:zen`, `opacity:75`)
//! - Render visual check: `ascii-aquarium.exe --snapshot out.bmp [--mode day|night|zen|celebrate|error]`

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

/// Attach to parent PowerShell/CMD console in release GUI builds so CLI subcommands print output.
#[cfg(windows)]
fn attach_parent_console() {
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

fn print_help() {
    println!(
        "ASCII Aquarium Desktop Overlay v{}\n\
         \n\
         USAGE:\n\
           ascii-aquarium.exe [OPTIONS]\n\
         \n\
         OPTIONS:\n\
           -t, --theme <ocean|matrix|amber>    Start with a specific color theme\n\
               --eco                           Run in 30 FPS Eco Mode (low-end / battery)\n\
               --smooth                        Run in 60 FPS Smooth Mode (with Auto-Throttle)\n\
               --welcome <TEXT>                Launch with an initial whale banner message\n\
           -m, --send, --alert <TEXT>          Send alert to running overlay (ok:/err:/break:)\n\
               --cmd <COMMAND>                 Send remote command to running overlay:\n\
                                                 feed | pause | resume | toggle-pause |\n\
                                                 spawn | shiny | shark |\n\
                                                 theme:<ocean|matrix|amber> |\n\
                                                 style:<full|zen> | opacity:<50|75|100> |\n\
                                                 density:<low|medium|high> | pomodoro:<on|off|reset>\n\
               --snapshot <PATH.bmp>           Render 1280x720 visual check BMP offscreen\n\
               --mode <day|night|zen|ok|err>   Scene preset used with --snapshot\n\
           -V, --version                       Print version information\n\
           -h, --help                          Print this help message",
        env!("CARGO_PKG_VERSION")
    );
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
            "-h" | "--help" => {
                attach_parent_console();
                print_help();
                return;
            }
            "-V" | "--version" => {
                attach_parent_console();
                println!("ascii-aquarium {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--send" | "--alert" | "-m" => {
                attach_parent_console();
                let message = args[i + 1..].join(" ");
                if let Err(err) = ipc::send_alert(&message) {
                    eprintln!("Failed to send alert: {err}");
                    std::process::exit(1);
                }
                return;
            }
            "--cmd" | "-c" => {
                attach_parent_console();
                let command = args[i + 1..].join(" ");
                if let Err(err) = ipc::send_command(&command) {
                    eprintln!("Failed to send command: {err}");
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
            unknown => {
                attach_parent_console();
                eprintln!("Unknown argument: {unknown}\nRun with --help for usage.");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    #[cfg(windows)]
    {
        if let Some(out_path) = snapshot_path {
            attach_parent_console();
            let theme = theme_override.unwrap_or(Theme::OceanCyan);
            if let Err(err) = window::render_snapshot_bmp(&out_path, theme, &snapshot_mode) {
                eprintln!("Snapshot failed: {err}");
                std::process::exit(1);
            }
            println!("Saved snapshot to {out_path}");
            return;
        }

        if let Err(err) = window::run_overlay(theme_override, perf_override, initial_alert) {
            attach_parent_console();
            eprintln!("Overlay initialization failed: {err}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (
            theme_override,
            perf_override,
            initial_alert,
            snapshot_path,
            snapshot_mode,
        );
        eprintln!(
            "ascii-aquarium overlay runs on Windows (Win32 API). Run `cargo test` for simulation tests."
        );
    }
}
