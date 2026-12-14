//! Preferences (BUILD_PLAN §9.1): stored as JSON in the OS config dir
//! (`%APPDATA%\silverazo\Silverazo\config\prefs.json` on Windows), and the Preferences window.

use crate::i18n::{tr, LANGUAGES};
use egui::Color32;
use serde::{Deserialize, Serialize};
use silverazo_core::settings::ReferenceImage;
use silverazo_photocraft::LinkConfig;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Background {
    #[default]
    UseLast,
    White,
    Gray,
    DarkGray,
    Black,
}

impl Background {
    pub const CHOICES: [Background; 5] = [
        Background::UseLast,
        Background::White,
        Background::Gray,
        Background::DarkGray,
        Background::Black,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Background::UseLast => tr("prefs.use_last"),
            Background::White => tr("prefs.bg.white"),
            Background::Gray => tr("prefs.bg.gray"),
            Background::DarkGray => tr("prefs.bg.dark_gray"),
            Background::Black => tr("prefs.bg.black"),
        }
    }
    pub fn color(self) -> Color32 {
        match self {
            Background::White => Color32::from_gray(235),
            Background::Gray => Color32::from_gray(128),
            Background::UseLast | Background::DarkGray => Color32::from_gray(38),
            Background::Black => Color32::BLACK,
        }
    }
}

/// How the view shows the before/after comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CompareMode {
    #[default]
    Single,
    Split,
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PreviewModePref {
    #[default]
    UseLast,
    Mode(CompareMode),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum ZoomPref {
    #[default]
    UseLast,
    Fit,
    Fill,
    /// Percent of the full-resolution image (100 = 1:1).
    Percent(u32),
}

impl ZoomPref {
    pub const CHOICES: [ZoomPref; 10] = [
        ZoomPref::UseLast,
        ZoomPref::Fit,
        ZoomPref::Fill,
        ZoomPref::Percent(25),
        ZoomPref::Percent(50),
        ZoomPref::Percent(100),
        ZoomPref::Percent(200),
        ZoomPref::Percent(400),
        ZoomPref::Percent(800),
        ZoomPref::Percent(1600),
    ];
    pub fn label(self) -> String {
        match self {
            ZoomPref::UseLast => tr("prefs.use_last").into(),
            ZoomPref::Fit => tr("zoom.fit").into(),
            ZoomPref::Fill => tr("zoom.fill").into(),
            ZoomPref::Percent(p) => format!("{p} %"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PreviewQuality {
    /// Small proxy while dragging, normal proxy (and 1:1 detail) after 250 ms idle.
    #[default]
    Adaptive,
    Full,
    Lower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ExportFormat {
    #[default]
    Tiff8,
    Tiff16,
    Jpeg,
}

impl ExportFormat {
    pub fn ext(self) -> &'static str {
        match self {
            ExportFormat::Jpeg => "jpg",
            _ => "tif",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Tiff8 => "TIFF 8-bit",
            ExportFormat::Tiff16 => "TIFF 16-bit",
            ExportFormat::Jpeg => "JPEG",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickExport {
    pub format: ExportFormat,
    pub lzw: bool,
    pub jpeg_quality: u8,
    /// `None` = the original image's folder.
    pub folder: Option<PathBuf>,
}

impl Default for QuickExport {
    fn default() -> Self {
        Self {
            format: ExportFormat::Tiff16,
            lzw: true,
            jpeg_quality: 80,
            folder: None,
        }
    }
}

/// Values remembered from the last session (for the "Use last" choices).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LastUsed {
    pub background: Background,
    pub compare: CompareMode,
    pub zoom: ZoomPref,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub background: Background,
    pub preview_mode: PreviewModePref,
    pub default_zoom: ZoomPref,
    pub reference: ReferenceImage,
    pub tiff_lzw: bool,
    pub jpeg_quality: u8,
    pub language: String,
    pub quick_export: QuickExport,
    pub preview_quality: PreviewQuality,
    /// Reserved for the GPU pipeline (Phase 11).
    pub gpu: bool,
    pub keep_in_tray: bool,
    pub recent: Vec<PathBuf>,
    pub last: LastUsed,
    pub show_left: bool,
    pub show_right: bool,
    /// Loupe & Histogram block stays at the top while the tools scroll.
    pub pin_histogram: bool,
    pub workspace: Workspace,
    /// Delete local adjustments without asking ("Don't show again").
    pub skip_local_delete_confirm: bool,
}

/// Which left-panel sections are shown (Preferences › Workspace).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub categories: bool,
    pub presets: bool,
    pub filters: bool,
    pub last_edits: bool,
    pub history: bool,
    /// One large thumbnail per row instead of two.
    pub large_thumbs: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            categories: true,
            presets: true,
            filters: true,
            last_edits: true,
            history: true,
            large_thumbs: false,
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            background: Background::UseLast,
            preview_mode: PreviewModePref::UseLast,
            default_zoom: ZoomPref::Fit,
            reference: ReferenceImage::Original,
            tiff_lzw: true,
            jpeg_quality: 80,
            language: "en".into(),
            quick_export: QuickExport::default(),
            preview_quality: PreviewQuality::Adaptive,
            gpu: false,
            keep_in_tray: false,
            recent: Vec::new(),
            last: LastUsed {
                background: Background::DarkGray,
                compare: CompareMode::Single,
                zoom: ZoomPref::Fit,
            },
            show_left: true,
            show_right: true,
            pin_histogram: true,
            workspace: Workspace::default(),
            skip_local_delete_confirm: false,
        }
    }
}

/// Number of entries in File › Open Recent.
pub const MAX_RECENT: usize = 10;

impl Prefs {
    pub fn path() -> PathBuf {
        match directories::ProjectDirs::from("org", "silverazo", "Silverazo") {
            Some(d) => d.config_dir().join("prefs.json"),
            None => std::env::temp_dir().join("Silverazo").join("prefs.json"),
        }
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let p = Self::path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&p, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn add_recent(&mut self, p: PathBuf) {
        self.recent.retain(|r| r != &p);
        self.recent.insert(0, p);
        self.recent.truncate(MAX_RECENT);
    }

    /// Background colour to start with.
    pub fn start_background(&self) -> Background {
        match self.background {
            Background::UseLast => self.last.background,
            b => b,
        }
    }

    pub fn start_compare(&self) -> CompareMode {
        match self.preview_mode {
            PreviewModePref::UseLast => self.last.compare,
            PreviewModePref::Mode(m) => m,
        }
    }

    pub fn start_zoom(&self) -> ZoomPref {
        match self.default_zoom {
            ZoomPref::UseLast => self.last.zoom,
            z => z,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PrefsTab {
    #[default]
    General,
    Export,
    Workspace,
    Performance,
    Link,
}

/// The open Preferences window: edits a copy, written on Save.
pub struct PrefsWindow {
    pub draft: Prefs,
    pub link: LinkConfig,
    pub tab: PrefsTab,
    /// Workspace tab: (category key, name, shown).
    pub categories: Vec<(String, String, bool)>,
}

/// What the window asks the app to do this frame.
pub enum PrefsAction {
    None,
    Save,
    Cancel,
}

impl PrefsWindow {
    pub fn new(p: &Prefs, tab: PrefsTab, lib: &crate::library::Library) -> Self {
        let categories = lib
            .all_categories()
            .into_iter()
            .map(|c| {
                let shown = !lib.hidden_categories.contains(&c.key);
                (c.key, c.name, shown)
            })
            .collect();
        Self {
            draft: p.clone(),
            link: LinkConfig::load(),
            tab,
            categories,
        }
    }

    /// Category keys left unticked in the Workspace tab.
    pub fn hidden_categories(&self) -> Vec<String> {
        self.categories
            .iter()
            .filter(|(_, _, shown)| !shown)
            .map(|(k, _, _)| k.clone())
            .collect()
    }

    fn workspace(&mut self, ui: &mut egui::Ui) {
        let w = &mut self.draft.workspace;
        ui.label(tr("prefs.ws.sections"));
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut w.categories, tr("left.categories"));
            ui.checkbox(&mut w.presets, tr("left.presets"));
            ui.checkbox(&mut w.filters, tr("left.filters"));
            ui.checkbox(&mut w.last_edits, tr("left.last_edits"));
            ui.checkbox(&mut w.history, tr("left.history"));
        });
        ui.checkbox(&mut w.large_thumbs, tr("prefs.ws.large_thumbs"));
        ui.add_space(6.0);
        ui.label(tr("prefs.ws.categories"));
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                egui::Grid::new("ws_cats")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        for (i, (_, name, shown)) in self.categories.iter_mut().enumerate() {
                            ui.checkbox(shown, name.as_str());
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
            });
        ui.horizontal(|ui| {
            if ui.button(tr("prefs.ws.show_all")).clicked() {
                for c in &mut self.categories {
                    c.2 = true;
                }
            }
        });
    }

    pub fn show(&mut self, ctx: &egui::Context) -> PrefsAction {
        let mut action = PrefsAction::None;
        let mut open = true;
        // Enter = Save, Esc = Cancel. Esc while typing in a field only leaves the field.
        let (enter, esc) = if ctx.text_edit_focused() {
            (false, false)
        } else {
            crate::widgets::dialog_keys(ctx)
        };
        egui::Window::new(tr("prefs.title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (tab, key) in [
                        (PrefsTab::General, "prefs.tab.general"),
                        (PrefsTab::Export, "prefs.tab.export"),
                        (PrefsTab::Workspace, "prefs.tab.workspace"),
                        (PrefsTab::Performance, "prefs.tab.performance"),
                        (PrefsTab::Link, "prefs.tab.link"),
                    ] {
                        ui.selectable_value(&mut self.tab, tab, tr(key));
                    }
                });
                ui.separator();
                match self.tab {
                    PrefsTab::General => self.general(ui),
                    PrefsTab::Export => self.export(ui),
                    PrefsTab::Workspace => self.workspace(ui),
                    PrefsTab::Performance => self.performance(ui),
                    PrefsTab::Link => self.link_tab(ui),
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if crate::widgets::default_button(ui, tr("button.save"), enter) {
                        action = PrefsAction::Save;
                    } else if crate::widgets::cancel_button(ui, tr("button.cancel"), esc) {
                        action = PrefsAction::Cancel;
                    }
                });
            });
        if !open {
            action = PrefsAction::Cancel;
        }
        action
    }

    fn general(&mut self, ui: &mut egui::Ui) {
        let d = &mut self.draft;
        egui::Grid::new("prefs_general")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr("prefs.background"));
                egui::ComboBox::from_id_salt("bg")
                    .selected_text(d.background.label())
                    .show_ui(ui, |ui| {
                        for b in Background::CHOICES {
                            ui.selectable_value(&mut d.background, b, b.label());
                        }
                    });
                ui.end_row();

                ui.label(tr("prefs.preview_mode"));
                let label = |m: PreviewModePref| match m {
                    PreviewModePref::UseLast => tr("prefs.use_last"),
                    PreviewModePref::Mode(CompareMode::Single) => tr("compare.single"),
                    PreviewModePref::Mode(CompareMode::Split) => tr("compare.split"),
                    PreviewModePref::Mode(CompareMode::Side) => tr("compare.side"),
                };
                egui::ComboBox::from_id_salt("mode")
                    .selected_text(label(d.preview_mode))
                    .show_ui(ui, |ui| {
                        for m in [
                            PreviewModePref::UseLast,
                            PreviewModePref::Mode(CompareMode::Single),
                            PreviewModePref::Mode(CompareMode::Split),
                            PreviewModePref::Mode(CompareMode::Side),
                        ] {
                            ui.selectable_value(&mut d.preview_mode, m, label(m));
                        }
                    });
                ui.end_row();

                ui.label(tr("prefs.default_zoom"));
                egui::ComboBox::from_id_salt("zoom")
                    .selected_text(d.default_zoom.label())
                    .show_ui(ui, |ui| {
                        for z in ZoomPref::CHOICES {
                            ui.selectable_value(&mut d.default_zoom, z, z.label());
                        }
                    });
                ui.end_row();

                ui.label(tr("prefs.reference"));
                reference_combo(ui, "ref", &mut d.reference);
                ui.end_row();

                ui.label(tr("prefs.tiff_compression"));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut d.tiff_lzw, false, tr("prefs.none"));
                    ui.radio_value(&mut d.tiff_lzw, true, "LZW");
                });
                ui.end_row();

                ui.label(tr("prefs.jpeg_quality"));
                ui.add(egui::Slider::new(&mut d.jpeg_quality, 1..=100));
                ui.end_row();

                ui.label(tr("prefs.language"));
                egui::ComboBox::from_id_salt("lang")
                    .selected_text(
                        LANGUAGES
                            .iter()
                            .find(|(c, _)| *c == d.language)
                            .map_or("English", |(_, n)| *n),
                    )
                    .show_ui(ui, |ui| {
                        for (code, name) in LANGUAGES {
                            ui.selectable_value(&mut d.language, code.to_string(), *name);
                        }
                    });
                ui.end_row();
            });
        ui.weak(tr("prefs.file_note"));
        ui.weak(tr("prefs.language_note"));
        ui.add_space(6.0);
        if ui.button(tr("prefs.reset")).clicked() {
            let keep = (d.recent.clone(), d.last.clone());
            *d = Prefs::default();
            (d.recent, d.last) = keep;
        }
    }

    fn export(&mut self, ui: &mut egui::Ui) {
        let q = &mut self.draft.quick_export;
        ui.label(tr("prefs.quick_export_intro"));
        egui::Grid::new("prefs_export")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr("prefs.format"));
                ui.horizontal(|ui| {
                    for f in [
                        ExportFormat::Tiff8,
                        ExportFormat::Tiff16,
                        ExportFormat::Jpeg,
                    ] {
                        ui.radio_value(&mut q.format, f, f.label());
                    }
                });
                ui.end_row();
                if q.format == ExportFormat::Jpeg {
                    ui.label(tr("prefs.jpeg_quality"));
                    ui.add(egui::Slider::new(&mut q.jpeg_quality, 0..=100));
                } else {
                    ui.label(tr("prefs.tiff_compression"));
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut q.lzw, false, tr("prefs.none"));
                        ui.radio_value(&mut q.lzw, true, "LZW");
                    });
                }
                ui.end_row();
                ui.label(tr("prefs.destination"));
                ui.vertical(|ui| {
                    let mut custom = q.folder.is_some();
                    ui.radio_value(&mut custom, false, tr("prefs.dest_original"));
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut custom, true, tr("prefs.dest_custom"));
                        if custom {
                            let shown = q
                                .folder
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            ui.weak(shown);
                            if ui.button(tr("prefs.browse")).clicked() {
                                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                    q.folder = Some(p);
                                }
                            }
                        }
                    });
                    if !custom {
                        q.folder = None;
                    } else if q.folder.is_none() {
                        q.folder = Some(dirs_pictures());
                    }
                });
                ui.end_row();
            });
        ui.weak(tr("prefs.quick_export_naming"));
    }

    fn performance(&mut self, ui: &mut egui::Ui) {
        let d = &mut self.draft;
        ui.add_enabled(false, egui::Checkbox::new(&mut d.gpu, tr("prefs.gpu")));
        ui.label(tr("prefs.preview_quality"));
        for (q, key) in [
            (PreviewQuality::Adaptive, "prefs.quality.adaptive"),
            (PreviewQuality::Full, "prefs.quality.full"),
            (PreviewQuality::Lower, "prefs.quality.lower"),
        ] {
            ui.radio_value(&mut d.preview_quality, q, tr(key));
        }
        ui.weak(tr("prefs.next_launch"));
    }

    fn link_tab(&mut self, ui: &mut egui::Ui) {
        let l = &mut self.link;
        egui::Grid::new("prefs_link")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr("prefs.photocraft_exe"));
                ui.horizontal(|ui| {
                    let shown = match l.photocraft() {
                        Some(p) if l.photocraft_exe.as_os_str().is_empty() => {
                            format!("{} ({})", p.display(), tr("prefs.auto_detected"))
                        }
                        Some(p) => p.display().to_string(),
                        None => tr("prefs.not_found").to_string(),
                    };
                    ui.weak(shown);
                    if ui.button(tr("prefs.browse")).clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("PhotoCraft", &["exe"])
                            .pick_file()
                        {
                            l.photocraft_exe = p;
                        }
                    }
                });
                ui.end_row();
                ui.label(tr("prefs.control_port"));
                ui.add(egui::DragValue::new(&mut l.port).range(1024..=65535));
                ui.end_row();
                ui.label(tr("prefs.exchange_folder"));
                ui.horizontal(|ui| {
                    ui.weak(l.exchange_dir.display().to_string());
                    if ui.button(tr("prefs.browse")).clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            l.exchange_dir = p;
                        }
                    }
                });
                ui.end_row();
                ui.label(tr("prefs.hotkey"));
                ui.label("Ctrl+Alt+A");
                ui.end_row();
            });
        ui.checkbox(&mut self.draft.keep_in_tray, tr("prefs.keep_in_tray"));
        ui.weak(tr("prefs.tray_hint"));
    }
}

/// Reference-image dropdown (also used in the toolbar).
pub fn reference_combo(ui: &mut egui::Ui, id: &str, r: &mut ReferenceImage) -> bool {
    let label = |r: ReferenceImage| match r {
        ReferenceImage::Original => tr("reference.original"),
        ReferenceImage::NeutralBw => tr("reference.neutral"),
    };
    let before = *r;
    egui::ComboBox::from_id_salt(id)
        .selected_text(label(*r))
        .show_ui(ui, |ui| {
            for v in [ReferenceImage::Original, ReferenceImage::NeutralBw] {
                ui.selectable_value(r, v, label(v));
            }
        });
    *r != before
}

fn dirs_pictures() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.picture_dir().map(|p| p.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir)
}
