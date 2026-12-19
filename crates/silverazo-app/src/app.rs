//! The Silverazo window (BUILD_PLAN §9): menu bar, toolbar, left panel, image view, right panel, bottom
//! bar, toasts, preferences and about windows. This file wires the parts together; pixel work runs in
//! the render worker (`render.rs`) and background tasks (`tasks.rs`).

use crate::history::{History, Snapshots};
use crate::i18n::{tr, trf};
use crate::left::{self, LeftAction, LeftIn, LeftState, SavePresetDialog, SaveResult, Thumbs};
use crate::library::Library;
use crate::local_ui::{self, ImageGeo, LocalUi};
use crate::panel::{self, Action, PanelIn, PanelOut, PanelState};
use crate::prefs::{
    reference_combo, Background, CompareMode, ExportFormat, Prefs, PrefsAction, PrefsTab,
    PrefsWindow, PreviewQuality,
};
use crate::render::{self, Before, Display, Done, Histogram, Job, Purpose, Source};
use crate::tasks::{self, LoadedImage, Msg, Origin};
use crate::view::{self, Layers, View, ZoomMode, ZOOM_STEPS};
use crate::widgets::Edit;
use crossbeam_channel::{Receiver, Sender};
use egui::{Color32, ColorImage, Key, Modifiers, TextureHandle, TextureOptions};
use silverazo_core::pipeline::Region;
use silverazo_core::settings::{ReferenceImage, Settings};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Idle time after the last change before the full-quality preview and 1:1 detail are rendered.
const IDLE: Duration = Duration::from_millis(250);
/// Largest region rendered at 1:1 for the detail view (pixels).
const MAX_TILE_PIXELS: u64 = 16_000_000;
/// The same limit in the full-screen preview, where the sharp render may take a moment longer.
const MAX_TILE_PIXELS_FULLSCREEN: u64 = 64_000_000;

/// 1:1 renders shown on top of the proxy.
struct RegionTex {
    generation: u64,
    region: Region,
    after: TextureHandle,
    before: TextureHandle,
}

/// Image currently being edited.
struct Doc {
    img: LoadedImage,
    src: Arc<Source>,
    original_tex: TextureHandle,
    neutral_tex: Option<TextureHandle>,
    after_tex: Option<TextureHandle>,
    /// Latest preview (for overlays).
    after: Option<Display>,
    histogram: Option<Histogram>,
    tile: Option<RegionTex>,
    loupe: Option<RegionTex>,
    save_path: Option<PathBuf>,
    /// History step shown on the "before" side: (tag, texture).
    step_tex: Option<(u64, TextureHandle)>,
    step_requested: u64,
}

/// An open image that is not the one being edited (multi-image scroller). Switching swaps it with the
/// active fields of [`SilverazoApp`] (`doc`, `settings`, `history`, …).
struct Parked {
    doc: Doc,
    settings: Settings,
    history: History,
    snapshots: Snapshots,
    before_step: Option<usize>,
    local: LocalUi,
    edit_later: bool,
}

/// What the overlay texture was built from: preview generation, shadow/highlight clipping, zone.
type OverlayKey = (u64, bool, bool, Option<u8>);

struct Toast {
    text: String,
    error: bool,
    until: Instant,
}

/// Compare mode and zoom (mode, value, centre) of the editor while the full-screen preview shows.
struct EditorView {
    compare: CompareMode,
    mode: ZoomMode,
    zoom: f32,
    center: egui::Vec2,
}

pub struct SilverazoApp {
    prefs: Prefs,
    prefs_window: Option<PrefsWindow>,
    about: bool,
    settings: Settings,
    history: History,
    snapshots: Snapshots,
    /// Snapshot list UI: (index, new name) being renamed; (index, delete?) waiting for confirmation.
    snap_rename: Option<(usize, String)>,
    snap_confirm: Option<(usize, bool)>,
    /// Snapshot list open: (window position, arrow button rect).
    snap_open: Option<(egui::Pos2, egui::Rect)>,
    /// Hover previews requested by any panel this frame (applied once per frame).
    frame_hover: Option<Settings>,
    library: Library,
    thumbs: Thumbs,
    save_dialog: Option<SavePresetDialog>,
    /// History step shown on the "before" side in compare mode (None = the reference image).
    before_step: Option<usize>,
    doc: Option<Doc>,
    /// The other open images in scroller order, without the active one, which sits at `active_slot`.
    others: Vec<Parked>,
    active_slot: usize,
    /// "Save and edit later" is ticked for the active image.
    edit_later: bool,
    /// An edit-later TIFF was opened; asking whether to continue editing it.
    later_prompt: Option<Box<LoadedImage>>,
    next_image_id: u64,
    view: View,
    /// Full-screen preview: only the finished photo. Holds the view to go back to.
    fullscreen: Option<EditorView>,
    panel: PanelState,
    left: LeftState,
    local: LocalUi,
    background: Background,
    reference: ReferenceImage,
    generation: u64,
    shown_generation: u64,
    last_render_ms: f64,
    /// The last preview was rendered on the small proxy; render the full one after `IDLE`.
    needs_full: bool,
    last_change: Instant,
    /// Settings shown while hovering a preset or dropdown entry.
    hover: Option<Settings>,
    /// Region and generation of the last tile / loupe request.
    tile_requested: Option<(u64, Region)>,
    loupe_requested: Option<(u64, Region)>,
    last_view: (f32, egui::Vec2, egui::Vec2),
    view_changed_at: Instant,
    hover_pos: Option<egui::Pos2>,
    hover_moved_at: Instant,
    loupe_spot: Option<egui::Pos2>,
    overlay: Option<(OverlayKey, TextureHandle)>,
    quick_button: bool,
    job_tx: Sender<Job>,
    done_rx: Receiver<Done>,
    msg_tx: Sender<Msg>,
    msg_rx: Receiver<Msg>,
    busy: Option<String>,
    toasts: Vec<Toast>,
    linked: bool,
    /// Notification-area icon, while "keep running in the notification area" is on.
    tray: Option<crate::tray::Tray>,
    /// Quit was chosen in the tray menu: let the window close for real.
    quitting: bool,
    /// Started with `--tray` by a launcher: go to the background after the first frame.
    start_in_background: bool,
    _hotkey: Option<global_hotkey::GlobalHotKeyManager>,
    /// AI masks: worker, model downloads.
    ai: crate::ai::AiState,
    ctx: egui::Context,
}

/// Starting settings: neutral, with Color Filter and Basic Adjustments open.
fn start_settings() -> Settings {
    let mut s = Settings::neutral();
    s.color_filter.present = true;
    s.basic.present = true;
    s
}

impl SilverazoApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        prefs: Prefs,
        linked: bool,
        background: bool,
        files: Vec<PathBuf>,
        msg: (Sender<Msg>, Receiver<Msg>),
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        let wake = {
            let c = ctx.clone();
            move || c.request_repaint()
        };
        let (job_tx, done_rx) = render::spawn(wake.clone());
        let (msg_tx, msg_rx) = msg;
        let mut toasts = Vec::new();
        let hotkey = match tasks::register_hotkey(msg_tx.clone(), wake) {
            Ok(m) => Some(m),
            Err(e) => {
                toasts.push(Toast {
                    text: trf("toast.hotkey_unavailable", &[&format!("{e:#}")]),
                    error: true,
                    until: Instant::now() + Duration::from_secs(6),
                });
                None
            }
        };
        let settings = start_settings();
        let mut app = Self {
            view: View::new(prefs.start_compare(), prefs.start_zoom()),
            fullscreen: None,
            background: prefs.start_background(),
            reference: prefs.reference,
            prefs,
            prefs_window: None,
            about: false,
            history: History::new(tr("history.open"), settings.clone()),
            settings,
            snapshots: Snapshots::default(),
            snap_rename: None,
            snap_confirm: None,
            snap_open: None,
            frame_hover: None,
            library: Library::load(),
            thumbs: Thumbs::default(),
            save_dialog: None,
            before_step: None,
            doc: None,
            others: Vec::new(),
            active_slot: 0,
            edit_later: false,
            later_prompt: None,
            next_image_id: 1,
            panel: PanelState::default(),
            left: LeftState::default(),
            local: LocalUi::default(),
            generation: 0,
            shown_generation: 0,
            last_render_ms: 0.0,
            needs_full: false,
            last_change: Instant::now(),
            hover: None,
            tile_requested: None,
            loupe_requested: None,
            last_view: (0.0, egui::Vec2::ZERO, egui::Vec2::ZERO),
            view_changed_at: Instant::now(),
            hover_pos: None,
            hover_moved_at: Instant::now(),
            loupe_spot: None,
            overlay: None,
            quick_button: false,
            job_tx,
            done_rx,
            msg_tx,
            msg_rx,
            busy: None,
            toasts,
            linked,
            tray: None,
            quitting: false,
            start_in_background: background,
            _hotkey: hotkey,
            ai: {
                let c = ctx.clone();
                crate::ai::AiState::new(move || c.request_repaint())
            },
            ctx,
        };
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    crate::tray::set_window(w.hwnd.get());
                }
            }
        }
        app.sync_tray();
        app.open_paths(files);
        app
    }

    // ---- helpers ------------------------------------------------------------------------------

    fn run_task<F>(&mut self, label: &str, f: F)
    where
        F: FnOnce() -> anyhow::Result<Msg> + Send + 'static,
    {
        self.busy = Some(label.to_string());
        let c = self.ctx.clone();
        tasks::spawn(&self.msg_tx, move || c.request_repaint(), f);
    }

    /// Adds or removes the tray icon to match the preference.
    fn sync_tray(&mut self) {
        match (self.prefs.keep_in_tray, self.tray.is_some()) {
            (true, false) => {
                let c = self.ctx.clone();
                match crate::tray::create(self.msg_tx.clone(), move || c.request_repaint()) {
                    Ok(t) => self.tray = Some(t),
                    Err(e) => self.toast(trf("toast.tray_failed", &[&format!("{e:#}")]), true),
                }
            }
            (false, true) => self.tray = None,
            _ => {}
        }
    }

    /// After Apply/Cancel in linked mode: back to the tray if it is on, else minimise.
    fn send_to_background(&mut self) {
        self.set_fullscreen(false);
        if self.tray.is_some() {
            self.save_prefs();
            crate::tray::hide();
        } else {
            self.ctx
                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    /// Starts or ends the full-screen preview: the finished photo alone on black, fitted to the screen.
    /// Ending it restores the compare mode and the zoom.
    fn set_fullscreen(&mut self, on: bool) {
        if on == self.fullscreen.is_some() || (on && self.doc.is_none()) {
            return;
        }
        if on {
            self.fullscreen = Some(EditorView {
                compare: self.view.compare,
                mode: self.view.mode,
                zoom: self.view.zoom,
                center: self.view.center,
            });
            self.view.compare = CompareMode::Single;
            self.view.set_fit();
            self.view.placing_center = false;
            self.snap_open = None;
            self.toast(tr("fullscreen.hint"), false);
        } else if let Some(v) = self.fullscreen.take() {
            self.view.compare = v.compare;
            self.view.mode = v.mode;
            self.view.zoom = v.zoom;
            self.view.center = v.center;
        }
        // The sharp render has another size now.
        self.tile_requested = None;
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toasts.push(Toast {
            text: text.into(),
            error,
            until: Instant::now() + Duration::from_secs(if error { 6 } else { 3 }),
        });
    }

    fn save_prefs(&mut self) {
        self.prefs.last.background = self.background;
        // The full-screen preview has its own view; the editor's is the one to remember.
        if self.fullscreen.is_none() {
            self.prefs.last.compare = self.view.compare;
            self.prefs.last.zoom = self.view.as_pref();
        }
        if let Err(e) = self.prefs.save() {
            self.toast(trf("toast.prefs_not_saved", &[&format!("{e:#}")]), true);
        }
    }

    /// Queues a preview of the current (or hovered) settings.
    fn request_preview(&mut self, small: bool) {
        let Some(doc) = &self.doc else { return };
        let small = small || self.prefs.preview_quality == PreviewQuality::Lower;
        self.generation += 1;
        self.needs_full = small && self.prefs.preview_quality == PreviewQuality::Adaptive;
        let _ = self.job_tx.send(Job::Preview {
            generation: self.generation,
            src: doc.src.clone(),
            settings: self.hover.clone().unwrap_or_else(|| self.settings.clone()),
            small,
        });
    }

    /// Reacts to an edit from any widget.
    fn edited(&mut self, e: Edit, label: &str) {
        if e.changed {
            self.settings.clamp();
            self.last_change = Instant::now();
            self.request_preview(e.dragging);
        }
        if e.committed {
            self.history.commit(label, &self.settings);
        }
    }

    fn set_settings(&mut self, s: Settings, label: Option<&str>) {
        self.settings = s;
        self.settings.clamp();
        if let Some(l) = label {
            self.history.commit(l, &self.settings);
        }
        self.last_change = Instant::now();
        self.request_preview(false);
    }

    /// Settings of the History step chosen for the "before" side, if any.
    fn before_step_settings(&self) -> Option<&Settings> {
        if self.view.compare == CompareMode::Single {
            return None;
        }
        self.before_step
            .and_then(|i| self.history.steps().get(i))
            .map(|s| &s.settings)
    }

    fn before_kind(&self) -> Before {
        if let Some(s) = self.before_step_settings() {
            return Before::Step(Box::new(s.clone()));
        }
        match self.reference {
            ReferenceImage::Original => Before::Original,
            ReferenceImage::NeutralBw => Before::NeutralBw,
        }
    }

    fn save_library(&mut self) {
        if let Err(e) = self.library.save() {
            self.toast(trf("toast.library_not_saved", &[&format!("{e:#}")]), true);
        }
    }

    /// Remembers the current settings in Last Edits (on Save, Export and Apply).
    fn record_last_edit(&mut self) {
        self.library.record_last_edit(&self.settings);
        self.save_library();
    }

    fn take_snapshot(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let name = self.snapshots.take(tr("snapshot.prefix"), &self.settings);
        self.toast(trf("toast.snapshot", &[&name]), false);
    }

    /// Queues the thumbnails the left panel asked for.
    fn queue_thumbs(&mut self) {
        let Some(doc) = &self.doc else {
            self.thumbs.wanted.clear();
            return;
        };
        for (key, h, s) in std::mem::take(&mut self.thumbs.wanted) {
            self.thumbs.mark_queued(&key, h);
            let _ = self.job_tx.send(Job::Thumb {
                src: doc.src.clone(),
                key: Thumbs::job_key(&key, h),
                settings: s,
            });
        }
    }

    /// Asks for the History-step "before" image when the chosen step changes.
    fn sync_before_step(&mut self) {
        if self
            .before_step
            .is_some_and(|i| i >= self.history.steps().len())
        {
            self.before_step = None;
        }
        let Some(s) = self.before_step_settings().cloned() else {
            return;
        };
        let Some(doc) = &mut self.doc else { return };
        let tag = left::settings_hash(&s) ^ doc.src.image_id;
        let have = doc.step_tex.as_ref().map(|(t, _)| *t);
        if have != Some(tag) && doc.step_requested != tag {
            doc.step_requested = tag;
            let _ = self.job_tx.send(Job::BeforeStep {
                tag,
                src: doc.src.clone(),
                settings: s,
            });
        }
    }

    /// A newly opened photo: it keeps the current global look (film, filters, tones…), but local
    /// adjustments (control points, lines, polygons, AI selections) belong to the previous image's
    /// content and start empty.
    fn set_fresh_image(&mut self, img: LoadedImage) {
        self.set_image(img, None);
    }

    /// Makes `img` the active image. Its settings are `restored` (an edit-later file) or else the
    /// current ones without local adjustments. They are set only after the previous image has been
    /// parked, so that one keeps its own settings.
    fn set_image(&mut self, img: LoadedImage, restored: Option<Settings>) {
        if img.add {
            if let Some(cur) = self.park_active() {
                self.others.insert(self.active_slot, cur);
                self.active_slot = self.others.len();
            }
        }
        match restored {
            Some(s) => {
                self.settings = s;
                self.settings.clamp();
            }
            None => self.settings.local = Default::default(),
        }
        self.edit_later = false;
        let p = &img.proxy;
        let original_tex = self.ctx.load_texture(
            "original",
            ColorImage::from_rgb([p.w as usize, p.h as usize], &p.to_srgb8()),
            TextureOptions::LINEAR,
        );
        let small = Arc::new(img.full.downscale_to(tasks::SMALL_LONG_EDGE));
        let thumb = Arc::new(img.proxy.downscale_to(render::THUMB_LONG_EDGE));
        let src = Arc::new(Source {
            image_id: self.next_image_id,
            full: img.full.clone(),
            proxy: img.proxy.clone(),
            small,
            thumb,
        });
        self.thumbs.reset(self.next_image_id);
        self.next_image_id += 1;
        if let Origin::File(path) = &img.origin {
            self.prefs.add_recent(path.clone());
            self.save_prefs();
        }
        self.view.reset_for(img.full.w, img.full.h);
        let name = img.name.clone();
        self.local.reset();
        self.doc = Some(Doc {
            img,
            src: src.clone(),
            original_tex,
            neutral_tex: None,
            after_tex: None,
            after: None,
            histogram: None,
            tile: None,
            loupe: None,
            save_path: None,
            step_tex: None,
            step_requested: 0,
        });
        self.tile_requested = None;
        self.loupe_requested = None;
        self.loupe_spot = None;
        self.overlay = None;
        self.history = History::new(tr("history.open"), self.settings.clone());
        self.snapshots = Snapshots::default();
        self.before_step = None;
        let _ = self.job_tx.send(Job::Reference { src });
        self.toast(trf("toast.opened", &[&name]), false);
        self.request_preview(false);
    }

    fn handle_messages(&mut self) {
        while let Ok(m) = self.msg_rx.try_recv() {
            self.busy = None;
            match m {
                Msg::Loaded(img) if img.later.is_some() => self.later_prompt = Some(img),
                Msg::Loaded(img) => {
                    let from_pc = matches!(img.origin, Origin::PhotoCraft(_));
                    self.set_fresh_image(*img);
                    if from_pc {
                        self.bring_to_front();
                    }
                }
                Msg::Info(t) => self.toast(t, false),
                Msg::Error(t) => self.toast(t, true),
                Msg::Exported(name) => self.toast(trf("toast.exported", &[&name]), false),
                Msg::Applied(t) => {
                    self.close_doc();
                    self.toast(t, false);
                    self.send_to_background();
                }
                Msg::Quit => {
                    self.quitting = true;
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Msg::FetchRequested => self.fetch(),
                Msg::Show => self.bring_to_front(),
                Msg::Saved { ids, text, error } => {
                    if !text.is_empty() {
                        self.toast(text, error);
                    }
                    self.close_ids(&ids);
                }
                Msg::OpenFiles(files) => self.open_paths(files),
            }
        }
        while let Ok(done) = self.done_rx.try_recv() {
            let Some(doc) = &mut self.doc else { continue };
            match done {
                Done::Preview {
                    generation,
                    image,
                    histogram,
                    small,
                    millis,
                } => {
                    if generation < self.shown_generation {
                        continue;
                    }
                    self.shown_generation = generation;
                    self.last_render_ms = millis;
                    let ci = image.color_image();
                    match &mut doc.after_tex {
                        Some(t) if t.resolution() == ci.resolution() => {
                            t.set(ci, TextureOptions::LINEAR)
                        }
                        _ => {
                            doc.after_tex =
                                Some(self.ctx.load_texture("after", ci, TextureOptions::LINEAR))
                        }
                    }
                    doc.after = Some(image);
                    doc.histogram = Some(histogram);
                    if small {
                        // Detail renders of older settings no longer match.
                        doc.tile = None;
                    }
                }
                Done::Reference { image_id, image } => {
                    if image_id == doc.src.image_id {
                        doc.neutral_tex = Some(self.ctx.load_texture(
                            "neutral",
                            image.color_image(),
                            TextureOptions::LINEAR,
                        ));
                    }
                }
                Done::BeforeStep { tag, image } => {
                    if tag == doc.step_requested {
                        let t = self.ctx.load_texture(
                            "before_step",
                            image.color_image(),
                            TextureOptions::LINEAR,
                        );
                        doc.step_tex = Some((tag, t));
                    }
                }
                Done::Thumb {
                    image_id,
                    key,
                    image,
                } => {
                    let t = self.ctx.load_texture(
                        format!("thumb_{key}"),
                        image.color_image(),
                        TextureOptions::LINEAR,
                    );
                    self.thumbs.done(image_id, &key, t);
                }
                Done::Region {
                    generation,
                    purpose,
                    region,
                    after,
                    before,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    let opts = TextureOptions::LINEAR;
                    let rt = RegionTex {
                        generation,
                        region,
                        after: self
                            .ctx
                            .load_texture("tile_after", after.color_image(), opts),
                        before: self
                            .ctx
                            .load_texture("tile_before", before.color_image(), opts),
                    };
                    match purpose {
                        Purpose::Tile => doc.tile = Some(rt),
                        Purpose::Loupe => doc.loupe = Some(rt),
                    }
                }
            }
        }
    }

    fn bring_to_front(&self) {
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    // ---- actions ------------------------------------------------------------------------------

    /// Opens files next to the images already open (scroller); nothing open is ever replaced.
    fn open_paths(&mut self, paths: Vec<PathBuf>) {
        for p in paths {
            self.run_task(tr("busy.opening"), move || tasks::open_file(p, true));
        }
    }

    fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter(tr("dialog.images"), &["jpg", "jpeg", "png", "tif", "tiff"])
            .pick_files()
        {
            self.open_paths(p);
        }
    }

    // ---- several open images ----------------------------------------------------------------

    /// Takes the active image out of the editor (to park it in `others`).
    fn park_active(&mut self) -> Option<Parked> {
        let doc = self.doc.take()?;
        let fresh = History::new(tr("history.open"), self.settings.clone());
        Some(Parked {
            doc,
            settings: self.settings.clone(),
            history: std::mem::replace(&mut self.history, fresh),
            snapshots: std::mem::take(&mut self.snapshots),
            before_step: self.before_step.take(),
            local: std::mem::take(&mut self.local),
            edit_later: std::mem::replace(&mut self.edit_later, false),
        })
    }

    /// Makes a parked image the active one.
    fn activate(&mut self, p: Parked) {
        let mut doc = p.doc;
        doc.tile = None;
        doc.loupe = None;
        doc.step_tex = None;
        if doc.neutral_tex.is_none() {
            // Its reference render may have finished while it was parked.
            let _ = self.job_tx.send(Job::Reference {
                src: doc.src.clone(),
            });
        }
        self.thumbs.reset(doc.src.image_id);
        self.view.reset_for(doc.img.full.w, doc.img.full.h);
        self.doc = Some(doc);
        self.settings = p.settings;
        self.history = p.history;
        self.snapshots = p.snapshots;
        self.before_step = p.before_step;
        self.local = p.local;
        self.edit_later = p.edit_later;
        self.hover = None;
        self.tile_requested = None;
        self.loupe_requested = None;
        self.loupe_spot = None;
        self.overlay = None;
        self.request_preview(false);
    }

    /// Shows the image at scroller position `i`.
    fn switch_to(&mut self, i: usize) {
        if i == self.active_slot || i > self.others.len() {
            return;
        }
        let Some(cur) = self.park_active() else {
            return;
        };
        self.others.insert(self.active_slot, cur);
        let p = self.others.remove(i);
        self.active_slot = i;
        self.activate(p);
    }

    /// Every open image in scroller order: (image, is it the active one).
    fn open_images(&self) -> Vec<(&Doc, bool)> {
        let mut v: Vec<(&Doc, bool)> = self.others.iter().map(|p| (&p.doc, false)).collect();
        if let Some(d) = &self.doc {
            v.insert(self.active_slot.min(v.len()), (d, true));
        }
        v
    }

    /// Closes the images with these ids (after Save / Save All).
    fn close_ids(&mut self, ids: &[u64]) {
        let mut i = 0;
        while i < self.others.len() {
            if ids.contains(&self.others[i].doc.src.image_id) {
                self.others.remove(i);
                if i < self.active_slot {
                    self.active_slot -= 1;
                }
            } else {
                i += 1;
            }
        }
        self.active_slot = self.active_slot.min(self.others.len());
        if self
            .doc
            .as_ref()
            .is_some_and(|d| ids.contains(&d.src.image_id))
        {
            self.close_doc();
        }
    }

    fn fetch(&mut self) {
        self.run_task(tr("busy.fetching"), tasks::fetch_from_photocraft);
    }

    fn stem(doc: &Doc) -> String {
        let n = match &doc.img.origin {
            Origin::File(p) => p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            _ => doc.img.name.clone(),
        };
        n.replace(['/', '\\', ':', '(', ')'], "").trim().to_string()
    }

    /// Where Save writes without asking: the file the image came from (or was last saved to).
    fn file_path(doc: &Doc) -> Option<PathBuf> {
        doc.save_path.clone().or_else(|| match &doc.img.origin {
            Origin::File(p) => Some(p.clone()),
            _ => None,
        })
    }

    fn is_tiff(p: &std::path::Path) -> bool {
        azo_io::Format::from_path(p).ok() == Some(azo_io::Format::Tiff)
    }

    fn save_job(doc: &Doc, settings: &Settings, path: PathBuf, edit_later: bool) -> tasks::SaveJob {
        tasks::SaveJob {
            id: doc.src.image_id,
            full: doc.img.full.clone(),
            proxy: doc.img.proxy.clone(),
            settings: settings.clone(),
            edit_later: edit_later && Self::is_tiff(&path),
            path,
            bit_depth: doc.img.bit_depth.max(8),
            meta: doc.img.meta.clone(),
        }
    }

    /// Save (BUILD_PLAN §10): overwrites the file in its own format, then closes the image. Save As, an
    /// image without a file, or "Save and edit later" on a JPEG/PNG asks for a name first.
    fn save(&mut self, save_as: bool) {
        let Some(doc) = &self.doc else { return };
        let later = self.edit_later;
        let path = match Self::file_path(doc) {
            Some(p) if !save_as && (!later || Self::is_tiff(&p)) => Some(p),
            _ => {
                let mut d = rfd::FileDialog::new();
                d = if later {
                    // Only TIFF can keep the original and the settings.
                    d.add_filter("TIFF", &["tif"])
                        .set_file_name(format!("{}.tif", Self::stem(doc)))
                } else {
                    d.add_filter("TIFF", &["tif"])
                        .add_filter("JPEG", &["jpg"])
                        .add_filter("PNG", &["png"])
                        .set_file_name(format!("{}_SLZ.tif", Self::stem(doc)))
                };
                if let Origin::File(src) = &doc.img.origin {
                    if let Some(dir) = src.parent() {
                        d = d.set_directory(dir);
                    }
                }
                d.save_file()
            }
        };
        let Some(path) = path else { return };
        let doc = self.doc.as_mut().unwrap();
        doc.save_path = Some(path.clone());
        let job = Self::save_job(doc, &self.settings, path, later);
        self.run_task(tr("busy.saving"), move || tasks::save_files(vec![job]));
        self.record_last_edit();
    }

    /// Where Save All writes an image without asking. "Save and edit later" on a JPEG/PNG writes a TIFF
    /// next to it (numbered if that name is taken). `None` for images without a file (clipboard).
    fn save_all_path(doc: &Doc, later: bool) -> Option<PathBuf> {
        let p = Self::file_path(doc)?;
        if !later || Self::is_tiff(&p) {
            return Some(p);
        }
        let tif = p.with_extension("tif");
        if !tif.exists() {
            return Some(tif);
        }
        let stem = p.file_stem()?.to_string_lossy().into_owned();
        Some(tasks::quick_export_path(p.parent()?, &stem, "tif"))
    }

    /// Save All: every open image that came from a file is saved in place and closed.
    fn save_all(&mut self) {
        let Some(doc) = &self.doc else { return };
        let mut jobs = Vec::new();
        let mut skipped = 0;
        let all = std::iter::once((doc, &self.settings, self.edit_later)).chain(
            self.others
                .iter()
                .map(|p| (&p.doc, &p.settings, p.edit_later)),
        );
        for (doc, s, later) in all {
            match Self::save_all_path(doc, later) {
                Some(path) => jobs.push(Self::save_job(doc, s, path, later)),
                None => skipped += 1,
            }
        }
        if skipped > 0 {
            self.toast(trf("toast.save_all_skipped", &[&skipped]), false);
        }
        if jobs.is_empty() {
            return;
        }
        self.run_task(tr("busy.saving"), move || tasks::save_files(jobs));
        self.record_last_edit();
    }

    fn quick_export(&mut self, format: ExportFormat) {
        let Some(doc) = &self.doc else { return };
        let q = &self.prefs.quick_export;
        let dir = q
            .folder
            .clone()
            .or_else(|| match &doc.img.origin {
                Origin::File(p) => p.parent().map(|d| d.to_path_buf()),
                _ => None,
            })
            .or_else(|| {
                directories::UserDirs::new().and_then(|u| u.picture_dir().map(|p| p.to_path_buf()))
            })
            .unwrap_or_else(std::env::temp_dir);
        let path = tasks::quick_export_path(&dir, &Self::stem(doc), format.ext());
        let (full, proxy, s, meta, jq) = (
            doc.img.full.clone(),
            doc.img.proxy.clone(),
            self.settings.clone(),
            doc.img.meta.clone(),
            q.jpeg_quality,
        );
        self.run_task(tr("busy.exporting"), move || {
            tasks::quick_export(full, proxy, s, path, format, jq, meta)
        });
        self.record_last_edit();
    }

    fn apply(&mut self) {
        let Some(doc) = &self.doc else { return };
        let (full, proxy, s) = (
            doc.img.full.clone(),
            doc.img.proxy.clone(),
            self.settings.clone(),
        );
        match doc.img.origin.clone() {
            Origin::PhotoCraft(from) => {
                self.run_task(tr("busy.sending"), move || {
                    tasks::apply_to_photocraft(full, proxy, s, from)
                });
                self.record_last_edit();
            }
            Origin::Clipboard => {
                self.run_task(tr("busy.copying"), move || {
                    tasks::apply_to_clipboard(full, proxy, s)
                });
                self.record_last_edit();
            }
            Origin::File(_) if !self.others.is_empty() => self.save_all(),
            Origin::File(_) => self.save(false),
        }
    }

    /// Edit › Apply Last Edit.
    fn apply_last_edit(&mut self) {
        if let Some(e) = self.library.last_edits.first().cloned() {
            self.set_settings(e.settings, Some(tr("menu.apply_last_edit")));
        }
    }

    /// Local Adjustments › Import Masks…: a grayscale image becomes a mask (white = full effect).
    fn import_mask(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("dialog.images"), &["png", "tif", "tiff", "jpg", "jpeg"])
            .pick_file()
        else {
            return;
        };
        match azo_io::load(&path) {
            Ok(img) => {
                let mask = silverazo_core::local::mask::mask_from_image(&img.image);
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let mut a = silverazo_core::settings::LocalAdj::new(
                    local_ui::next_name(
                        &self.settings.local.list,
                        silverazo_core::settings::LocalTool::Imported,
                    ),
                    silverazo_core::settings::LocalShape::Imported { name, mask },
                );
                a.enabled = true;
                self.settings.local.present = true;
                self.settings.local.list.push(a);
                self.local.selected = Some(self.settings.local.list.len() - 1);
                self.set_settings(self.settings.clone(), Some(tr("history.local")));
            }
            Err(e) => self.toast(trf("toast.import_mask_failed", &[&format!("{e:#}")]), true),
        }
    }

    /// Closes the active image; the next open image (if any) becomes active.
    fn close_doc(&mut self) {
        self.doc = None;
        if !self.others.is_empty() {
            let i = self.active_slot.min(self.others.len() - 1);
            let p = self.others.remove(i);
            self.active_slot = i;
            self.activate(p);
            return;
        }
        self.active_slot = 0;
        self.edit_later = false;
        self.thumbs.reset(0);
        self.snapshots = Snapshots::default();
        self.before_step = None;
    }

    /// Answer to "Continue editing?" for an edit-later TIFF.
    fn finish_later_prompt(&mut self, continue_editing: bool) {
        let Some(mut img) = self.later_prompt.take() else {
            return;
        };
        let Some((mut orig, settings)) = img.later.take() else {
            return;
        };
        if !continue_editing {
            self.set_fresh_image(*img);
            return;
        }
        let path = match &img.origin {
            Origin::File(p) => Some(p.clone()),
            _ => None,
        };
        orig.add = img.add;
        // The restored settings become the first History step of this image.
        self.set_image(*orig, Some(*settings));
        self.edit_later = true;
        if let Some(doc) = &mut self.doc {
            doc.save_path = path;
        }
    }

    fn cancel(&mut self) {
        self.close_doc();
        self.toast(tr("toast.closed"), false);
        if self.linked {
            self.send_to_background();
        }
    }

    fn undo(&mut self) {
        if let Some(s) = self.history.undo() {
            self.set_settings(s, None);
        }
    }

    fn redo(&mut self) {
        if let Some(s) = self.history.redo() {
            self.set_settings(s, None);
        }
    }

    fn open_prefs(&mut self, tab: PrefsTab) {
        self.prefs_window = Some(PrefsWindow::new(&self.prefs, tab, &self.library));
    }

    // ---- presets ------------------------------------------------------------------------------

    fn save_preset(&mut self, name: &str, include_local: bool) {
        match self
            .library
            .save_preset(name, &self.settings, include_local)
        {
            Ok(id) => {
                self.left.current = Some(format!("u:{id}"));
                self.save_library();
                self.toast(trf("toast.preset_saved", &[&name]), false);
            }
            Err(e) => self.toast(format!("{e:#}"), true),
        }
    }

    fn import_presets(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .add_filter(tr("dialog.presets"), &["json"])
            .pick_files()
        else {
            return;
        };
        let (n, errors) = self.library.import(&files);
        self.save_library();
        if n > 0 {
            self.left.category = "p:imported".into();
            self.left.categories_on = true;
            self.toast(trf("toast.imported", &[&n]), false);
        }
        if !errors.is_empty() {
            self.toast(
                trf("toast.import_failed", &[&errors.len(), &errors.join("\n")]),
                true,
            );
        }
    }

    fn export_preset(&mut self, id: &str) {
        let Some(p) = self.library.user(id) else {
            return;
        };
        let name = format!("{}.json", crate::library::safe_file_name(&p.file.name));
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("dialog.presets"), &["json"])
            .set_file_name(name)
            .save_file()
        {
            match self.library.export(id, &path) {
                Ok(()) => self.toast(trf("toast.exported", &[&path.display()]), false),
                Err(e) => self.toast(format!("{e:#}"), true),
            }
        }
    }

    fn export_all(&mut self, imported: bool) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            match self.library.export_all(imported, &dir) {
                Ok(n) => self.toast(trf("toast.exported_n", &[&n, &dir.display()]), false),
                Err(e) => self.toast(format!("{e:#}"), true),
            }
        }
    }

    fn open_user_guide(&mut self) {
        let guide = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join("docs").join("user-guide.html")))
            .filter(|p| p.is_file())
            .or_else(|| Some(PathBuf::from("docs/user-guide.html")).filter(|p| p.is_file()));
        match guide {
            Some(p) => {
                #[cfg(windows)]
                let r = std::process::Command::new("explorer").arg(&p).spawn();
                #[cfg(target_os = "macos")]
                let r = std::process::Command::new("open").arg(&p).spawn();
                #[cfg(all(unix, not(target_os = "macos")))]
                let r = std::process::Command::new("xdg-open").arg(&p).spawn();
                if let Err(e) = r {
                    self.toast(format!("{e}"), true);
                }
            }
            None => self.toast(tr("toast.guide_missing"), false),
        }
    }

    // ---- per-frame bookkeeping ---------------------------------------------------------------

    /// Full preview after idle, 1:1 detail tile and loupe requests.
    fn schedule(&mut self, dragging: bool) {
        if self.doc.is_none() {
            return;
        }
        let now = Instant::now();
        if self.needs_full && !dragging && now - self.last_change >= IDLE {
            self.request_preview(false);
            return;
        }
        let doc = self.doc.as_ref().unwrap();
        if self.needs_full || self.hover.is_some() || self.shown_generation != self.generation {
            return;
        }
        // 1:1 detail when the proxy would be enlarged on screen.
        let proxy_scale = doc.img.proxy.w as f32 / doc.img.full.w as f32;
        let region = self.view.visible_region();
        let (limit, max_side) = if self.fullscreen.is_some() {
            // Shrunk to the pixels on screen: sharp, and small enough for the graphics card.
            let side = region.w.max(region.h) as f32 * self.view.zoom.min(1.0);
            (MAX_TILE_PIXELS_FULLSCREEN, Some(side.ceil() as u32))
        } else {
            (MAX_TILE_PIXELS, None)
        };
        let detail = self.view.zoom > proxy_scale * 1.05
            && (region.w as u64 * region.h as u64) <= limit
            && region.w > 0
            && region.h > 0;
        if detail
            && now - self.view_changed_at >= Duration::from_millis(150)
            && self.tile_requested != Some((self.generation, region))
        {
            self.tile_requested = Some((self.generation, region));
            let _ = self.job_tx.send(Job::Region {
                generation: self.generation,
                src: doc.src.clone(),
                settings: self.settings.clone(),
                region,
                purpose: Purpose::Tile,
                before: self.before_kind(),
                max_side,
            });
        }
        // Loupe: 1:1 around the pointer (or the pinned spot) once the pointer rests.
        let spot = if self.panel.loupe_pinned {
            self.loupe_spot
        } else {
            self.hover_pos
        };
        if let Some(c) = spot {
            if now - self.hover_moved_at >= Duration::from_millis(100) {
                let ppp = self.ctx.pixels_per_point();
                let (w, h) = ((320.0 * ppp) as u32, (150.0 * ppp) as u32);
                let region = Region {
                    x: (c.x as u32)
                        .saturating_sub(w / 2)
                        .min(doc.img.full.w.saturating_sub(w)),
                    y: (c.y as u32)
                        .saturating_sub(h / 2)
                        .min(doc.img.full.h.saturating_sub(h)),
                    w,
                    h,
                };
                if self.loupe_requested != Some((self.generation, region)) {
                    self.loupe_requested = Some((self.generation, region));
                    let _ = self.job_tx.send(Job::Region {
                        generation: self.generation,
                        src: doc.src.clone(),
                        settings: self.settings.clone(),
                        region,
                        purpose: Purpose::Loupe,
                        before: self.before_kind(),
                        max_side: None,
                    });
                }
            }
        }
    }

    /// Clipping and zone overlay texture (rebuilt when its inputs change).
    fn overlay(&mut self) -> Option<TextureHandle> {
        let doc = self.doc.as_ref()?;
        let d = doc.after.as_ref()?;
        let zone = self.panel.zone();
        let (cs, ch) = (self.panel.clip_shadows, self.panel.clip_highlights);
        if !cs && !ch && zone.is_none() {
            return None;
        }
        let key = (self.shown_generation, cs, ch, zone);
        if let Some((k, t)) = &self.overlay {
            if *k == key {
                return Some(t.clone());
            }
        }
        let mut px = vec![Color32::TRANSPARENT; d.w * d.h];
        for (i, &l) in d.luma.iter().enumerate() {
            let (x, y) = (i % d.w, i / d.w);
            px[i] = if cs && l == 0 {
                Color32::from_rgba_unmultiplied(40, 100, 255, 220)
            } else if ch && l == 255 {
                Color32::from_rgba_unmultiplied(255, 40, 40, 220)
            } else if let Some(z) = zone {
                // Zone z covers L in [z/11, (z+1)/11); hatched diagonally.
                let in_zone = (l as u32 * 11) / 256 == z as u32;
                if in_zone && ((x + y) / 3) % 2 == 0 {
                    Color32::from_rgba_unmultiplied(255, 210, 0, 200)
                } else {
                    Color32::TRANSPARENT
                }
            } else {
                Color32::TRANSPARENT
            };
        }
        let img = ColorImage::new([d.w, d.h], px);
        let t = self
            .ctx
            .load_texture("overlay", img, TextureOptions::NEAREST);
        self.overlay = Some((key, t.clone()));
        Some(t)
    }

    // ---- UI parts ----------------------------------------------------------------------------

    fn menu(&mut self, ui: &mut egui::Ui) {
        let has = self.doc.is_some();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(tr("menu.file"), |ui| {
                if !self.linked {
                    if ui
                        .button(format!("{}  (Ctrl+O)", tr("menu.open")))
                        .clicked()
                    {
                        ui.close();
                        self.open_dialog();
                    }
                    ui.menu_button(tr("menu.open_recent"), |ui| {
                        if self.prefs.recent.is_empty() {
                            ui.weak(tr("menu.none"));
                        }
                        for p in self.prefs.recent.clone() {
                            if ui.button(p.display().to_string()).clicked() {
                                ui.close();
                                self.open_paths(vec![p]);
                            }
                        }
                    });
                    ui.separator();
                    if ui
                        .add_enabled(
                            has,
                            egui::Button::new(format!("{}  (Ctrl+S)", tr("menu.save"))),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.save(false);
                    }
                    if ui
                        .add_enabled(
                            has,
                            egui::Button::new(format!("{}  (Ctrl+Shift+S)", tr("menu.save_as"))),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.save(true);
                    }
                    if ui
                        .add_enabled(has, egui::Button::new(tr("menu.save_all")))
                        .on_hover_text(tr("menu.save_all_hint"))
                        .clicked()
                    {
                        ui.close();
                        self.save_all();
                    }
                }
                ui.menu_button(tr("menu.export_as"), |ui| {
                    for f in [
                        ExportFormat::Jpeg,
                        ExportFormat::Tiff8,
                        ExportFormat::Tiff16,
                    ] {
                        if ui.add_enabled(has, egui::Button::new(f.label())).clicked() {
                            ui.close();
                            self.quick_export(f);
                        }
                    }
                });
                ui.separator();
                if ui.button(tr("menu.preferences")).clicked() {
                    ui.close();
                    self.open_prefs(PrefsTab::General);
                }
                if ui.button(tr("menu.quit")).clicked() {
                    ui.close();
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button(tr("menu.edit"), |ui| {
                if ui
                    .add_enabled(
                        self.history.can_undo(),
                        egui::Button::new(format!("{}  (Ctrl+Z)", tr("menu.undo"))),
                    )
                    .clicked()
                {
                    ui.close();
                    self.undo();
                }
                if ui
                    .add_enabled(
                        self.history.can_redo(),
                        egui::Button::new(format!("{}  (Ctrl+Shift+Z)", tr("menu.redo"))),
                    )
                    .clicked()
                {
                    ui.close();
                    self.redo();
                }
                ui.separator();
                if ui
                    .add_enabled(
                        has && !self.library.last_edits.is_empty(),
                        egui::Button::new(tr("menu.apply_last_edit")),
                    )
                    .clicked()
                {
                    ui.close();
                    self.apply_last_edit();
                }
                if ui
                    .add_enabled(
                        has,
                        egui::Button::new(format!("{}  (S)", tr("menu.snapshot"))),
                    )
                    .clicked()
                {
                    ui.close();
                    self.take_snapshot();
                }
                if ui
                    .add_enabled(has, egui::Button::new(tr("panel.save_preset")))
                    .clicked()
                {
                    ui.close();
                    self.save_dialog = Some(SavePresetDialog::default());
                }
                if ui.button(tr("left.menu.import")).clicked() {
                    ui.close();
                    self.import_presets();
                }
            });
            ui.menu_button(tr("menu.view"), |ui| {
                if ui
                    .checkbox(
                        &mut self.prefs.show_left,
                        format!("{}  (L)", tr("menu.left_panel")),
                    )
                    .changed()
                    || ui
                        .checkbox(
                            &mut self.prefs.show_right,
                            format!("{}  (R)", tr("menu.right_panel")),
                        )
                        .changed()
                {
                    self.save_prefs();
                }
                if ui
                    .add_enabled(
                        has,
                        egui::Button::new(format!("{}  (F)", tr("menu.fullscreen"))),
                    )
                    .clicked()
                {
                    ui.close();
                    self.set_fullscreen(true);
                }
                ui.menu_button(tr("prefs.background"), |ui| {
                    for b in Background::CHOICES.into_iter().skip(1) {
                        if ui.radio_value(&mut self.background, b, b.label()).clicked() {
                            ui.close();
                            self.save_prefs();
                        }
                    }
                });
            });
            ui.menu_button("PhotoCraft", |ui| {
                if ui.button(tr("menu.start_linked")).clicked() {
                    ui.close();
                    self.linked = true;
                    self.run_task(tr("busy.starting_pc"), tasks::start_linked_photocraft);
                }
                if ui
                    .button(format!("{}  (Ctrl+Alt+A)", tr("menu.fetch")))
                    .clicked()
                {
                    ui.close();
                    self.fetch();
                }
                if ui.button(tr("menu.paste")).clicked() {
                    ui.close();
                    self.run_task(tr("busy.pasting"), tasks::paste_clipboard);
                }
                ui.separator();
                if ui.button(tr("menu.link_settings")).clicked() {
                    ui.close();
                    self.open_prefs(PrefsTab::Link);
                }
            });
            ui.menu_button(tr("menu.help"), |ui| {
                if ui.button(tr("menu.user_guide")).clicked() {
                    ui.close();
                    self.open_user_guide();
                }
                if ui.button(tr("menu.about")).clicked() {
                    ui.close();
                    self.about = true;
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        // Wraps onto a second row in narrow windows instead of cutting off the last buttons.
        ui.horizontal_wrapped(|ui| {
            let has = self.doc.is_some();
            let q = ui
                .add_enabled(has, egui::Button::new(tr("toolbar.quick_compare")))
                .on_hover_text(tr("toolbar.quick_compare_hint"));
            self.quick_button = q.is_pointer_button_down_on();
            for (m, key) in [
                (CompareMode::Single, "compare.single"),
                (CompareMode::Split, "compare.split"),
                (CompareMode::Side, "compare.side"),
            ] {
                if ui
                    .selectable_label(self.view.compare == m, tr(key))
                    .clicked()
                {
                    self.view.compare = m;
                    self.save_prefs();
                }
            }
            ui.separator();
            ui.label(tr("toolbar.reference"));
            if reference_combo(ui, "toolbar_ref", &mut self.reference) {
                self.tile_requested = None;
                self.loupe_requested = None;
            }
            ui.separator();
            if ui.button(tr("zoom.fit")).on_hover_text("Ctrl+0").clicked() {
                self.view.set_fit();
            }
            if ui.button(tr("zoom.fill")).clicked() {
                self.view.set_fill();
            }
            if ui.button("1:1").on_hover_text("Ctrl+1").clicked() {
                self.view.set_percent(100.0);
            }
            if ui
                .add_enabled(has, egui::Button::new("⛶"))
                .on_hover_text(format!("{}  (F)", tr("menu.fullscreen")))
                .clicked()
            {
                self.set_fullscreen(true);
            }
            let mut pct = self.view.percent();
            egui::ComboBox::from_id_salt("zoom_menu")
                .selected_text(format!("{pct:.0} %"))
                .width(80.0)
                .show_ui(ui, |ui| {
                    for z in ZOOM_STEPS {
                        if ui
                            .selectable_label((pct - z).abs() < 0.5, format!("{z:.0} %"))
                            .clicked()
                        {
                            self.view.set_percent(z);
                        }
                    }
                });
            let r = ui.add(
                egui::DragValue::new(&mut pct)
                    .range(2.0..=1600.0)
                    .suffix(" %")
                    .speed(1.0),
            );
            if r.changed() {
                self.view.set_percent(pct);
            }
            if self.view.compare != CompareMode::Single && has {
                self.history_selector(ui);
            }
            ui.separator();
            if ui
                .add_enabled(has, egui::Button::new(tr("toolbar.snapshot")))
                .on_hover_text(tr("toolbar.snapshot_hint"))
                .clicked()
            {
                self.take_snapshot();
            }
            let r = ui
                .add_enabled(
                    has,
                    egui::Button::new(format!("▾ {}", self.snapshots.list.len())),
                )
                .on_hover_text(tr("toolbar.snapshot_list"));
            if r.clicked() {
                self.snap_open = match self.snap_open {
                    Some(_) => None,
                    None => Some((r.rect.left_bottom() + egui::vec2(0.0, 4.0), r.rect)),
                };
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                #[cfg(debug_assertions)]
                if std::env::var_os("SILVERAZO_DEBUG_UI").is_some() {
                    let (pos, screen) = ui.input(|i| (i.pointer.latest_pos(), i.viewport_rect()));
                    ui.weak(format!("pointer {pos:?} screen {screen:?}"));
                }
                if self.last_render_ms > 0.0 {
                    ui.weak(trf(
                        "toolbar.preview_ms",
                        &[&format!("{:.0}", self.last_render_ms)],
                    ));
                }
            });
        });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let src = match self.doc.as_ref().map(|d| &d.img.origin) {
                Some(Origin::PhotoCraft(_)) => tr("source.photocraft"),
                Some(Origin::Clipboard) => tr("source.clipboard"),
                Some(Origin::File(_)) => tr("source.standalone"),
                None if self.linked => tr("source.linked_waiting"),
                None => "",
            };
            ui.label(src);
            if let Some(b) = &self.busy {
                ui.spinner();
                ui.label(b.as_str());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let has = self.doc.is_some() && self.busy.is_none();
                let apply_label = match self.doc.as_ref().map(|d| &d.img.origin) {
                    Some(Origin::File(_)) if !self.others.is_empty() => tr("button.save_all"),
                    Some(Origin::File(_)) | None => tr("button.save"),
                    _ => tr("button.apply"),
                };
                if ui
                    .add_enabled(has, egui::Button::new(format!("  {apply_label}  ")))
                    .clicked()
                {
                    self.apply();
                }
                if ui
                    .add_enabled(self.doc.is_some(), egui::Button::new(tr("button.cancel")))
                    .clicked()
                {
                    self.cancel();
                }
                // Only files can be saved for later; in linked mode Apply sends back to PhotoCraft.
                let can_later = !self.linked
                    && matches!(
                        self.doc.as_ref().map(|d| &d.img.origin),
                        Some(Origin::File(_))
                    );
                let mut later = self.edit_later && can_later;
                if ui
                    .add_enabled(
                        can_later,
                        egui::Checkbox::new(&mut later, tr("bottom.edit_later")),
                    )
                    .on_hover_text(tr("bottom.edit_later_tip"))
                    .on_disabled_hover_text(tr("bottom.edit_later_hint"))
                    .changed()
                {
                    self.edit_later = later;
                }
            });
        });
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        let input = LeftIn {
            settings: &self.settings,
            history: &self.history,
            original: self.doc.as_ref().map(|d| &d.original_tex),
            workspace: &self.prefs.workspace,
        };
        let out = left::show(
            ui,
            &mut self.left,
            &mut self.library,
            &mut self.thumbs,
            &input,
        );
        self.left_out(out);
        self.queue_thumbs();
    }

    /// Handles what the left panel (or one of its dialogs) asked for.
    fn left_out(&mut self, out: left::LeftOut) {
        self.frame_hover = self.frame_hover.take().or(out.hover);
        if out.library_changed {
            self.save_library();
        }
        if let Some((label, s)) = out.apply {
            self.hover = None;
            self.frame_hover = None;
            self.set_settings(s, Some(&label));
        }
        for a in out.actions {
            match a {
                LeftAction::SavePreset => {
                    self.save_dialog = Some(SavePresetDialog::default());
                }
                LeftAction::Import => self.import_presets(),
                LeftAction::ExportAll(imported) => self.export_all(imported),
                LeftAction::ExportPreset(id) => self.export_preset(&id),
                LeftAction::UpdatePreset(id) => {
                    if self.library.update(&id, &self.settings) {
                        self.save_library();
                        self.toast(tr("toast.preset_updated"), false);
                    }
                }
                LeftAction::SelectHistory(i) => {
                    if let Some(s) = self.history.select(i) {
                        self.set_settings(s, None);
                    }
                }
                LeftAction::RemoveLastEdit(i) => {
                    self.library.remove_last_edit(i);
                    self.save_library();
                }
                LeftAction::Workspace => self.open_prefs(PrefsTab::Workspace),
            }
        }
    }

    /// Toolbar dropdown choosing what the "before" side shows in compare mode.
    fn history_selector(&mut self, ui: &mut egui::Ui) {
        let before = self.before_step;
        let label = match before {
            Some(i) => trf("toolbar.before_step", &[&(i + 1)]),
            None => tr("toolbar.before_reference").to_string(),
        };
        let steps = &self.history;
        let sel = &mut self.before_step;
        egui::ComboBox::from_id_salt("before_step")
            .selected_text(egui::RichText::new(label).color(left::YELLOW))
            .width(150.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(sel, None, tr("toolbar.before_reference"));
                for (i, s) in steps.steps().iter().enumerate() {
                    ui.selectable_value(sel, Some(i), format!("{}. {}", i + 1, s.label));
                }
            })
            .response
            .on_hover_text(tr("toolbar.before_hint"));
        if self.before_step != before {
            self.tile_requested = None;
            self.loupe_requested = None;
        }
    }

    /// The snapshot list opened from the toolbar arrow.
    fn snapshot_window(&mut self, ctx: &egui::Context) {
        let Some((pos, button)) = self.snap_open else {
            return;
        };
        let mut apply = None;
        let mut hover = None;
        // While a snapshot's "update/delete?" question shows: Enter = Yes, Esc = No (the list stays open).
        let (enter, esc) = if self.snap_confirm.is_some() {
            crate::widgets::dialog_keys(ctx)
        } else {
            (false, false)
        };
        let r = egui::Window::new("snapshots")
            .title_bar(false)
            .resizable(false)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.strong(tr("toolbar.snapshot_list"));
                if self.snapshots.list.is_empty() {
                    ui.weak(tr("snapshot.none"));
                }
                for i in 0..self.snapshots.list.len() {
                    let Some(snap) = self.snapshots.list.get(i).cloned() else {
                        break;
                    };
                    ui.horizontal(|ui| {
                        if let Some((ri, name)) =
                            self.snap_rename.as_mut().filter(|(ri, _)| *ri == i)
                        {
                            let _ = ri;
                            let r = ui.add(egui::TextEdit::singleline(name).desired_width(150.0));
                            if !r.has_focus() && !r.lost_focus() {
                                r.request_focus();
                            }
                            let (enter, esc) = ui.input(|inp| {
                                (inp.key_pressed(Key::Enter), inp.key_pressed(Key::Escape))
                            });
                            if enter {
                                let n = name.clone();
                                self.snapshots.rename(i, &n);
                                self.snap_rename = None;
                            } else if esc {
                                self.snap_rename = None;
                            }
                            return;
                        }
                        let r = ui.add(
                            egui::Button::new(&snap.name)
                                .frame(false)
                                .min_size(egui::vec2(150.0, 0.0)),
                        );
                        if r.hovered() {
                            hover = Some(snap.settings.clone());
                        }
                        if r.clicked() {
                            apply = Some(snap.clone());
                        }
                        match self.snap_confirm {
                            Some((ci, del)) if ci == i => {
                                ui.label(if del {
                                    tr("snapshot.delete_q")
                                } else {
                                    tr("snapshot.update_q")
                                });
                                if crate::widgets::default_button(ui, tr("button.yes"), enter) {
                                    if del {
                                        self.snapshots.delete(i);
                                    } else {
                                        self.snapshots.update(i, &self.settings);
                                    }
                                    self.snap_confirm = None;
                                } else if crate::widgets::cancel_button(ui, tr("button.no"), esc) {
                                    self.snap_confirm = None;
                                }
                            }
                            _ => {
                                if ui
                                    .small_button("✏")
                                    .on_hover_text(tr("snapshot.rename"))
                                    .clicked()
                                {
                                    self.snap_rename = Some((i, snap.name.clone()));
                                }
                                if ui
                                    .small_button("⟳")
                                    .on_hover_text(tr("snapshot.update"))
                                    .clicked()
                                {
                                    self.snap_confirm = Some((i, false));
                                }
                                if ui
                                    .small_button("🗑")
                                    .on_hover_text(tr("snapshot.delete"))
                                    .clicked()
                                {
                                    self.snap_confirm = Some((i, true));
                                }
                            }
                        }
                    });
                }
            });
        self.frame_hover = self.frame_hover.take().or(hover);
        let inside = r.map(|r| r.response.rect);
        let (pressed, at, esc) = ctx.input(|i| {
            (
                i.pointer.any_pressed(),
                i.pointer.interact_pos(),
                i.key_pressed(Key::Escape),
            )
        });
        let outside = pressed
            && at.is_some_and(|p| !inside.is_some_and(|r| r.contains(p)) && !button.contains(p));
        if let Some(s) = apply {
            self.hover = None;
            self.frame_hover = None;
            self.history
                .commit_in(&s.name, Some(tr("history.snapshot")), &s.settings);
            self.set_settings(s.settings, None);
            self.snap_open = None;
        } else if outside || (esc && self.snap_rename.is_none()) {
            self.snap_open = None;
            self.snap_confirm = None;
            self.snap_rename = None;
        }
    }

    fn right_panel(&mut self, ui: &mut egui::Ui) {
        let mut out = PanelOut::default();
        let loupe = self
            .doc
            .as_ref()
            .and_then(|d| d.loupe.as_ref().map(|l| (&l.before, &l.after)));
        let input = PanelIn {
            hist: self.doc.as_ref().and_then(|d| d.histogram.as_ref()),
            loupe,
            has_image: self.doc.is_some(),
            export_format: self.prefs.quick_export.format,
            placing_center: self.view.placing_center,
        };
        let pinned = self.prefs.pin_histogram;
        if pinned {
            panel::top_block(ui, &mut self.panel, &input, true, &mut out);
        }
        let hist = input.hist.cloned();
        let mut import_mask = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !pinned {
                    let loupe = self
                        .doc
                        .as_ref()
                        .and_then(|d| d.loupe.as_ref().map(|l| (&l.before, &l.after)));
                    let input = PanelIn {
                        hist: hist.as_ref(),
                        loupe,
                        has_image: self.doc.is_some(),
                        export_format: self.prefs.quick_export.format,
                        placing_center: self.view.placing_center,
                    };
                    panel::top_block(ui, &mut self.panel, &input, false, &mut out);
                }
                ui.add_space(6.0);
                panel::film_types(ui, &mut self.settings, hist.as_ref(), &mut out);
                let input = PanelIn {
                    hist: hist.as_ref(),
                    loupe: None,
                    has_image: self.doc.is_some(),
                    export_format: self.prefs.quick_export.format,
                    placing_center: self.view.placing_center,
                };
                panel::filters(ui, &mut self.settings, &input, &mut out);
                let lo =
                    local_ui::section(ui, &mut self.settings, &mut self.local, self.doc.is_some());
                out.edit |= lo.edit;
                import_mask = lo.import_mask;
                if let Some(m) = lo.ai_want {
                    self.ai.want(m);
                }
                if lo.ai_cancel {
                    if let Some(d) = &self.ai.download {
                        d.cancel();
                    }
                }
                ui.add_space(6.0);
                if ui
                    .add_enabled(
                        self.doc.is_some(),
                        egui::Button::new(tr("panel.save_preset"))
                            .min_size(egui::vec2(ui.available_width(), 28.0)),
                    )
                    .clicked()
                {
                    self.save_dialog = Some(SavePresetDialog::default());
                }
                ui.add_space(12.0);
            });
        self.frame_hover = self.frame_hover.take().or(out.hover.take());
        self.edited(out.edit, tr("history.edit"));
        if import_mask {
            self.import_mask();
        }
        for a in out.actions {
            match a {
                Action::QuickExport(f) => self.quick_export(f),
                Action::ExportPrefs => self.open_prefs(PrefsTab::Export),
                Action::PlaceCenter => self.view.placing_center = !self.view.placing_center,
                Action::TogglePinBlock => {
                    self.prefs.pin_histogram = !self.prefs.pin_histogram;
                    self.save_prefs();
                }
            }
        }
    }

    /// Starts or ends a hover preview.
    fn set_hover(&mut self, h: Option<Settings>) {
        match (&self.hover, &h) {
            (None, None) => {}
            (Some(a), Some(b)) if a == b => {}
            (Some(_), None) | (None, Some(_)) | (Some(_), Some(_)) => {
                // Leaving a list item for a moment between two entries should not flash the original:
                // only end the preview when no entry is hovered this frame.
                self.hover = h;
                self.request_preview(false);
            }
        }
    }

    fn image_view(&mut self, ui: &mut egui::Ui) {
        let full = self.fullscreen.is_some();
        // The full-screen preview shows only the photo: no warnings, handles, info line or image strip.
        let overlay = if full { None } else { self.overlay() };
        let typing = ui.ctx().egui_wants_keyboard_input();
        let quick = self.quick_button || (!typing && ui.input(|i| i.key_down(Key::P)));
        let bg = if full {
            Color32::BLACK
        } else {
            self.background.color()
        };
        let use_step = self.before_step_settings().is_some();
        let layers = self.doc.as_ref().map(|d| {
            let reference = match self.reference {
                ReferenceImage::NeutralBw => d.neutral_tex.as_ref().unwrap_or(&d.original_tex),
                ReferenceImage::Original => &d.original_tex,
            };
            let before = match &d.step_tex {
                Some((tag, t)) if use_step && *tag == d.step_requested => t,
                _ => reference,
            };
            let tile = d
                .tile
                .as_ref()
                .filter(|t| t.generation == self.generation)
                .map(|t| (&t.after, &t.before, t.region));
            let mut info = d.img.name.clone();
            if !d.img.exif_summary.is_empty() {
                info = format!("{info}   ·   {}", d.img.exif_summary);
            }
            if full {
                info.clear();
            }
            Layers {
                after: d.after_tex.as_ref(),
                before,
                tile,
                overlay: overlay.as_ref(),
                quick_before: quick,
                bg,
                info,
            }
        });
        let rect = ui.available_rect_before_wrap();
        let out = view::show(ui, &mut self.view, layers);

        // Local adjustments on the image (handles, on-image sliders, mask overlay).
        let mut click = out.click.filter(|_| !full);
        if let (Some((clip, image)), Some(doc), false) = (out.after, &self.doc, full) {
            let geo = ImageGeo {
                image,
                clip,
                full: [doc.img.full.w, doc.img.full.h],
            };
            let frac = out
                .click
                .filter(|_| !self.view.placing_center && !self.panel.loupe_pinned)
                .map(|c| [c.x / doc.img.full.w as f32, c.y / doc.img.full.h as f32]);
            let small = (doc.src.small.clone(), doc.src.image_id);
            let e = local_ui::on_image(
                ui,
                geo,
                &mut self.settings,
                &mut self.local,
                frac,
                Some((&small.0, small.1)),
            );
            if e.changed || e.committed {
                self.edited(e, tr("history.local"));
            }
            if self.local.tool.is_some() {
                click = None;
            }
        }

        // Several open images: a floating thumbnail scroller at the bottom of the view.
        if !self.others.is_empty() && !full {
            if let Some(i) = self.image_strip(ui, rect) {
                self.switch_to(i);
                click = None;
            }
        }

        // Track view changes (for the 1:1 tile) and pointer rest (for the loupe).
        let now = Instant::now();
        let key = (self.view.zoom, self.view.center, self.view.pane);
        if key != self.last_view {
            self.last_view = key;
            self.view_changed_at = now;
        }
        if out.hover != self.hover_pos {
            if out.hover.is_some() {
                self.hover_moved_at = now;
            }
            if out.hover.is_some() || !self.panel.loupe_pinned {
                self.hover_pos = out.hover.or(self.hover_pos);
            }
        }
        if let (Some(c), Some(doc)) = (click, &self.doc) {
            if self.view.placing_center {
                self.settings.vignette.center =
                    [c.x / doc.img.full.w as f32, c.y / doc.img.full.h as f32];
                self.view.placing_center = false;
                self.edited(
                    Edit {
                        changed: true,
                        committed: true,
                        dragging: false,
                    },
                    tr("vig.place_center"),
                );
            } else if self.panel.loupe_pinned {
                self.loupe_spot = Some(c);
                self.hover_moved_at = now - Duration::from_secs(1);
            }
        }

        // Toasts, bottom-right of the view.
        self.toasts.retain(|t| t.until > now);
        let p = ui.painter_at(rect);
        let mut y = rect.bottom() - 12.0;
        for t in self.toasts.iter().rev() {
            let galley = p.layout(
                t.text.clone(),
                egui::FontId::proportional(13.5),
                Color32::WHITE,
                420.0,
            );
            let r = egui::Rect::from_min_size(
                egui::pos2(
                    rect.right() - galley.size().x - 28.0,
                    y - galley.size().y - 16.0,
                ),
                galley.size() + egui::vec2(16.0, 16.0),
            );
            let fill = if t.error {
                Color32::from_rgb(150, 40, 35)
            } else {
                Color32::from_rgba_unmultiplied(30, 30, 30, 235)
            };
            p.rect_filled(r, 6.0, fill);
            p.galley(r.min + egui::vec2(8.0, 8.0), galley, Color32::WHITE);
            y = r.top() - 8.0;
        }
        if !self.toasts.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
    }

    /// Thumbnails of all open images; returns the position that was clicked.
    fn image_strip(&self, ui: &mut egui::Ui, rect: egui::Rect) -> Option<usize> {
        const H: f32 = 56.0;
        let images = self.open_images();
        let mut picked = None;
        let w = (images.len() as f32 * (H * 1.5 + 8.0) + 16.0).min(rect.width() - 40.0);
        let strip = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.bottom() - 46.0 - H / 2.0),
            egui::vec2(w, H + 16.0),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(strip)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(20, 20, 20, 215))
            .corner_radius(6.0)
            .inner_margin(6.0)
            .show(&mut child, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("image_strip")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (i, (doc, active)) in images.iter().enumerate() {
                                let tex = doc.after_tex.as_ref().unwrap_or(&doc.original_tex);
                                let [tw, th] = tex.resolution();
                                let k = (H / th.max(1) as f32).min(H * 1.5 / tw.max(1) as f32);
                                let size = egui::vec2(tw as f32 * k, th as f32 * k);
                                let r = ui
                                    .add(
                                        egui::Image::new(tex)
                                            .fit_to_exact_size(size)
                                            .sense(egui::Sense::click()),
                                    )
                                    .on_hover_text(&doc.img.name);
                                if *active {
                                    ui.painter().rect_stroke(
                                        r.rect.expand(1.5),
                                        2.0,
                                        egui::Stroke::new(2.0, Color32::from_rgb(240, 200, 40)),
                                        egui::StrokeKind::Outside,
                                    );
                                }
                                if r.clicked() {
                                    picked = Some(i);
                                }
                            }
                        });
                    });
            });
        picked
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let full = self.fullscreen.is_some();
        // F or F11 starts and ends the full-screen preview; Esc ends it.
        if ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::F11)
                || (!typing && i.consume_key(Modifiers::NONE, Key::F))
                || (full && i.consume_key(Modifiers::NONE, Key::Escape))
        }) {
            self.set_fullscreen(!full);
            return;
        }
        // Local adjustments are invisible in full screen: their keys (Delete!) pause there.
        if self.doc.is_some() && !full {
            let e = local_ui::keys(
                ctx,
                &mut self.settings,
                &mut self.local,
                self.prefs.skip_local_delete_confirm,
            );
            if e.changed {
                self.edited(e, tr("history.local"));
            }
        }
        let cmd = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let (open, save_as, save, export, redo, redo_y, undo, fit, one, plus, minus) = ctx
            .input_mut(|i| {
                (
                    i.consume_key(cmd, Key::O),
                    i.consume_key(cs, Key::S),
                    i.consume_key(cmd, Key::S),
                    i.consume_key(cmd, Key::E),
                    i.consume_key(cs, Key::Z),
                    i.consume_key(cmd, Key::Y),
                    i.consume_key(cmd, Key::Z),
                    i.consume_key(cmd, Key::Num0),
                    i.consume_key(cmd, Key::Num1),
                    i.consume_key(cmd, Key::Plus) || i.consume_key(cmd, Key::Equals),
                    i.consume_key(cmd, Key::Minus),
                )
            });
        if open && !self.linked {
            self.open_dialog();
        }
        if save_as {
            self.save(true);
        } else if save {
            if self.linked {
                self.apply();
            } else {
                self.save(false);
            }
        }
        if export {
            self.quick_export(self.prefs.quick_export.format);
        }
        if redo || redo_y {
            self.redo();
        } else if undo {
            self.undo();
        }
        if fit {
            self.view.set_fit();
        }
        if one {
            self.view.set_percent(100.0);
        }
        if plus {
            self.view.step(true);
        }
        if minus {
            self.view.step(false);
        }
        if !typing {
            let (l, r, tab, esc, snap) = ctx.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::L),
                    i.consume_key(Modifiers::NONE, Key::R),
                    i.consume_key(Modifiers::NONE, Key::Tab),
                    i.consume_key(Modifiers::NONE, Key::Escape),
                    i.consume_key(Modifiers::NONE, Key::S),
                )
            });
            if snap {
                self.take_snapshot();
            }
            // The panels are hidden in full screen.
            let (l, r, tab) = (l && !full, r && !full, tab && !full);
            if l {
                self.prefs.show_left = !self.prefs.show_left;
            }
            if r {
                self.prefs.show_right = !self.prefs.show_right;
            }
            if tab {
                let show = !(self.prefs.show_left || self.prefs.show_right);
                self.prefs.show_left = show;
                self.prefs.show_right = show;
            }
            if esc {
                self.view.placing_center = false;
                // Esc also closes the small dialogs and the snapshot list.
                self.left.dialog = None;
                self.save_dialog = None;
                self.snap_open = None;
                self.snap_confirm = None;
            }
        }
        // Drag and drop of image files.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if !dropped.is_empty() {
            self.open_paths(dropped);
        }
    }

    /// AI masks: take finished results, start the next one, keep the section's status current.
    fn ai_tick(&mut self) {
        if let Some((_, r)) = self.ai.poll_download() {
            match r {
                Ok(()) => self.toast(tr("ai.downloaded"), false),
                Err(e) => self.toast(trf("ai.download_failed", &[&e]), true),
            }
        }
        for d in self.ai.poll() {
            if let Some(e) = d.error() {
                let msg = trf("ai.failed", &[&e]);
                self.toast(msg, true);
                continue;
            }
            let id = d.image_id();
            if self.doc.as_ref().is_some_and(|doc| doc.src.image_id == id) {
                self.history.patch(|s| crate::ai::apply(s, &d));
                if crate::ai::apply(&mut self.settings, &d) {
                    self.request_preview(false);
                }
            } else if let Some(p) = self.others.iter_mut().find(|p| p.doc.src.image_id == id) {
                p.history.patch(|s| crate::ai::apply(s, &d));
                crate::ai::apply(&mut p.settings, &d);
            }
        }
        if let Some(doc) = &self.doc {
            let (id, full) = (doc.src.image_id, doc.src.full.clone());
            if self.ai.fill_cached_depth(&mut self.settings, id) {
                let ai = &self.ai;
                self.history.patch(|s| ai.fill_cached_depth(s, id));
                self.request_preview(false);
            }
            self.ai.request(&self.settings, id, &full);
        }
        self.local.ai = self.ai.status(&self.settings);
        if self.local.ai.working || self.local.ai.downloading.is_some() {
            self.ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    /// Is a dialog (a question with buttons) showing? Then the editor's keyboard shortcuts pause.
    fn dialog_open(&self) -> bool {
        self.ai.ask.is_some()
            || self.later_prompt.is_some()
            || self.local.confirm_delete.is_some()
            || self.prefs_window.is_some()
            || self.save_dialog.is_some()
            || self.left.dialog.is_some()
            || self.snap_confirm.is_some()
            || self.about
    }

    /// "Download an AI model?" and the download progress.
    fn ai_window(&mut self, ctx: &egui::Context) {
        let Some(m) = self.ai.ask else { return };
        let f = m.file();
        let tool = match m {
            crate::ai::Model::Segment => tr("ai.tool_segment"),
            crate::ai::Model::Depth => tr("ai.tool_depth"),
        };
        let text = trf(
            "ai.ask_text",
            &[
                &tool,
                &f.file,
                &format!("{:.0}", f.size as f64 / 1e6),
                &f.license,
                &self.ai.dir().display(),
            ],
        );
        let mut answer = None;
        let (enter, esc) = crate::widgets::dialog_keys(ctx);
        egui::Window::new(tr("ai.ask_title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(text);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if crate::widgets::default_button(ui, tr("ai.ask_yes"), enter) {
                        answer = Some(true);
                    }
                    if crate::widgets::cancel_button(ui, tr("ai.ask_no"), esc) {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            Some(true) => self.ai.start_download(m),
            Some(false) => self.ai.decline(m),
            None => {}
        }
    }

    fn windows(&mut self, ctx: &egui::Context) {
        self.ai_window(ctx);
        if let Some(img) = &self.later_prompt {
            let mut answer = None;
            // Enter = continue editing; Esc = open just the result (the dialog has no cancel).
            let (enter, esc) = crate::widgets::dialog_keys(ctx);
            egui::Window::new(tr("later.title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(trf("later.text", &[&img.name]));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if crate::widgets::default_button(ui, tr("later.continue"), enter) {
                            answer = Some(true);
                        }
                        if crate::widgets::cancel_button(ui, tr("later.open_result"), esc) {
                            answer = Some(false);
                        }
                    });
                });
            if let Some(a) = answer {
                self.finish_later_prompt(a);
            }
        }
        let (e, dont_ask) = local_ui::confirm_window(ctx, &mut self.settings, &mut self.local);
        if e.changed {
            self.edited(e, tr("history.local"));
        }
        if dont_ask {
            self.prefs.skip_local_delete_confirm = true;
            self.save_prefs();
        }
        if let Some(w) = &mut self.prefs_window {
            match w.show(ctx) {
                PrefsAction::Save => {
                    let w = self.prefs_window.take().unwrap();
                    let hidden = w.hidden_categories();
                    if hidden != self.library.hidden_categories {
                        self.library.hidden_categories = hidden;
                        self.save_library();
                    }
                    let lang_changed = w.draft.language != self.prefs.language;
                    let keep_last = self.prefs.last.clone();
                    self.prefs = w.draft;
                    self.prefs.last = keep_last;
                    if self.prefs.background != Background::UseLast {
                        self.background = self.prefs.background;
                    }
                    if let Err(e) = w.link.save() {
                        self.toast(format!("{e:#}"), true);
                    }
                    self.save_prefs();
                    self.sync_tray();
                    if lang_changed {
                        self.toast(tr("prefs.language_note"), false);
                    }
                }
                PrefsAction::Cancel => self.prefs_window = None,
                PrefsAction::None => {}
            }
        }
        if let Some(d) = &mut self.save_dialog {
            match d.show(ctx, &self.library) {
                SaveResult::Open => {}
                SaveResult::Cancel => self.save_dialog = None,
                SaveResult::Save {
                    name,
                    include_local,
                } => {
                    self.save_dialog = None;
                    self.save_preset(&name, include_local);
                }
            }
        }
        if self.left.dialog.is_some() {
            let mut out = left::LeftOut::default();
            left::dialogs(ctx, &mut self.left, &mut self.library, &mut out);
            self.left_out(out);
        }
        if self.about {
            let (enter, esc) = crate::widgets::dialog_keys(ctx);
            if enter || esc {
                self.about = false;
            }
            egui::Window::new(tr("menu.about"))
                .open(&mut self.about)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.heading("Silverazo");
                    ui.label(format!(
                        "{} {}",
                        tr("about.version"),
                        env!("CARGO_PKG_VERSION")
                    ));
                    ui.label(tr("about.text"));
                });
        }
    }
}

impl eframe::App for SilverazoApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_messages();
        self.ai_tick();
        // A dialog owns Enter and Esc (and Delete must not open a second question behind it).
        if !self.dialog_open() {
            self.shortcuts(ctx);
        }
        let dragging = ctx.input(|i| i.pointer.any_down());
        self.schedule(dragging);
        if self.busy.is_some()
            || self.needs_full
            || self.doc.is_some() && self.shown_generation != self.generation
        {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        if self.doc.is_some() {
            // Keep checking for idle tile/loupe requests.
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if std::mem::take(&mut self.start_in_background) {
            self.send_to_background();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.set_fullscreen(false);
            if self.tray.is_some() && !self.quitting {
                // "Keep running in the notification area": closing only hides the window.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.save_prefs();
                crate::tray::hide();
            } else {
                self.save_prefs();
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.windows(&ctx);
        if self.fullscreen.is_some() {
            if self.doc.is_none() {
                self.set_fullscreen(false);
            }
            egui::CentralPanel::no_frame().show(ui, |ui| self.image_view(ui));
            // No list is on screen to hover: end a hover preview that was still running.
            self.frame_hover = None;
            self.set_hover(None);
            self.sync_before_step();
            return;
        }
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("bottom")
            .exact_size(36.0)
            .show(ui, |ui| self.bottom_bar(ui));
        if self.prefs.show_left {
            egui::Panel::left("left")
                .exact_size(300.0)
                .resizable(false)
                .show(ui, |ui| self.left_panel(ui));
        }
        if self.prefs.show_right {
            egui::Panel::right("tools")
                .exact_size(340.0)
                .resizable(false)
                .show(ui, |ui| self.right_panel(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.image_view(ui));
        self.snapshot_window(&ctx);
        let h = self.frame_hover.take();
        self.set_hover(h);
        self.sync_before_step();
    }
}
