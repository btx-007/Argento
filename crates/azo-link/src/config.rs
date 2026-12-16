//! Link configuration shared by the launcher and the app: where PhotoCraft is, which port and token file
//! the control channel uses, and the exchange folder (automation read + write root).
//!
//! **One linked PhotoCraft for all azo apps.** PhotoCraft takes only one automation write root, so every
//! azo app uses the same shared folder [`shared_dir`] (`%APPDATA%\azo-link` on Windows): `link.json`,
//! the token file `pc.token`, the `exchange` folder, the lock file and `launch.log`.
//!
//! Up to Silverazo 0.2.x the link lived in Silverazo's own config folder; [`migrate_to_shared`] copies
//! that `link.json` once (keeping its token and exchange paths, so a PhotoCraft that is already running
//! linked stays reachable).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::app::LinkApp;

/// Default control port (Silverazo BUILD_PLAN §9.1).
pub const DEFAULT_PORT: u16 = 47878;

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

/// The folder shared by all azo apps for the PhotoCraft link: `<OS config dir>/azo-link`.
pub fn shared_dir() -> PathBuf {
    match directories::BaseDirs::new() {
        Some(b) => b.config_dir().join("azo-link"),
        None => std::env::temp_dir().join("azo-link"),
    }
}

/// Silverazo's folders (before the shared link folder existed).
fn silverazo_dirs() -> Option<directories::ProjectDirs> {
    crate::app::SILVERAZO.dirs()
}

/// Copies the `link.json` of an app's own config folder (the place before the shared folder existed) to
/// the shared folder, once: only when the shared one does not exist yet. The token and exchange paths
/// inside are kept, so a linked PhotoCraft that is running keeps working. Returns a line for the log.
pub fn migrate_to_shared(app: &LinkApp) -> Option<String> {
    let old = app.dirs()?.config_dir().join("link.json");
    migrate_link_file(&old, &LinkConfig::path())
}

fn migrate_link_file(old: &std::path::Path, new: &std::path::Path) -> Option<String> {
    if new.exists() || !old.is_file() {
        return None;
    }
    let cfg: LinkConfig = serde_json::from_str(&std::fs::read_to_string(old).ok()?).ok()?;
    std::fs::create_dir_all(new.parent()?).ok()?;
    std::fs::write(new, serde_json::to_string_pretty(&cfg).ok()?).ok()?;
    Some(format!("copied {} -> {}", old.display(), new.display()))
}

/// Silverazo only: the program was called "Argento" up to version 0.1.6 and kept its settings, library,
/// link file and AI models in the old name's folders. Moves them to the Silverazo folders once, at start,
/// when the new folders do not exist yet, and points `link.json` at the moved token file and exchange
/// folder. Returns one line per folder moved (for the launch log). Never fails: on any error the old
/// files stay. Run it before [`migrate_to_shared`].
pub fn migrate_from_old_name() -> Vec<String> {
    let (Some(old), Some(new)) = (
        directories::ProjectDirs::from("org", "argento", "Argento"),
        silverazo_dirs(),
    ) else {
        return Vec::new();
    };
    let pairs = [
        (
            old.config_dir().to_path_buf(),
            new.config_dir().to_path_buf(),
        ),
        (old.data_dir().to_path_buf(), new.data_dir().to_path_buf()),
    ];
    migrate_dirs(&pairs, &new.config_dir().join("link.json"))
}

/// Moves each `old` folder to `new` when `new` is missing (rename, or copy when rename fails, e.g. across
/// drives), then rewrites paths inside `link_file` that start with an old folder.
fn migrate_dirs(pairs: &[(PathBuf, PathBuf)], link_file: &std::path::Path) -> Vec<String> {
    let mut report = Vec::new();
    for (old, new) in pairs {
        if new.exists() || !old.is_dir() {
            continue;
        }
        if let Some(parent) = new.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let moved = std::fs::rename(old, new).is_ok() || copy_dir(old, new).is_ok();
        if moved {
            report.push(format!("moved {} -> {}", old.display(), new.display()));
        }
    }
    if report.is_empty() {
        return report;
    }
    if let Some(mut cfg) = std::fs::read_to_string(link_file)
        .ok()
        .and_then(|s| serde_json::from_str::<LinkConfig>(&s).ok())
    {
        let fix = |p: &mut PathBuf| {
            for (old, new) in pairs {
                if let Ok(rest) = p.strip_prefix(old) {
                    *p = new.join(rest);
                    return;
                }
            }
        };
        fix(&mut cfg.token_file);
        fix(&mut cfg.exchange_dir);
        if let Ok(s) = serde_json::to_string_pretty(&cfg) {
            let _ = std::fs::write(link_file, s);
        }
    }
    report
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

impl Default for LinkConfig {
    fn default() -> Self {
        let dir = shared_dir();
        Self {
            photocraft_exe: PathBuf::new(),
            port: DEFAULT_PORT,
            token_file: dir.join("pc.token"),
            exchange_dir: dir.join("exchange"),
        }
    }
}

impl LinkConfig {
    /// `link.json` in the shared folder.
    pub fn path() -> PathBuf {
        shared_dir().join("link.json")
    }

    /// The lock file held while talking to PhotoCraft: next to the token file, which every app linked
    /// to the same PhotoCraft shares.
    pub fn lock_path(&self) -> PathBuf {
        self.token_file.with_file_name("link.lock")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_folders_move_and_link_file_follows() {
        let root = std::env::temp_dir().join(format!("slz-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (old_cfg, old_data) = (root.join("old/config"), root.join("old/data"));
        let (new_cfg, new_data) = (root.join("new/config"), root.join("new/data"));
        std::fs::create_dir_all(old_data.join("models")).unwrap();
        std::fs::write(old_data.join("models/m.bin"), b"model").unwrap();
        std::fs::create_dir_all(&old_cfg).unwrap();
        let cfg = LinkConfig {
            token_file: old_cfg.join("t.token"),
            exchange_dir: old_data.join("exchange"),
            ..LinkConfig::default()
        };
        std::fs::write(
            old_cfg.join("link.json"),
            serde_json::to_string(&cfg).unwrap(),
        )
        .unwrap();

        let pairs = [(old_cfg, new_cfg.clone()), (old_data, new_data.clone())];
        let report = migrate_dirs(&pairs, &new_cfg.join("link.json"));
        assert_eq!(report.len(), 2);
        assert_eq!(
            std::fs::read(new_data.join("models/m.bin")).unwrap(),
            b"model"
        );
        let moved: LinkConfig =
            serde_json::from_str(&std::fs::read_to_string(new_cfg.join("link.json")).unwrap())
                .unwrap();
        assert_eq!(moved.token_file, new_cfg.join("t.token"));
        assert_eq!(moved.exchange_dir, new_data.join("exchange"));

        // A second start finds the new folders and changes nothing.
        assert!(migrate_dirs(&pairs, &new_cfg.join("link.json")).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn app_link_file_is_copied_to_the_shared_folder_once() {
        let root = std::env::temp_dir().join(format!("azo-shared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old = root.join("silverazo/link.json");
        let new = root.join("azo-link/link.json");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        let cfg = LinkConfig {
            port: 47890,
            token_file: root.join("silverazo/t.token"),
            ..LinkConfig::default()
        };
        std::fs::write(&old, serde_json::to_string(&cfg).unwrap()).unwrap();
        assert!(migrate_link_file(&old, &new).is_some());
        let copied: LinkConfig =
            serde_json::from_str(&std::fs::read_to_string(&new).unwrap()).unwrap();
        assert_eq!(
            copied, cfg,
            "paths kept, so a running linked PhotoCraft stays reachable"
        );
        assert!(migrate_link_file(&old, &new).is_none(), "only once");
        let _ = std::fs::remove_dir_all(&root);
    }
}
