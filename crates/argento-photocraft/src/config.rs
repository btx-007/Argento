//! Link configuration shared by the launcher and the app: where PhotoCraft is, which port and token file
//! the control channel uses, and the exchange folder (automation read + write root).
//!
//! Stored as JSON in the OS config dir: `%APPDATA%\argento\Argento\config\link.json` on Windows.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Default control port (BUILD_PLAN §9.1).
pub const DEFAULT_PORT: u16 = 47878;
/// Local port Argento listens on so only one copy runs; a second launch asks the first to show itself.
pub const INSTANCE_PORT: u16 = 47877;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LinkConfig {
    /// photocraft.exe; empty = auto-detect.
    pub photocraft_exe: PathBuf,
    pub port: u16,
    pub token_file: PathBuf,
    /// Folder for the files exchanged with PhotoCraft (its automation read and write root).
    pub exchange_dir: PathBuf,
}

fn dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("org", "argento", "Argento")
}

impl Default for LinkConfig {
    fn default() -> Self {
        let (cfg, data) = match dirs() {
            Some(d) => (d.config_dir().to_path_buf(), d.data_dir().to_path_buf()),
            None => {
                let t = std::env::temp_dir().join("Argento");
                (t.clone(), t)
            }
        };
        Self {
            photocraft_exe: PathBuf::new(),
            port: DEFAULT_PORT,
            token_file: cfg.join("photocraft-control.token"),
            exchange_dir: data.join("exchange"),
        }
    }
}

impl LinkConfig {
    pub fn path() -> PathBuf {
        match dirs() {
            Some(d) => d.config_dir().join("link.json"),
            None => std::env::temp_dir().join("Argento").join("link.json"),
        }
    }

    /// Loads `link.json`, or the defaults when it does not exist yet.
    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let p = Self::path();
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&p, serde_json::to_string_pretty(self)?)
            .with_context(|| format!("cannot write {}", p.display()))
    }

    /// The configured PhotoCraft executable, or the auto-detected one.
    pub fn photocraft(&self) -> Option<PathBuf> {
        if self.photocraft_exe.is_file() {
            Some(self.photocraft_exe.clone())
        } else {
            crate::detect::find_photocraft()
        }
    }

    pub fn read_token(&self) -> Result<String> {
        let t = std::fs::read_to_string(&self.token_file)
            .with_context(|| format!("no control token at {}", self.token_file.display()))?;
        Ok(t.trim().to_string())
    }
}
