//! `argento-launch`: the "PhotoCraft (Argento linked)" shortcut.
//!
//! 1. Starts PhotoCraft with the control channel (unless a linked one already runs).
//! 2. Starts `argento.exe` (from the same folder) in linked mode, or brings the running one to the front.
//!
//! Then, in PhotoCraft, press Ctrl+Alt+A to edit the current image in Argento.
#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, Result};
use argento_photocraft::config::{LinkConfig, INSTANCE_PORT};
use argento_photocraft::launch::{start_linked, Started};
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

    // Argento already running? Ask it to show itself.
    let addr = SocketAddr::from(([127, 0, 0, 1], INSTANCE_PORT));
    if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
        let _ = s.write_all(b"show\n");
        return Ok(());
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
    Ok(())
}
