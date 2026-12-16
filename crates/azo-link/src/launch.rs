//! Starting PhotoCraft with the control channel switched on (BUILD_PLAN §11.3).

use crate::client::PcClient;
use crate::config::LinkConfig;
use anyhow::{bail, Context, Result};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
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

/// Starts PhotoCraft linked to the azo apps unless it is already running. Tries the configured port, then the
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
            // Photos handed to the launcher (for example by LightCraft's "Edit in PhotoCraft") can be
            // anywhere: let `app.open` read from every drive.
            .args(
                drive_roots()
                    .iter()
                    .flat_map(|r| [OsStr::new("--automation-read-root"), r.as_os_str()]),
            )
            // PhotoCraft keeps an opened photo's file (so File > Save writes back to it) only when the
            // photo lies inside the write root, and it takes just one write root. So the write root is
            // the whole drive of the exchange folder (the user agreed): photos on that drive save in place.
            .arg("--automation-write-root")
            .arg(write_root(&cfg.exchange_dir))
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

/// The roots of all drives (Windows: every existing `X:\`; elsewhere `/`).
pub fn drive_roots() -> Vec<PathBuf> {
    if cfg!(windows) {
        (b'A'..=b'Z')
            .map(|d| PathBuf::from(format!("{}:\\", d as char)))
            .filter(|p| p.exists())
            .collect()
    } else {
        vec![PathBuf::from("/")]
    }
}

/// The automation write root for a linked PhotoCraft: the root of the drive that holds the exchange
/// folder (`C:\` for `C:\Users\…\exchange`; `/` elsewhere). Falls back to the folder itself.
pub fn write_root(exchange_dir: &Path) -> PathBuf {
    exchange_dir
        .ancestors()
        .last()
        .filter(|r| !r.as_os_str().is_empty() && exchange_dir.is_absolute())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| exchange_dir.to_path_buf())
}

/// Opens photos in the linked PhotoCraft as new tabs and brings its window to the front.
/// Returns lines describing what happened (for the launcher's log).
pub fn open_files(cfg: &LinkConfig, files: &[PathBuf]) -> Result<Vec<String>> {
    let mut report = Vec::new();
    if files.is_empty() {
        return Ok(report);
    }
    let mut c = PcClient::connect(cfg)?;
    let mut last = None;
    let mut last_path = None;
    for f in files {
        let path = std::path::absolute(f).unwrap_or_else(|_| f.clone());
        let r = c
            .call("app.open", serde_json::json!({ "path": path.to_string_lossy() }))
            .map_err(|e| {
                if e.to_string().contains("read root") {
                    anyhow::anyhow!(
                        "This PhotoCraft window was started by an older azo app and may only open files from \
                         the exchange folder. Close PhotoCraft and try again."
                    )
                } else {
                    e
                }
            })
            .with_context(|| format!("cannot open {}", path.display()))?;
        report.push(format!("app.open {} -> {r}", path.display()));
        last = r["name"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| name_of(&path));
        last_path = r["path"].as_str().map(str::to_owned);
    }
    // A PhotoCraft that has just started may still be restoring unsaved documents from an earlier
    // session (`file.recover` jobs). Such a document has no file, and when it ends up in front the
    // user edits and saves the wrong tab ("Save" then asks for a path). So wait for those jobs and
    // make the photo we opened the active tab again.
    if let Some(p) = last_path {
        match activate_path(&mut c, &p, Duration::from_secs(8)) {
            Ok(()) => {}
            Err(e) => report.push(format!("activate failed: {e:#}")),
        }
    }
    // What PhotoCraft has open now: name, file and unsaved state of every tab.
    if let Ok(s) = c.session() {
        report.push(format!("active tab: {}", s["active"]));
        for d in s["documents"].as_array().into_iter().flatten() {
            report.push(format!(
                "  tab {}: {} file={} unsaved={}",
                d["index"], d["name"], d["path"], d["dirty"]
            ));
        }
    }
    let _ = c.call("ui.focus", serde_json::json!({}));
    if let Some(name) = last {
        let front = crate::cursor::raise_photocraft(&name);
        report.push(format!("window to front: {front}"));
    }
    Ok(report)
}

/// Waits (up to `wait`) until no PhotoCraft job is running, then activates the tab showing `path`.
fn activate_path(c: &mut PcClient, path: &str, wait: Duration) -> Result<()> {
    let start = Instant::now();
    while start.elapsed() < wait {
        let jobs = c.call("jobs.list", serde_json::json!({}))?;
        let busy = jobs["jobs"]
            .as_array()
            .is_some_and(|j| j.iter().any(|j| j["state"] != "done"));
        if !busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let s = c.session()?;
    let index = s["documents"]
        .as_array()
        .and_then(|d| d.iter().find(|d| d["path"].as_str() == Some(path)))
        .and_then(|d| d["index"].as_u64());
    if let Some(i) = index {
        if s["active"].as_u64() != Some(i) {
            c.exec("document.activate", serde_json::json!({ "document": i }))?;
        }
    }
    Ok(())
}

fn name_of(p: &Path) -> Option<String> {
    p.file_name().map(|n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_root_is_the_drive_of_the_exchange_folder() {
        if cfg!(windows) {
            let ex =
                Path::new(r"C:\Users\someone\AppData\Roaming\silverazo\Silverazo\data\exchange");
            assert_eq!(write_root(ex), PathBuf::from(r"C:\"));
        } else {
            assert_eq!(
                write_root(Path::new("/home/someone/.local/share/silverazo/exchange")),
                PathBuf::from("/")
            );
        }
        // A relative folder (never used in practice) stays as it is.
        assert_eq!(write_root(Path::new("exchange")), PathBuf::from("exchange"));
    }
}
