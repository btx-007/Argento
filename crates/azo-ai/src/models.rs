//! The model files: where they come from, their checksums, and the one-time download.
//!
//! Each file is pinned to an exact revision on Hugging Face and checked against its SHA-256 before it is
//! used, so a changed or damaged download is never loaded. Files are written as `<name>.part` and only
//! renamed when complete and verified.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

/// One model file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFile {
    pub file: &'static str,
    pub url: &'static str,
    /// Lower-case hex.
    pub sha256: &'static str,
    pub size: u64,
    /// Licence of the weights (shown in the download dialog and the About box).
    pub license: &'static str,
}

/// MobileSAM (Object / Area Selection), Apache-2.0.
pub const SEGMENT: ModelFile = ModelFile {
    file: "mobile_sam-tiny-vitt.safetensors",
    url: "https://huggingface.co/lmz/candle-sam/resolve/8b4cb7c743f3b3cb8afd212a86ae15b1bbfdac97/mobile_sam-tiny-vitt.safetensors",
    sha256: "5ad43a841b57cc798e2837e251c15aa9f602868a1780d195459383d117784cf7",
    size: 40_613_024,
    license: "Apache-2.0",
};

/// Depth Anything V2 Small (Depth Mask), Apache-2.0.
pub const DEPTH: ModelFile = ModelFile {
    file: "depth_anything_v2_vits.safetensors",
    url: "https://huggingface.co/jeroenvlek/depth-anything-v2-safetensors/resolve/a8cd5eb93485537f612b31b78864b41f659b245d/depth_anything_v2_vits.safetensors",
    sha256: "07635472183d063a80e6b2d78645ab944a9210fd973b1c88e4b7e3ba23981f75",
    size: 99_165_428,
    license: "Apache-2.0",
};

impl ModelFile {
    pub fn path(&self, dir: &Path) -> PathBuf {
        dir.join(self.file)
    }

    /// Present with the right size (the checksum is checked once, after the download).
    pub fn is_present(&self, dir: &Path) -> bool {
        std::fs::metadata(self.path(dir)).is_ok_and(|m| m.len() == self.size)
    }

    /// Downloads the file into `dir` unless it is already there. `progress(done, total)` is called
    /// as bytes arrive; setting `cancel` stops the download (and deletes the partial file).
    pub fn ensure(
        &self,
        dir: &Path,
        mut progress: impl FnMut(u64, u64),
        cancel: &AtomicBool,
    ) -> Result<PathBuf> {
        let path = self.path(dir);
        if self.is_present(dir) {
            return Ok(path);
        }
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let part = dir.join(format!("{}.part", self.file));
        let result = self.download(&part, &mut progress, cancel);
        if let Err(e) = result {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        std::fs::rename(&part, &path).with_context(|| format!("saving {}", path.display()))?;
        Ok(path)
    }

    fn download(
        &self,
        part: &Path,
        progress: &mut impl FnMut(u64, u64),
        cancel: &AtomicBool,
    ) -> Result<()> {
        let resp = ureq::get(self.url)
            .header("User-Agent", "azo-ai")
            .call()
            .with_context(|| format!("downloading {}", self.file))?;
        let mut body = resp.into_body();
        let mut reader = body.with_config().limit(self.size + 1).reader();
        let mut out = File::create(part).with_context(|| format!("writing {}", part.display()))?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 1 << 16];
        let mut done = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                bail!("download cancelled");
            }
            let n = reader.read(&mut buf).context("download interrupted")?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            hash.update(&buf[..n]);
            done += n as u64;
            progress(done, self.size);
        }
        out.flush()?;
        if done != self.size {
            bail!("{}: got {done} bytes, expected {}", self.file, self.size);
        }
        let got = hex(&hash.finalize());
        if got != self.sha256 {
            bail!("{}: checksum mismatch (got {got})", self.file);
        }
        Ok(())
    }
}

/// All model files.
pub const ALL: [ModelFile; 2] = [SEGMENT, DEPTH];

/// The model folder shared by all azo apps: `<OS data dir>/azo/models`, so the models download once.
pub fn shared_dir() -> PathBuf {
    match directories::BaseDirs::new() {
        Some(b) => b.data_dir().join("azo").join("models"),
        None => std::env::temp_dir().join("azo").join("models"),
    }
}

/// The shared model folder, after moving any model an app downloaded into its own folder before the
/// folder was shared (`legacy`, e.g. Silverazo's `<data dir>/models`). Each complete file that the
/// shared folder lacks is moved (renamed, or copied when the drives differ). Never fails.
pub fn models_dir(legacy: &[PathBuf]) -> PathBuf {
    let dir = shared_dir();
    migrate(legacy, &dir);
    dir
}

fn migrate(legacy: &[PathBuf], dir: &Path) {
    for old in legacy {
        for m in ALL {
            if !m.is_present(old) || m.is_present(dir) {
                continue;
            }
            if std::fs::create_dir_all(dir).is_err() {
                return;
            }
            let (from, to) = (m.path(old), m.path(dir));
            if std::fs::rename(&from, &to).is_err() {
                let part = dir.join(format!("{}.part", m.file));
                if std::fs::copy(&from, &part).is_ok() && std::fs::rename(&part, &to).is_ok() {
                    let _ = std::fs::remove_file(&from);
                }
            }
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// SHA-256 of a file on disk (lower-case hex).
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(hex(&h.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_are_well_formed() {
        for m in [SEGMENT, DEPTH] {
            assert_eq!(m.sha256.len(), 64);
            assert!(m
                .sha256
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(m.url.starts_with("https://huggingface.co/") && m.url.ends_with(m.file));
        }
    }

    #[test]
    fn hashing_matches_a_known_value() {
        let dir = std::env::temp_dir().join(format!("azo-ai-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("abc.txt");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_models_move_to_the_shared_folder() {
        let root = std::env::temp_dir().join(format!("azo-ai-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (old, new) = (root.join("old"), root.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        // A complete-size stand-in for the segment model; the depth model is only partly there.
        let f = File::create(SEGMENT.path(&old)).unwrap();
        f.set_len(SEGMENT.size).unwrap();
        std::fs::write(DEPTH.path(&old), b"partial").unwrap();
        migrate(std::slice::from_ref(&old), &new);
        assert!(SEGMENT.is_present(&new) && !SEGMENT.path(&old).exists());
        assert!(!DEPTH.path(&new).exists(), "incomplete files stay");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The local copies (if a developer has them) match the pinned checksums.
    #[test]
    #[ignore = "needs the model files in AZO_MODELS"]
    fn local_models_match() {
        let dir = PathBuf::from(std::env::var("AZO_MODELS").unwrap());
        for m in [SEGMENT, DEPTH] {
            assert_eq!(sha256_file(&m.path(&dir)).unwrap(), m.sha256, "{}", m.file);
        }
    }
}
