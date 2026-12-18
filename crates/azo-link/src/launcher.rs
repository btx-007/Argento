//! The "linked PhotoCraft" shortcut program, shared by `silverazo-launch` and `colorazo-launch`
//! (each is a tiny `main` that calls [`main`] with its own [`LinkApp`]).
//!
//! 1. Starts PhotoCraft with the control channel (unless a linked one already runs).
//! 2. Starts the app (from the same folder) in linked mode, or brings the running one to the front.
//! 3. When it started PhotoCraft, it also starts every other installed azo app (Colorazo BUILD_PLAN §11),
//!    minimised (`--linked --tray`), so each app's hotkey works at once. One PhotoCraft serves them all.
//!
//! Then, in PhotoCraft, press the app's hotkey (Silverazo Ctrl+Alt+A, Colorazo Ctrl+Alt+C) to edit the
//! current image there.
//!
//! Photos given as arguments open in the linked PhotoCraft. That makes the launcher usable as the
//! "PhotoCraft" program of other apps (LightCraft: Settings > General > External Editing), so their
//! "Edit in PhotoCraft" reaches the linked window instead of starting a second, unlinked PhotoCraft.
//!
//! Every run appends what it did to `launch.log` next to `link.json` (last 400 lines kept).

use crate::app::LinkApp;
use crate::config::LinkConfig;
use crate::launch::{open_files, start_linked, Started};
use anyhow::{Context, Result};
use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

/// Runs the launcher for `app` and exits the process on failure. `early_log` holds lines from work done
/// before (for example folder migrations).
pub fn main(app: &LinkApp, early_log: Vec<String>) {
    let mut log = Log::default();
    for m in early_log {
        log.line(m);
    }
    if let Some(m) = crate::config::migrate_to_shared(app) {
        log.line(m);
    }
    log.line(format!(
        "start: {}-launch {} args {:?}",
        app.exe,
        env!("CARGO_PKG_VERSION"),
        std::env::args_os().skip(1).collect::<Vec<_>>()
    ));
    let r = run(app, &mut log);
    if let Err(e) = &r {
        // No console in a windows-subsystem exe: write the error next to the config.
        let err = LinkConfig::path().with_file_name("launch-error.txt");
        let _ = std::fs::write(&err, format!("{e:#}"));
        log.line(format!("ERROR: {e:#}"));
        eprintln!("{}-launch: {e:#}", app.exe);
    } else {
        log.line("done".into());
    }
    log.save();
    if r.is_err() {
        std::process::exit(1);
    }
}

fn run(app: &LinkApp, log: &mut Log) -> Result<()> {
    let mut cfg = LinkConfig::load();
    let fresh = match start_linked(&mut cfg)? {
        Started::AlreadyRunning => {
            log.line(format!(
                "linked PhotoCraft already running on port {}",
                cfg.port
            ));
            false
        }
        Started::Started { port } => {
            log.line(format!("started linked PhotoCraft on port {port}"));
            true
        }
    };
    cfg.save()?;
    let files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(Into::into)
        .filter(|p: &PathBuf| !p.to_string_lossy().starts_with("--"))
        .collect();

    // App already running? Ask it to show itself (only when no photo came in: then the
    // photo's PhotoCraft window should stay in front).
    let addr = SocketAddr::from(([127, 0, 0, 1], app.instance_port));
    if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
        if files.is_empty() {
            let _ = s.write_all(b"show\n");
        }
        drop(s);
        log.line(format!("{} already running", app.name));
    } else {
        let exe = std::env::current_exe()?.with_file_name(app.exe_file());
        std::process::Command::new(&exe)
            .arg("--linked")
            .spawn()
            .with_context(|| format!("cannot start {}", exe.display()))?;
        log.line(format!("started {}", app.name));
        if !files.is_empty() {
            // Let the app's window appear first, then put the photo's PhotoCraft window in front.
            std::thread::sleep(Duration::from_millis(1500));
        }
    }
    if fresh {
        for other in crate::APPS.iter().filter(|a| a.exe != app.exe) {
            log.line(start_in_background(other));
        }
    }
    for l in open_files(&cfg, &files)? {
        log.line(l);
    }
    Ok(())
}

/// Starts another installed azo app minimised and linked, unless it is not installed or already runs.
/// Returns the log line.
fn start_in_background(app: &LinkApp) -> String {
    let addr = SocketAddr::from(([127, 0, 0, 1], app.instance_port));
    if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
        return format!("{} already running", app.name);
    }
    let Some(exe) = crate::detect::find_app(app) else {
        return format!("{} not installed", app.name);
    };
    match std::process::Command::new(&exe)
        .args(["--linked", "--tray"])
        .spawn()
    {
        Ok(_) => format!("started {} in the background ({})", app.name, exe.display()),
        Err(e) => format!("cannot start {}: {e}", exe.display()),
    }
}

/// Lines for `launch.log`, written once at the end of the run.
#[derive(Default)]
struct Log(Vec<String>);

impl Log {
    fn line(&mut self, s: String) {
        self.0.push(format!("{} {s}", timestamp()));
    }

    fn save(&self) {
        let p = LinkConfig::path().with_file_name("launch.log");
        let old = std::fs::read_to_string(&p).unwrap_or_default();
        let mut lines: Vec<&str> = old.lines().collect();
        lines.extend(self.0.iter().map(String::as_str));
        let keep = lines.len().saturating_sub(400);
        let _ = std::fs::write(&p, lines[keep..].join("\n") + "\n");
    }
}

/// UTC date and time, `YYYY-MM-DD hh:mm:ss`, without a date crate.
fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn timestamp_looks_right() {
        let t = super::timestamp();
        assert_eq!(t.len(), 23, "{t}");
        assert!(t.starts_with("20") && t.ends_with(" UTC"), "{t}");
    }
}
