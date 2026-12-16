//! Locating the PhotoCraft executable.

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
