//! A lock file in the shared link folder, held while one app talks to PhotoCraft, so two azo apps never
//! interleave commands on the control channel (Colorazo BUILD_PLAN §11).
//!
//! The lock is a file created with "create new" (atomic on every platform). A lock older than
//! [`STALE_AFTER`] is left over from a crashed app and is taken over.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// A lock older than this is considered abandoned (longer than PhotoCraft's 60 s reply deadline).
pub const STALE_AFTER: Duration = Duration::from_secs(90);

/// Holds the lock until dropped.
#[derive(Debug)]
pub struct LinkLock {
    path: PathBuf,
}

impl LinkLock {
    /// Waits up to `timeout` for the lock at `path`.
    pub fn acquire(path: &Path, timeout: Duration) -> Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let start = Instant::now();
        loop {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
            {
                Ok(mut f) => {
                    use std::io::Write;
                    let _ = writeln!(f, "{}", std::process::id());
                    return Ok(Self {
                        path: path.to_path_buf(),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if is_stale(path) {
                        let _ = std::fs::remove_file(path);
                        continue;
                    }
                }
                // No folder or no rights: work without the lock rather than not at all.
                Err(_) => {
                    return Ok(Self {
                        path: PathBuf::new(),
                    })
                }
            }
            if start.elapsed() > timeout {
                bail!("Another azo app is busy with PhotoCraft. Try again in a moment.");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn is_stale(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age > STALE_AFTER)
}

impl Drop for LinkLock {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_holder_waits_then_gets_it() {
        let dir = std::env::temp_dir().join(format!("azo-lock-{}", std::process::id()));
        let p = dir.join("link.lock");
        let _ = std::fs::remove_file(&p);
        let a = LinkLock::acquire(&p, Duration::from_secs(1)).unwrap();
        assert!(LinkLock::acquire(&p, Duration::from_millis(200)).is_err());
        let t = std::thread::spawn({
            let p = p.clone();
            move || LinkLock::acquire(&p, Duration::from_secs(5)).is_ok()
        });
        std::thread::sleep(Duration::from_millis(150));
        drop(a);
        assert!(t.join().unwrap());
        assert!(!p.exists(), "released on drop");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
