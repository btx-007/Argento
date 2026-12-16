//! Work that must not block the UI: opening, saving, the PhotoCraft link, the clipboard, the global
//! hotkey and the single-instance listener. Each task runs on its own thread and reports back with a
//! [`Msg`] through one channel; the UI drains that channel every frame.

use anyhow::Result;
use azo_io::SaveOptions;
use crossbeam_channel::Sender;
use silverazo_core::{pipeline, ImageF32, RenderCtx, Settings};
use silverazo_photocraft::config::INSTANCE_PORT;
use silverazo_photocraft::{FetchedImage, LinkConfig, LinkError};
use std::path::PathBuf;
use std::sync::Arc;

/// Long edge of the live-preview proxy (PILOT.md §1).
pub const PROXY_LONG_EDGE: u32 = 1600;
/// Long edge of the smaller proxy used while a slider is dragged.
pub const SMALL_LONG_EDGE: u32 = 640;

/// Where the current image came from.
#[derive(Clone, Debug)]
pub enum Origin {
    File(PathBuf),
    PhotoCraft(FetchedImage),
    Clipboard,
}

pub struct LoadedImage {
    pub full: Arc<ImageF32>,
    pub proxy: Arc<ImageF32>,
    pub bit_depth: u8,
    /// ICC profile and EXIF of the opened file, written into saved files.
    pub meta: Arc<azo_io::Metadata>,
    pub name: String,
    pub origin: Origin,
    /// Camera, lens, focal length, ISO, shutter and aperture from EXIF ("" when unknown).
    pub exif_summary: String,
    /// Open next to the images already open (several files were opened at once) instead of replacing
    /// the current one.
    pub add: bool,
    /// The file is a "Save and edit later" TIFF: its original image and the saved settings. The UI asks
    /// whether to continue editing (use these) or to open the result as a plain image.
    pub later: Option<(Box<LoadedImage>, Box<Settings>)>,
}

/// One image to save (Save, Save All).
pub struct SaveJob {
    /// `Source::image_id` of the image, so the UI can close it once it is saved.
    pub id: u64,
    pub full: Arc<ImageF32>,
    pub proxy: Arc<ImageF32>,
    pub settings: Settings,
    pub path: PathBuf,
    pub bit_depth: u8,
    pub meta: Arc<azo_io::Metadata>,
    /// Also store the original pixels and the settings in the TIFF (BUILD_PLAN §10).
    pub edit_later: bool,
}

pub enum Msg {
    Loaded(Box<LoadedImage>),
    /// Something finished; show the text.
    Info(String),
    Error(String),
    /// The Ctrl+Alt+A hotkey was pressed.
    FetchRequested,
    /// Bring the window to the front (second launch, or after a fetch).
    Show,
    /// Apply to PhotoCraft finished; the editor can be cleared.
    Applied(String),
    /// Quick Export wrote this file name.
    Exported(String),
    /// Save / Save All finished: these images were written and can be closed.
    Saved {
        ids: Vec<u64>,
        text: String,
        error: bool,
    },
    /// A second launch asked this Silverazo to open these files.
    OpenFiles(Vec<PathBuf>),
    /// Quit from the tray icon's menu (closing the window only hides it then).
    Quit,
}

/// Runs `f` on a new thread and sends its message; `wake` repaints the UI.
pub fn spawn<F>(tx: &Sender<Msg>, wake: impl Fn() + Send + 'static, f: F)
where
    F: FnOnce() -> Result<Msg> + Send + 'static,
{
    let tx = tx.clone();
    std::thread::spawn(move || {
        let msg = match f() {
            Ok(m) => m,
            Err(e) => Msg::Error(format!("{e:#}")),
        };
        let _ = tx.send(msg);
        wake();
    });
}

fn loaded(l: azo_io::Loaded, name: String, origin: Origin) -> Msg {
    let proxy = l.image.downscale_to(PROXY_LONG_EDGE);
    let exif_summary = l.meta.exif.as_deref().map(exif_summary).unwrap_or_default();
    Msg::Loaded(Box::new(LoadedImage {
        full: Arc::new(l.image),
        proxy: Arc::new(proxy),
        bit_depth: l.bit_depth,
        meta: Arc::new(l.meta),
        name,
        origin,
        exif_summary,
        add: false,
        later: None,
    }))
}

/// "Camera · Lens · 50 mm · ISO 200 · 1/250 s · f/8" from raw EXIF (with or without the `Exif\0\0` header).
pub fn exif_summary(raw: &[u8]) -> String {
    use exif::{In, Tag};
    let data = raw.strip_prefix(b"Exif\0\0").unwrap_or(raw).to_vec();
    let Ok(ex) = exif::Reader::new().read_raw(data) else {
        return String::new();
    };
    let get = |tag: Tag| {
        ex.get_field(tag, In::PRIMARY)
            .map(|f| {
                f.display_value()
                    .with_unit(&ex)
                    .to_string()
                    .trim_matches('"')
                    .trim()
                    .to_string()
            })
            .filter(|s| !s.is_empty())
    };
    let mut parts = Vec::new();
    if let Some(m) = get(Tag::Model) {
        parts.push(m);
    }
    if let Some(l) = get(Tag::LensModel) {
        parts.push(l);
    }
    if let Some(f) = get(Tag::FocalLength) {
        parts.push(f);
    }
    if let Some(i) = get(Tag::PhotographicSensitivity) {
        parts.push(format!("ISO {i}"));
    }
    if let Some(e) = get(Tag::ExposureTime) {
        parts.push(e);
    }
    if let Some(a) = get(Tag::FNumber) {
        parts.push(a);
    }
    parts.join(" · ")
}

/// Opens a file. `add`: keep the images already open (several files opened at once).
pub fn open_file(path: PathBuf, add: bool) -> Result<Msg> {
    let l = azo_io::load(&path)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // A "Save and edit later" TIFF also carries the original and the settings. A broken or unreadable
    // edit-later part only means the file opens as a plain image. So does another azo app's edit.
    let later = azo_io::read_edit_later(&path)
        .ok()
        .flatten()
        .filter(|e| e.tag == azo_io::SILVERAZO_TAG)
        .and_then(|e| {
            let s: Settings = serde_json::from_str(&e.settings_json).ok()?;
            let Msg::Loaded(orig) = loaded(e.original, name.clone(), Origin::File(path.clone()))
            else {
                return None;
            };
            Some((orig, Box::new(s)))
        });
    let Msg::Loaded(mut img) = loaded(l, name, Origin::File(path)) else {
        unreachable!()
    };
    img.add = add;
    img.later = later;
    Ok(Msg::Loaded(img))
}

pub fn fetch_from_photocraft() -> Result<Msg> {
    let cfg = LinkConfig::load();
    let f = silverazo_photocraft::fetch_active(&cfg)?;
    let l = azo_io::load(&f.path)?;
    let name = format!("{} (PhotoCraft)", f.doc_name);
    Ok(loaded(l, name, Origin::PhotoCraft(f)))
}

pub fn paste_clipboard() -> Result<Msg> {
    let mut cb = arboard::Clipboard::new()?;
    let img = cb.get_image().map_err(|_| {
        anyhow::anyhow!(
            "The clipboard holds no image. In PhotoCraft: Select All, then Copy (or Copy Merged)."
        )
    })?;
    let l = azo_io::from_rgba8(img.width as u32, img.height as u32, img.bytes.into_owned())?;
    Ok(loaded(l, "Clipboard image".into(), Origin::Clipboard))
}

/// Full-resolution render. Whole-image measurements (contrast pivot, haze light) are taken on the preview
/// proxy, exactly as the preview does, so the result matches what was seen.
pub fn render_full(full: &ImageF32, proxy: &ImageF32, s: &Settings) -> ImageF32 {
    let (_, ctx) = pipeline::render_l(proxy, s, &RenderCtx::proxy(proxy.w, full.w));
    pipeline::render(full, s, &ctx.for_full_res())
}

/// Renders and writes one image.
pub fn save_one(job: &SaveJob) -> Result<()> {
    let out = render_full(&job.full, &job.proxy, &job.settings);
    let opt = SaveOptions {
        bit_depth: job.bit_depth,
        ..Default::default()
    };
    if job.edit_later {
        let json = serde_json::to_string(&job.settings)?;
        azo_io::save_edit_later(
            &job.path,
            &out,
            opt,
            &job.meta,
            &job.full,
            job.bit_depth,
            azo_io::SILVERAZO_TAG,
            &json,
        )
    } else {
        azo_io::save_with_meta(&job.path, &out, opt, &job.meta)
    }
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Save / Save All: writes the images one after the other. Images that were written are reported in
/// `Msg::Saved::ids`; a failure does not stop the others.
pub fn save_files(jobs: Vec<SaveJob>) -> Result<Msg> {
    let mut ids = Vec::new();
    let mut names = Vec::new();
    let mut failed = Vec::new();
    for job in &jobs {
        match save_one(job) {
            Ok(()) => {
                ids.push(job.id);
                names.push(file_name(&job.path));
            }
            Err(e) => failed.push(crate::i18n::trf(
                "toast.save_failed",
                &[&file_name(&job.path), &format!("{e:#}")],
            )),
        }
    }
    let mut text = match names.len() {
        0 => String::new(),
        1 => crate::i18n::trf("toast.saved", &[&names[0]]),
        n => crate::i18n::trf("toast.saved_n", &[&n.to_string()]),
    };
    for f in &failed {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(f);
    }
    Ok(Msg::Saved {
        ids,
        text,
        error: !failed.is_empty(),
    })
}

/// File name for Quick Export: `<stem>_SLZ.<ext>` in `dir`, with `_2`, `_3`… if it exists.
pub fn quick_export_path(dir: &std::path::Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}_SLZ.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{stem}_SLZ_{n}.{ext}")))
        .find(|p| !p.exists())
        .expect("unbounded")
}

/// Quick Export (BUILD_PLAN §9.1): renders and writes without a dialog; the editor stays open.
pub fn quick_export(
    full: Arc<ImageF32>,
    proxy: Arc<ImageF32>,
    s: Settings,
    path: PathBuf,
    format: crate::prefs::ExportFormat,
    jpeg_quality: u8,
    meta: Arc<azo_io::Metadata>,
) -> Result<Msg> {
    let out = render_full(&full, &proxy, &s);
    let bit_depth = match format {
        crate::prefs::ExportFormat::Tiff16 => 16,
        _ => 8,
    };
    azo_io::save_with_meta(
        &path,
        &out,
        SaveOptions {
            bit_depth,
            jpeg_quality: jpeg_quality.max(1),
            ..Default::default()
        },
        &meta,
    )?;
    Ok(Msg::Exported(
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    ))
}

/// Sends the result back to PhotoCraft as a new layer; falls back to the clipboard when placing fails.
pub fn apply_to_photocraft(
    full: Arc<ImageF32>,
    proxy: Arc<ImageF32>,
    s: Settings,
    from: FetchedImage,
) -> Result<Msg> {
    let out = render_full(&full, &proxy, &s);
    let cfg = LinkConfig::load();
    let path = silverazo_photocraft::result_path(&cfg);
    azo_io::save(
        &path,
        &out,
        SaveOptions {
            bit_depth: if from.depth >= 16 { 16 } else { 8 },
            dpi: Some(from.dpi),
            ..Default::default()
        },
    )?;
    match silverazo_photocraft::send_back(&cfg, &path, &from) {
        Ok(()) => Ok(Msg::Applied(format!(
            "Added layer \"{}\" in PhotoCraft",
            silverazo_photocraft::client::LAYER_NAME
        ))),
        // Link problems the user must fix first (wrong document, PhotoCraft closed…): report them.
        Err(e)
            if matches!(
                e.downcast_ref::<LinkError>(),
                Some(
                    LinkError::NotRunning
                        | LinkError::AuthFailed
                        | LinkError::NoDocument
                        | LinkError::DocumentChanged
                )
            ) =>
        {
            Err(e)
        }
        // Placing failed: fall back to the clipboard.
        Err(e) => {
            copy_to_clipboard(&out)?;
            Ok(Msg::Info(format!(
                "Could not add the layer directly ({e:#}). The result is on the clipboard: press Ctrl+V in PhotoCraft."
            )))
        }
    }
}

pub fn copy_to_clipboard(img: &ImageF32) -> Result<()> {
    let rgb = img.to_srgb8();
    let mut rgba = Vec::with_capacity(rgb.len() / 3 * 4);
    for p in rgb.as_chunks::<3>().0 {
        rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
    }
    arboard::Clipboard::new()?.set_image(arboard::ImageData {
        width: img.w as usize,
        height: img.h as usize,
        bytes: rgba.into(),
    })?;
    Ok(())
}

pub fn apply_to_clipboard(full: Arc<ImageF32>, proxy: Arc<ImageF32>, s: Settings) -> Result<Msg> {
    copy_to_clipboard(&render_full(&full, &proxy, &s))?;
    Ok(Msg::Applied(
        "Copied the result: press Ctrl+V in PhotoCraft".into(),
    ))
}

pub fn start_linked_photocraft() -> Result<Msg> {
    let mut cfg = LinkConfig::load();
    Ok(Msg::Info(
        match silverazo_photocraft::launch::start_linked(&mut cfg)? {
            silverazo_photocraft::launch::Started::AlreadyRunning => {
                "Linked PhotoCraft is already running. Press Ctrl+Alt+A there to edit an image."
                    .into()
            }
            silverazo_photocraft::launch::Started::Started { port } => format!(
                "Started PhotoCraft (link port {port}). Open a photo there and press Ctrl+Alt+A."
            ),
        },
    ))
}

/// Listens on the instance port. Returns `false` if another Silverazo already listens there: then `files`
/// were handed to that one (it opens them and comes to the front) and the caller should exit.
///
/// Protocol (one connection, UTF-8 lines): `open <absolute path>` per file, then `show`.
pub fn single_instance(
    tx: Sender<Msg>,
    wake: impl Fn() + Send + Clone + 'static,
    files: &[PathBuf],
) -> bool {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], INSTANCE_PORT));
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(_) => {
            if let Ok(mut s) = TcpStream::connect(addr) {
                let _ = s.write_all(forward_message(files).as_bytes());
            }
            return false;
        }
    };
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let _ = conn.set_read_timeout(Some(std::time::Duration::from_secs(5)));
            let (files, show) = parse_forward(BufReader::new(conn).lines().map_while(|l| l.ok()));
            if show || !files.is_empty() {
                crate::tray::reveal();
            }
            if !files.is_empty() {
                let _ = tx.send(Msg::OpenFiles(files));
            }
            if show {
                let _ = tx.send(Msg::Show);
            }
            wake();
        }
    });
    true
}

/// What a second launch sends to the running Silverazo. Paths are made absolute: the running one has
/// another working folder.
pub fn forward_message(files: &[PathBuf]) -> String {
    let mut m = String::new();
    for f in files {
        let abs = std::path::absolute(f).unwrap_or_else(|_| f.clone());
        m.push_str(&format!("open {}\n", abs.display()));
    }
    m.push_str("show\n");
    m
}

/// Reads the lines of [`forward_message`] until `show`: (files to open, show the window).
pub fn parse_forward(lines: impl Iterator<Item = String>) -> (Vec<PathBuf>, bool) {
    let mut files = Vec::new();
    for l in lines {
        let l = l.trim_end_matches(['\r', '\n']);
        if l == "show" {
            return (files, true);
        }
        if let Some(p) = l.strip_prefix("open ") {
            if !p.is_empty() {
                files.push(PathBuf::from(p));
            }
        }
    }
    (files, false)
}

/// Registers the global hotkey Ctrl+Alt+A. Must be called on the main thread; keep the returned manager
/// alive. Presses are forwarded as [`Msg::FetchRequested`].
pub fn register_hotkey(
    tx: Sender<Msg>,
    wake: impl Fn() + Send + 'static,
) -> Result<global_hotkey::GlobalHotKeyManager> {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    let manager = GlobalHotKeyManager::new()?;
    let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyA);
    manager
        .register(hotkey)
        .map_err(|e| anyhow::anyhow!("Ctrl+Alt+A is used by another program ({e})"))?;
    std::thread::spawn(move || {
        let rx = GlobalHotKeyEvent::receiver();
        while let Ok(ev) = rx.recv() {
            if ev.id == hotkey.id() && ev.state == HotKeyState::Pressed {
                // A window hidden in the tray does not run its UI loop; show it first.
                crate::tray::reveal();
                let _ = tx.send(Msg::FetchRequested);
                wake();
            }
        }
    });
    Ok(manager)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_launch_forwards_its_files() {
        let files = vec![PathBuf::from("a b.jpg"), PathBuf::from("C:\\x\\ü.tif")];
        let m = forward_message(&files);
        assert!(m.ends_with("show\n"));
        let (got, show) = parse_forward(m.lines().map(String::from));
        assert!(show);
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|p| p.is_absolute()), "{got:?}");
        assert!(got[0].ends_with("a b.jpg"));
        assert!(got[1].ends_with("ü.tif"));
        // An older Silverazo only sends "show".
        let (got, show) = parse_forward(["show".to_string()].into_iter());
        assert!(got.is_empty() && show);
    }

    #[test]
    fn quick_export_numbers_existing_names() {
        let dir = std::env::temp_dir().join("silverazo-qe-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p1 = quick_export_path(&dir, "dog", "jpg");
        assert!(p1.ends_with("dog_SLZ.jpg"));
        std::fs::write(&p1, b"x").unwrap();
        let p2 = quick_export_path(&dir, "dog", "jpg");
        assert!(p2.ends_with("dog_SLZ_2.jpg"));
        std::fs::write(&p2, b"x").unwrap();
        assert!(quick_export_path(&dir, "dog", "jpg").ends_with("dog_SLZ_3.jpg"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_later_save_reopens_with_original_and_settings() {
        let dir = std::env::temp_dir().join("silverazo-later-test");
        std::fs::create_dir_all(&dir).unwrap();
        let mut full = ImageF32::new(48, 32);
        for (i, p) in full.data.iter_mut().enumerate() {
            *p = [(i % 48) as f32 / 48.0, 0.4, 0.1];
        }
        let full = Arc::new(full);
        let mut s = Settings::neutral();
        s.basic.present = true;
        s.basic.brightness = 40.0;
        s.local.present = true;
        s.local.list.push(silverazo_core::settings::LocalAdj::new(
            "Punto ñ".into(),
            silverazo_core::settings::LocalShape::point([0.5, 0.5]),
        ));
        let path = dir.join("later.tif");
        let job = SaveJob {
            id: 7,
            full: full.clone(),
            proxy: full.clone(),
            settings: s.clone(),
            path: path.clone(),
            bit_depth: 16,
            meta: Default::default(),
            edit_later: true,
        };
        let Msg::Saved { ids, error, .. } = save_files(vec![job]).unwrap() else {
            panic!("expected Saved")
        };
        assert_eq!(ids, vec![7]);
        assert!(!error);
        let Msg::Loaded(img) = open_file(path.clone(), false).unwrap() else {
            panic!("expected Loaded")
        };
        let (orig, back) = img.later.expect("edit-later data");
        assert_eq!(*back, s, "settings come back unchanged");
        assert!(
            (orig.full.data[5][1] - 0.4).abs() < 1e-3,
            "original colour kept"
        );
        // The main image is the black-and-white result.
        let p = img.full.data[5];
        assert!((p[0] - p[1]).abs() < 1e-3 && (p[1] - p[2]).abs() < 1e-3);
        // A normal save has no edit-later part.
        let plain = dir.join("plain.tif");
        let job = SaveJob {
            id: 8,
            full: full.clone(),
            proxy: full,
            settings: s,
            path: plain.clone(),
            bit_depth: 8,
            meta: Default::default(),
            edit_later: false,
        };
        save_files(vec![job]).unwrap();
        let Msg::Loaded(img) = open_file(plain, false).unwrap() else {
            panic!()
        };
        assert!(img.later.is_none());
    }
}
