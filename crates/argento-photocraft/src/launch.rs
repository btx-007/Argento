//! Starting PhotoCraft with the control channel switched on (BUILD_PLAN §11.3).

use crate::client::PcClient;
use crate::config::LinkConfig;
use anyhow::{bail, Context, Result};
use std::process::Command;
use std::time::{Duration, Instant};

/// What [`start_linked`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Started {
    /// A linked PhotoCraft was already answering on the configured port.
    AlreadyRunning,
    /// A new PhotoCraft window was started (the port may have changed; the config was saved).
    Started { port: u16 },
}

/// True when a linked PhotoCraft answers and accepts our token.
pub fn is_linked_running(cfg: &LinkConfig) -> bool {
    PcClient::connect(cfg).is_ok()
}

/// Starts PhotoCraft linked to Argento unless it is already running. Tries the configured port, then the
/// next ten ports if PhotoCraft exits because the port is busy. Saves the config.
pub fn start_linked(cfg: &mut LinkConfig) -> Result<Started> {
    if is_linked_running(cfg) {
        return Ok(Started::AlreadyRunning);
    }
    let exe = cfg
        .photocraft()
        .context("PhotoCraft was not found. Set its path in link.json (photocraft_exe).")?;
    std::fs::create_dir_all(&cfg.exchange_dir)?;
    if let Some(dir) = cfg.token_file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let first = cfg.port;
    for port in first..first.saturating_add(11) {
        cfg.port = port;
        // --new-instance: otherwise a PhotoCraft that is already open (without the link) would receive
        // the request and ignore the control flags.
        let mut child = Command::new(&exe)
            .arg("--new-instance")
            .arg("--control")
            .arg(port.to_string())
            .arg("--control-token-file")
            .arg(&cfg.token_file)
            .arg("--automation-read-root")
            .arg(&cfg.exchange_dir)
            .arg("--automation-write-root")
            .arg(&cfg.exchange_dir)
            // PhotoCraft outlives us: it must not hold our console or output pipes open.
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .with_context(|| format!("cannot start {}", exe.display()))?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            if let Some(status) = child.try_wait()? {
                if status.code() == Some(2) {
                    break; // port in use → try the next one
                }
                bail!("PhotoCraft exited right away ({status})");
            }
            if is_linked_running(cfg) {
                cfg.save()?;
                return Ok(Started::Started { port });
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if child.try_wait()?.is_none() {
            bail!("PhotoCraft started but its control channel did not answer within 30 s");
        }
    }
    bail!("no free control port between {first} and {}", first + 10)
}
