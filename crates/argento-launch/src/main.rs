//! `argento-launch`: the "PhotoCraft (Argento linked)" shortcut.
//!
//! 1. Starts PhotoCraft with the control channel (unless a linked one already runs).
//! 2. Starts `argento.exe` (from the same folder) in linked mode, or brings the running one to the front.
//!
//! Then, in PhotoCraft, press Ctrl+Alt+A to edit the current image in Argento.
//!
//! Photos given as arguments open in the linked PhotoCraft. That makes the launcher usable as the
//! "PhotoCraft" program of other apps (LightCraft: Settings > General > External Editing), so their
//! "Edit in PhotoCraft" reaches the linked window instead of starting a second, unlinked PhotoCraft.
#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, Result};
use argento_photocraft::config::{LinkConfig, INSTANCE_PORT};
use argento_photocraft::launch::{open_files, start_linked, Started};
use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

fn main() {
    if let Err(e) = run() {
        // No console in a windows-subsystem exe: write a log next to the config.
        let log = LinkConfig::path().with_file_name("launch-error.txt");
        let _ = std::fs::write(&log, format!("{e:#}"));
        eprintln!("argento-launch: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut cfg = LinkConfig::load();
    match start_linked(&mut cfg)? {
        Started::AlreadyRunning => {
            eprintln!("linked PhotoCraft already running on port {}", cfg.port)
        }
        Started::Started { port } => eprintln!("started linked PhotoCraft on port {port}"),
    }
    cfg.save()?;
    let files: Vec<std::path::PathBuf> = std::env::args_os()
        .skip(1)
        .map(Into::into)
        .filter(|p: &std::path::PathBuf| !p.to_string_lossy().starts_with("--"))
        .collect();

    // Argento already running? Ask it to show itself (only when no photo came in: then the
    // photo's PhotoCraft window should stay in front).
    let addr = SocketAddr::from(([127, 0, 0, 1], INSTANCE_PORT));
    if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
        if files.is_empty() {
            let _ = s.write_all(b"show\n");
        }
        drop(s);
        return open_files(&cfg, &files);
    }
    let exe = std::env::current_exe()?.with_file_name(if cfg!(windows) {
        "argento.exe"
    } else {
        "argento"
    });
    std::process::Command::new(&exe)
        .arg("--linked")
        .spawn()
        .with_context(|| format!("cannot start {}", exe.display()))?;
    if !files.is_empty() {
        // Let Argento's window appear first, then put the photo's PhotoCraft window in front.
        std::thread::sleep(Duration::from_millis(1500));
    }
    open_files(&cfg, &files)
}
