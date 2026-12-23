//! Lightweight local IPC alert & remote-command listener and sender.
//!
//! Supports BOTH:
//! 1. Windows Named Pipe: `\\.\pipe\ascii_aquarium`
//!    - Example (CMD):    `echo cargo build done > \\.\pipe\ascii_aquarium`
//!    - Example (CLI):    `ascii-aquarium.exe --send "ok: cargo build done"`
//!    - Remote command:   `ascii-aquarium.exe --cmd feed`
//! 2. Local UDP socket: `127.0.0.1:47291` (override via `ASCII_AQUARIUM_UDP_PORT`)
//!    - Example (Python): `socket.socket(type=socket.SOCK_DGRAM).sendto(b"cargo build done", ("127.0.0.1", 47291))`

#![cfg_attr(not(windows), allow(dead_code))]

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const PIPE_NAME: &str = r"\\.\pipe\ascii_aquarium";
pub const DEFAULT_UDP_PORT: u16 = 47291;
pub const CMD_PREFIX: &str = "__cmd__:";
const MAX_PAYLOAD_BYTES: usize = 2048;

/// Structured IPC payload delivered to the running aquarium instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcMessage {
    /// Display a whale banner alert (supports `ok:`, `err:`, `break:` prefixes).
    Alert(String),
    /// Execute a remote control command (`feed`, `pause`, `resume`, `theme:matrix`, `style:zen`, ...).
    Command(String),
}

impl IpcMessage {
    pub fn parse(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(rest) = trimmed.strip_prefix(CMD_PREFIX) {
            let cmd = rest.trim();
            if cmd.is_empty() {
                None
            } else {
                Some(IpcMessage::Command(cmd.to_string()))
            }
        } else {
            Some(IpcMessage::Alert(trimmed.to_string()))
        }
    }
}

/// Resolve configured UDP port from `ASCII_AQUARIUM_UDP_PORT` or default `47291`.
pub fn configured_udp_port() -> u16 {
    std::env::var("ASCII_AQUARIUM_UDP_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .filter(|&p| p >= 1024)
        .unwrap_or(DEFAULT_UDP_PORT)
}

/// Owns background IPC listener threads and exposes a non-blocking message receiver.
pub struct IpcServer {
    receiver: Receiver<IpcMessage>,
    shutdown: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl IpcServer {
    /// Start the local UDP socket and (on Windows) Named Pipe listener threads.
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel::<IpcMessage>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::with_capacity(2);

        // 1. Lightweight local UDP listener (127.0.0.1:<port>)
        {
            let tx_udp = tx.clone();
            let stop_udp = Arc::clone(&shutdown);
            let port = configured_udp_port();
            if let Ok(handle) = thread::Builder::new()
                .name("ipc-udp".into())
                .stack_size(64 * 1024)
                .spawn(move || run_udp_loop(port, tx_udp, stop_udp))
            {
                threads.push(handle);
            }
        }

        // 2. Windows Named Pipe listener (\\.\pipe\ascii_aquarium)
        #[cfg(windows)]
        {
            let tx_pipe = tx;
            let stop_pipe = Arc::clone(&shutdown);
            if let Ok(handle) = thread::Builder::new()
                .name("ipc-pipe".into())
                .stack_size(64 * 1024)
                .spawn(move || win_pipe::run_pipe_loop(tx_pipe, stop_pipe))
            {
                threads.push(handle);
            }
        }

        Self {
            receiver: rx,
            shutdown,
            threads,
        }
    }

    /// Drain all pending IPC messages without blocking the render/UI thread.
    pub fn drain_messages<F: FnMut(IpcMessage)>(&self, mut on_msg: F) {
        while let Ok(msg) = self.receiver.try_recv() {
            on_msg(msg);
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        #[cfg(windows)]
        win_pipe::wake_pipe_listener();

        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
    }
}

fn dispatch_payload(bytes: &[u8], tx: &Sender<IpcMessage>) {
    let text = String::from_utf8_lossy(bytes);
    for line in text.lines() {
        if let Some(msg) = IpcMessage::parse(line) {
            let _ = tx.send(msg);
        }
    }
}

fn run_udp_loop(port: u16, tx: Sender<IpcMessage>, shutdown: Arc<AtomicBool>) {
    let Ok(socket) = UdpSocket::bind(("127.0.0.1", port)) else {
        return;
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));

    let mut buf = [0u8; MAX_PAYLOAD_BYTES];
    while !shutdown.load(Ordering::Relaxed) {
        match socket.recv_from(&mut buf) {
            Ok((len, _addr)) if len > 0 => {
                dispatch_payload(&buf[..len], &tx);
            }
            _ => {}
        }
    }
}

fn send_raw_payload(payload: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        match win_pipe::write_pipe_message(payload) {
            Ok(()) => return Ok(()),
            Err(pipe_err) => {
                // Only fall back silently to UDP if a custom UDP port was explicitly requested
                // or the instance mutex proves an overlay is alive (pipe transiently busy).
                let has_custom_udp = std::env::var("ASCII_AQUARIUM_UDP_PORT").is_ok();
                if !has_custom_udp && !win_pipe::is_overlay_running() {
                    return Err(format!(
                        "ascii-aquarium is not running (Named Pipe unavailable: {pipe_err})"
                    ));
                }
            }
        }
    }

    let port = configured_udp_port();
    let socket = UdpSocket::bind("127.0.0.1:0").map_err(|e| format!("UDP bind failed: {e}"))?;
    socket
        .send_to(payload.as_bytes(), ("127.0.0.1", port))
        .map_err(|e| format!("UDP send failed: {e}"))?;
    Ok(())
}

/// Send an alert message to a running `ascii-aquarium` instance (Named Pipe first, UDP fallback).
pub fn send_alert(message: &str) -> Result<(), String> {
    let payload = message.trim();
    if payload.is_empty() {
        return Err("Alert message cannot be empty".to_string());
    }
    send_raw_payload(payload)
}

/// Send a remote control command (`feed`, `pause`, `resume`, `theme:matrix`, `style:zen`, ...).
pub fn send_command(command: &str) -> Result<(), String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("Command cannot be empty".to_string());
    }
    let payload = format!("{CMD_PREFIX}{trimmed}");
    send_raw_payload(&payload)
}

#[cfg(windows)]
mod win_pipe {
    use super::{dispatch_payload, IpcMessage, MAX_PAYLOAD_BYTES, PIPE_NAME};
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;
    use windows::core::w;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::Storage::FileSystem::{ReadFile, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};

    pub fn is_overlay_running() -> bool {
        unsafe {
            match OpenMutexW(
                SYNCHRONIZATION_SYNCHRONIZE,
                false,
                w!("Local\\AsciiAquariumDesktopOverlayMutex"),
            ) {
                Ok(handle) => {
                    let _ = CloseHandle(handle);
                    true
                }
                Err(_) => false,
            }
        }
    }

    pub fn run_pipe_loop(tx: Sender<IpcMessage>, shutdown: Arc<AtomicBool>) {
        while !shutdown.load(Ordering::Relaxed) {
            let handle = unsafe {
                CreateNamedPipeW(
                    w!(r"\\.\pipe\ascii_aquarium"),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    4,
                    512,
                    MAX_PAYLOAD_BYTES as u32,
                    0,
                    None,
                )
            };

            if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
                thread::sleep(Duration::from_millis(500));
                continue;
            }

            let connected = unsafe {
                match ConnectNamedPipe(handle, None) {
                    Ok(()) => true,
                    Err(_) => GetLastError() == ERROR_PIPE_CONNECTED,
                }
            };

            if connected && !shutdown.load(Ordering::Relaxed) {
                let mut payload = Vec::with_capacity(256);
                let mut chunk = [0u8; 512];
                loop {
                    let mut bytes_read = 0u32;
                    let ok =
                        unsafe { ReadFile(handle, Some(&mut chunk), Some(&mut bytes_read), None) };
                    if ok.is_err() || bytes_read == 0 {
                        break;
                    }
                    let remaining = MAX_PAYLOAD_BYTES.saturating_sub(payload.len());
                    if remaining == 0 {
                        break;
                    }
                    let take = (bytes_read as usize).min(remaining);
                    payload.extend_from_slice(&chunk[..take]);
                    if payload.len() >= MAX_PAYLOAD_BYTES {
                        break;
                    }
                }
                if !payload.is_empty() {
                    dispatch_payload(&payload, &tx);
                }
            }

            unsafe {
                let _ = DisconnectNamedPipe(handle);
                let _ = CloseHandle(handle);
            }
        }
    }

    pub fn wake_pipe_listener() {
        let _ = OpenOptions::new().write(true).open(PIPE_NAME);
    }

    pub fn write_pipe_message(message: &str) -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).open(PIPE_NAME)?;
        file.write_all(message.as_bytes())?;
        file.write_all(b"\n")?;
        file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_splits_multiline_and_parses_commands() {
        let (tx, rx) = mpsc::channel();
        dispatch_payload(
            b"  cargo build done \r\n\n  __cmd__:feed  \n  tests passed  \n",
            &tx,
        );
        let collected: Vec<IpcMessage> = rx.try_iter().collect();
        assert_eq!(
            collected,
            vec![
                IpcMessage::Alert("cargo build done".into()),
                IpcMessage::Command("feed".into()),
                IpcMessage::Alert("tests passed".into()),
            ]
        );
    }
}
