//! AI masks in the editor (BUILD_PLAN §7.1, Phase 11): Object / Area Selection and Depth Mask.
//!
//! The UI only records what the user asked for (the clicks of an AI selection, a new depth mask). This
//! module notices adjustments whose mask is missing or out of date and computes them on one worker
//! thread, so the editor never waits:
//! * an AI selection needs work while its `made_from` differs from its `prompts`;
//! * a depth mask needs work while its depth map is empty.
//!
//! Results are written into the settings and into every History step holding the same clicks
//! ([`apply`]), so undo / redo never bring back an empty mask. The image is encoded once per picture
//! (the slow part, ~2–3 s); further clicks take a fraction of a second.
//!
//! The models are downloaded once, after the user agrees (user decision for Phase 11: download on first
//! use), into the shared `<data dir>/azo/models`, and checked against their SHA-256 (`azo_ai::models`).

use azo_ai::models::{ModelFile, DEPTH, SEGMENT};
use azo_ai::{DepthEstimator, Embedding, Map, Pick, Prompt, Rgb8, Segmenter};
use crossbeam_channel::{unbounded, Receiver, Sender};
use silverazo_core::color::linear_to_srgb;
use silverazo_core::settings::{AiPrompt, LocalShape, MaskImage, Settings, AI_MASK_LONG_EDGE};
use silverazo_core::ImageF32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// The two models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Segment,
    Depth,
}

impl Model {
    pub fn file(self) -> ModelFile {
        match self {
            Model::Segment => SEGMENT,
            Model::Depth => DEPTH,
        }
    }
    fn index(self) -> usize {
        self as usize
    }
}

/// What the worker is asked to compute.
#[derive(Clone, Debug, PartialEq)]
enum Key {
    Mask {
        image_id: u64,
        area: bool,
        prompts: Vec<AiPrompt>,
    },
    Depth {
        image_id: u64,
    },
}

struct Job {
    key: Key,
    img: Arc<ImageF32>,
}

/// A finished computation.
pub struct Done {
    key: Key,
    result: Result<MaskImage, String>,
}

/// A running download.
pub struct Download {
    pub model: Model,
    pub received: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<(), String>>,
}

impl Download {
    /// 0..1.
    pub fn fraction(&self) -> f32 {
        self.received.load(Ordering::Relaxed) as f32 / self.model.file().size.max(1) as f32
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// What the Local Adjustments section shows about the AI tools.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AiStatus {
    /// Computing a mask or depth map now.
    pub working: bool,
    /// A model needed by an adjustment is missing (and the user said "not now").
    pub missing: Option<Model>,
    /// Download progress 0..1.
    pub downloading: Option<f32>,
}

pub struct AiState {
    dir: PathBuf,
    tx: Sender<Job>,
    rx: Receiver<Done>,
    wake: Arc<dyn Fn() + Send + Sync>,
    pending: Option<Key>,
    pub download: Option<Download>,
    /// Ask the user whether to download this model.
    pub ask: Option<Model>,
    declined: [bool; 2],
    /// Requests that failed (not retried until the clicks change).
    failed: Vec<Key>,
    /// Depth map of the last image (a new depth mask on the same picture reuses it).
    depth_cache: Option<(u64, MaskImage)>,
}

/// Where the models live: the folder shared by all azo apps. Models Silverazo downloaded into its own
/// folder before (up to 0.2.x) move there once.
pub fn models_dir() -> PathBuf {
    let legacy: Vec<PathBuf> = directories::ProjectDirs::from("org", "silverazo", "Silverazo")
        .map(|d| d.data_dir().join("models"))
        .into_iter()
        .collect();
    azo_ai::models::models_dir(&legacy)
}

impl AiState {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::with_dir(models_dir(), wake)
    }

    /// With the models in `dir` (tests).
    pub fn with_dir(dir: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let (tx, job_rx) = unbounded::<Job>();
        let (done_tx, rx) = unbounded::<Done>();
        {
            let dir = dir.clone();
            let wake = wake.clone();
            std::thread::Builder::new()
                .name("azo-ai".into())
                .spawn(move || worker(dir, job_rx, done_tx, wake))
                .expect("AI worker thread");
        }
        Self {
            dir,
            tx,
            rx,
            wake,
            pending: None,
            download: None,
            ask: None,
            declined: [false; 2],
            failed: Vec::new(),
            depth_cache: None,
        }
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn status(&self, s: &Settings) -> AiStatus {
        let missing = needed_models(s)
            .into_iter()
            .find(|m| !m.file().is_present(&self.dir) && self.declined[m.index()]);
        AiStatus {
            working: self.pending.is_some(),
            missing,
            downloading: self.download.as_ref().map(|d| d.fraction()),
        }
    }

    /// The user wants the model after all (button in the section).
    pub fn want(&mut self, m: Model) {
        self.declined[m.index()] = false;
        if self.download.is_none() {
            self.ask = Some(m);
        }
    }

    /// "Not now" in the download dialog.
    pub fn decline(&mut self, m: Model) {
        self.declined[m.index()] = true;
        self.ask = None;
    }

    pub fn start_download(&mut self, m: Model) {
        self.ask = None;
        if self.download.is_some() {
            return;
        }
        let received = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = unbounded();
        {
            let (dir, received, cancel, wake) = (
                self.dir.clone(),
                received.clone(),
                cancel.clone(),
                self.wake.clone(),
            );
            std::thread::spawn(move || {
                let mut last = 0u64;
                let r = m.file().ensure(
                    &dir,
                    |done, _| {
                        received.store(done, Ordering::Relaxed);
                        // Repaint about every megabyte.
                        if done - last > 1 << 20 {
                            last = done;
                            wake();
                        }
                    },
                    &cancel,
                );
                let _ = tx.send(r.map(|_| ()).map_err(|e| format!("{e:#}")));
                wake();
            });
        }
        self.download = Some(Download {
            model: m,
            received,
            cancel,
            rx,
        });
    }

    /// Download finished? `Some(Ok)` / `Some(Err(message))`.
    pub fn poll_download(&mut self) -> Option<(Model, Result<(), String>)> {
        let d = self.download.as_ref()?;
        let r = d.rx.try_recv().ok()?;
        let m = d.model;
        self.download = None;
        if r.is_err() {
            // Cancelled or failed: don't ask again by itself.
            self.declined[m.index()] = true;
        }
        Some((m, r))
    }

    /// Finished masks / depth maps.
    pub fn poll(&mut self) -> Vec<Done> {
        let mut out = Vec::new();
        while let Ok(d) = self.rx.try_recv() {
            if self.pending.as_ref() == Some(&d.key) {
                self.pending = None;
            }
            match (&d.key, &d.result) {
                (Key::Depth { image_id }, Ok(m)) => self.depth_cache = Some((*image_id, m.clone())),
                (_, Err(_)) => self.failed.push(d.key.clone()),
                _ => {}
            }
            out.push(d);
        }
        out
    }

    /// Fills empty depth maps from the cache. Returns true when `s` changed.
    pub fn fill_cached_depth(&self, s: &mut Settings, image_id: u64) -> bool {
        match &self.depth_cache {
            Some((id, m)) if *id == image_id => fill_depth(s, m),
            _ => false,
        }
    }

    /// Starts the next computation `s` needs (one at a time). Call once per frame for the active image.
    pub fn request(&mut self, s: &Settings, image_id: u64, img: &Arc<ImageF32>) {
        if self.pending.is_some() {
            return;
        }
        for a in &s.local.list {
            let (key, model) = match &a.shape {
                LocalShape::Ai {
                    area,
                    prompts,
                    made_from,
                    ..
                } if prompts != made_from => (
                    Key::Mask {
                        image_id,
                        area: *area,
                        prompts: prompts.clone(),
                    },
                    Model::Segment,
                ),
                LocalShape::Depth { depth, .. } if depth.w == 0 => {
                    (Key::Depth { image_id }, Model::Depth)
                }
                _ => continue,
            };
            if self.failed.contains(&key) {
                continue;
            }
            if !model.file().is_present(&self.dir) {
                if self.download.is_none() && self.ask.is_none() && !self.declined[model.index()] {
                    self.ask = Some(model);
                }
                continue;
            }
            self.pending = Some(key.clone());
            let _ = self.tx.send(Job {
                key,
                img: img.clone(),
            });
            return;
        }
    }
}

/// Models the adjustments in `s` still need.
fn needed_models(s: &Settings) -> Vec<Model> {
    let mut v = Vec::new();
    for a in &s.local.list {
        match &a.shape {
            LocalShape::Ai {
                prompts, made_from, ..
            } if prompts != made_from => v.push(Model::Segment),
            LocalShape::Depth { depth, .. } if depth.w == 0 => v.push(Model::Depth),
            _ => {}
        }
    }
    v.dedup();
    v
}

fn fill_depth(s: &mut Settings, m: &MaskImage) -> bool {
    let mut changed = false;
    for a in &mut s.local.list {
        if let LocalShape::Depth { depth, .. } = &mut a.shape {
            if depth.w == 0 {
                *depth = m.clone();
                changed = true;
            }
        }
    }
    changed
}

impl Done {
    pub fn image_id(&self) -> u64 {
        match self.key {
            Key::Mask { image_id, .. } | Key::Depth { image_id } => image_id,
        }
    }
    pub fn error(&self) -> Option<&str> {
        self.result.as_ref().err().map(|s| s.as_str())
    }
}

/// Writes a finished result into `s`. Returns true when `s` changed.
pub fn apply(s: &mut Settings, d: &Done) -> bool {
    let Ok(m) = &d.result else { return false };
    match &d.key {
        Key::Depth { .. } => fill_depth(s, m),
        Key::Mask { area, prompts, .. } => {
            let mut changed = false;
            for a in &mut s.local.list {
                if let LocalShape::Ai {
                    area: ar,
                    prompts: p,
                    made_from,
                    mask,
                    ..
                } = &mut a.shape
                {
                    if ar == area && p == prompts && made_from != prompts {
                        *mask = m.clone();
                        *made_from = prompts.clone();
                        changed = true;
                    }
                }
            }
            changed
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Worker thread.

fn worker(dir: PathBuf, rx: Receiver<Job>, tx: Sender<Done>, wake: Arc<dyn Fn() + Send + Sync>) {
    let mut seg: Option<Segmenter> = None;
    let mut depth: Option<DepthEstimator> = None;
    let mut emb: Option<(u64, Embedding)> = None;
    for job in rx {
        let result = (|| -> anyhow::Result<MaskImage> {
            match &job.key {
                Key::Mask {
                    image_id,
                    area,
                    prompts,
                } => {
                    if !prompts.iter().any(|p| p.include) {
                        // Nothing added (only removals): an empty selection.
                        return Ok(empty_like(&job.img));
                    }
                    if seg.is_none() {
                        seg = Some(Segmenter::load(&SEGMENT.path(&dir))?);
                    }
                    let model = seg.as_ref().expect("loaded above");
                    if emb.as_ref().map(|e| e.0) != Some(*image_id) {
                        emb = None; // free the old one first
                        let (w, h, px) = to_rgb8(&job.img);
                        let e = model.embed(Rgb8 {
                            width: w,
                            height: h,
                            data: &px,
                        })?;
                        emb = Some((*image_id, e));
                    }
                    let e = &emb.as_ref().expect("set above").1;
                    let pts: Vec<Prompt> = prompts
                        .iter()
                        .map(|p| Prompt {
                            x: p.pos[0],
                            y: p.pos[1],
                            include: p.include,
                        })
                        .collect();
                    let pick = if *area { Pick::Area } else { Pick::Object };
                    Ok(to_mask(&model.mask(e, &pts, pick)?))
                }
                Key::Depth { .. } => {
                    if depth.is_none() {
                        depth = Some(DepthEstimator::load(&DEPTH.path(&dir))?);
                    }
                    let (w, h, px) = to_rgb8(&job.img);
                    let d = depth.as_ref().expect("loaded above").estimate(Rgb8 {
                        width: w,
                        height: h,
                        data: &px,
                    })?;
                    Ok(to_mask(&d))
                }
            }
        })();
        let _ = tx.send(Done {
            key: job.key,
            result: result.map_err(|e| format!("{e:#}")),
        });
        wake();
    }
}

/// The picture as 8-bit sRGB, at most [`AI_MASK_LONG_EDGE`] on its long side.
fn to_rgb8(img: &ImageF32) -> (usize, usize, Vec<u8>) {
    let small = img.downscale_to(AI_MASK_LONG_EDGE);
    let px = small
        .data
        .iter()
        .flat_map(|p| p.map(|v| (linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0).round() as u8))
        .collect();
    (small.w as usize, small.h as usize, px)
}

fn to_mask(m: &Map) -> MaskImage {
    MaskImage {
        w: m.width as u32,
        h: m.height as u32,
        data: Arc::new(
            m.data
                .iter()
                .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
                .collect(),
        ),
    }
}

fn empty_like(img: &ImageF32) -> MaskImage {
    let s = img.downscale_to(AI_MASK_LONG_EDGE);
    MaskImage {
        w: s.w,
        h: s.h,
        data: Arc::new(vec![0; (s.w * s.h) as usize]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use silverazo_core::settings::LocalAdj;

    fn mask(v: u8) -> MaskImage {
        MaskImage {
            w: 2,
            h: 1,
            data: Arc::new(vec![v; 2]),
        }
    }

    #[test]
    fn results_fill_only_the_matching_selection() {
        let mut s = Settings::neutral();
        s.local.present = true;
        s.local.list = vec![
            LocalAdj::new("a".into(), LocalShape::ai(false, [0.2, 0.2], true)),
            LocalAdj::new("b".into(), LocalShape::ai(false, [0.7, 0.7], true)),
            LocalAdj::new("d".into(), LocalShape::depth()),
        ];
        assert_eq!(needed_models(&s), vec![Model::Segment, Model::Depth]);
        let prompts = match &s.local.list[1].shape {
            LocalShape::Ai { prompts, .. } => prompts.clone(),
            _ => unreachable!(),
        };
        let d = Done {
            key: Key::Mask {
                image_id: 1,
                area: false,
                prompts,
            },
            result: Ok(mask(200)),
        };
        assert!(apply(&mut s, &d));
        // Applying again changes nothing (the mask is now up to date).
        assert!(!apply(&mut s, &d));
        match (&s.local.list[0].shape, &s.local.list[1].shape) {
            (
                LocalShape::Ai { mask: a, .. },
                LocalShape::Ai {
                    mask: b,
                    made_from,
                    prompts,
                    ..
                },
            ) => {
                assert_eq!(a.w, 0);
                assert_eq!(b.data[0], 200);
                assert_eq!(made_from, prompts);
            }
            _ => unreachable!(),
        }
        let dd = Done {
            key: Key::Depth { image_id: 1 },
            result: Ok(mask(90)),
        };
        assert!(apply(&mut s, &dd));
        assert_eq!(needed_models(&s), vec![Model::Segment]);
    }

    /// The whole path on a real photo: clicks → worker → masks in the settings → rendered picture.
    /// `SILVERAZO_MODELS` = folder with both models, `SILVERAZO_TEST_PHOTO` = a test photo,
    /// `SILVERAZO_TEST_OUT` = folder for the result images.
    #[test]
    #[ignore = "needs the AI models and a photo (see the doc comment)"]
    fn end_to_end_on_a_photo() {
        use silverazo_core::settings::LocalAdj;
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
        let (models, photo, out) = (
            PathBuf::from(env("SILVERAZO_MODELS")),
            PathBuf::from(env("SILVERAZO_TEST_PHOTO")),
            PathBuf::from(env("SILVERAZO_TEST_OUT")),
        );
        let full = Arc::new(azo_io::load(&photo).unwrap().image);
        let proxy = full.downscale_to(1600);
        let mut ai = AiState::with_dir(models, || {});
        let mut s = Settings::neutral();
        s.local.present = true;
        // Brighten the dog (object), darken what is far away (depth).
        let mut dog = LocalAdj::new("dog".into(), LocalShape::ai(false, [0.42, 0.55], true));
        dog.values.brightness = 60.0;
        let mut far = LocalAdj::new("far".into(), LocalShape::depth());
        if let LocalShape::Depth { trap, .. } = &mut far.shape {
            *trap = [0.0, 0.0, 0.25, 0.45];
        }
        far.values.brightness = -70.0;
        s.local.list = vec![dog, far];
        let t = std::time::Instant::now();
        while !needed_models(&s).is_empty() {
            assert!(t.elapsed().as_secs() < 120, "AI work took too long");
            ai.request(&s, 1, &full);
            for d in ai.poll() {
                assert!(d.error().is_none(), "{:?}", d.error());
                apply(&mut s, &d);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        println!("masks ready in {:.1?}", t.elapsed());
        for (i, a) in s.local.list.iter().enumerate() {
            let m = match &a.shape {
                LocalShape::Ai { mask, .. } => mask,
                LocalShape::Depth { depth, .. } => depth,
                _ => unreachable!(),
            };
            let mean = m.data.iter().map(|&v| v as f64).sum::<f64>() / m.data.len() as f64;
            println!("adjustment {i}: {}x{}, mean {mean:.1}", m.w, m.h);
            assert!(m.w == 1024 && mean > 5.0 && mean < 250.0);
        }
        // The settings (with masks) survive a save as JSON, as in "Save and edit later".
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.local.list, s.local.list);
        let save = |name: &str, s: &Settings| {
            let img = crate::tasks::render_full(&proxy, &proxy, s);
            azo_io::save(&out.join(name), &img, Default::default()).unwrap();
        };
        let mut off = s.clone();
        off.local.enabled = false;
        save("ai_before.jpg", &off);
        save("ai_after.jpg", &s);
    }

    #[test]
    fn pictures_are_shrunk_for_the_models() {
        let img = ImageF32 {
            w: 3000,
            h: 1500,
            data: vec![[0.5, 0.5, 0.5]; 3000 * 1500],
        };
        let (w, h, px) = to_rgb8(&img);
        assert_eq!((w, h), (1024, 512));
        assert_eq!(px.len(), w * h * 3);
        assert!((px[0] as i32 - 188).abs() <= 1); // linear 0.5 → sRGB ≈ 0.735
    }
}
