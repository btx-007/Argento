//! Locating the PhotoCraft executable and the installed azo apps.

use std::path::PathBuf;

/// Candidate install locations, most likely first.
pub fn candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    #[cfg(windows)]
    {
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Some(pf) = std::env::var_os(var) {
                let pf = PathBuf::from(pf);
                v.push(
                    pf.join("ArtCraft")
                        .join("PhotoCraft")
                        .join("photocraft.exe"),
                );
                v.push(pf.join("PhotoCraft").join("photocraft.exe"));
            }
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let p = PathBuf::from(local).join("Programs");
            v.push(p.join("ArtCraft").join("PhotoCraft").join("photocraft.exe"));
            v.push(p.join("PhotoCraft").join("photocraft.exe"));
        }
    }
    #[cfg(target_os = "macos")]
    v.push(PathBuf::from(
        "/Applications/PhotoCraft.app/Contents/MacOS/photocraft",
    ));
    #[cfg(all(unix, not(target_os = "macos")))]
    v.push(PathBuf::from("/usr/bin/photocraft"));
    v
}

/// First existing PhotoCraft executable, if any.
pub fn find_photocraft() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.is_file())
}

/// Where `app` may be installed, most likely first: next to the running program (an azo app's own
/// folder, or a development build), then its per-user install folder.
pub fn app_candidates(app: &crate::LinkApp) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()))
    {
        v.push(dir.join(app.exe_file()));
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        v.push(
            PathBuf::from(local)
                .join("Programs")
                .join(app.name)
                .join(app.exe_file()),
        );
    }
    #[cfg(target_os = "macos")]
    v.push(PathBuf::from(format!(
        "/Applications/{0}.app/Contents/MacOS/{1}",
        app.name, app.exe
    )));
    v
}

/// The first existing executable of `app`, if it is installed.
pub fn find_app(app: &crate::LinkApp) -> Option<PathBuf> {
    app_candidates(app).into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_candidates_start_next_to_the_running_program() {
        let c = app_candidates(&crate::COLORAZO);
        let here = std::env::current_exe().unwrap();
        assert_eq!(c[0].parent(), here.parent());
        assert!(c.iter().all(|p| p.ends_with(crate::COLORAZO.exe_file())));
    }
}
