//! Left panel (BUILD_PLAN §8.2), top to bottom: Search · Categories · Presets (thumbnails) · Filters
//! (with look thumbnails) · Last Edits · History · Original Image. Also the small dialogs the panel
//! opens (rename, delete, create category) and the Save Preset dialog.
//!
//! The panel edits the [`Library`] directly (favourites, categories) and reports everything that needs
//! the app (applying settings, file dialogs, history) through [`LeftOut`].

use crate::history::History;
use crate::i18n::{tr, trf};
use crate::library::{CategoryInfo, Library, NameStatus};
use crate::prefs::Workspace;
use egui::text::LayoutJob;
use egui::{
    vec2, Align, Align2, Color32, FontId, Key, Layout, Rect, RichText, Sense, Shape, Stroke,
    TextFormat, TextureHandle, Ui,
};
use silverazo_core::presets::borders::{border_name, BORDER_TYPE_TABLE};
use silverazo_core::presets::burns::BURNS;
use silverazo_core::presets::tonings::TONINGS;
use silverazo_core::presets::vignettes::VIGNETTES;
use silverazo_core::presets::FILM_GRAIN_PROFILES;
use silverazo_core::settings::{ColorFilterPreset, Settings};
use std::collections::HashMap;

pub const YELLOW: Color32 = Color32::from_rgb(250, 210, 40);
const RED: Color32 = Color32::from_rgb(240, 80, 70);
const TEXT: Color32 = Color32::from_gray(215);
const LATER: Color32 = Color32::from_gray(120);
const TILE: Color32 = Color32::from_gray(48);
const TILE_SEL: Color32 = Color32::from_gray(70);

// ---- thumbnails -------------------------------------------------------------------------------

/// Fingerprint of a Settings value (thumbnails are re-rendered when it changes).
pub fn settings_hash(s: &Settings) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(s).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// Thumbnail cache of the open image: key → (settings fingerprint, texture).
#[derive(Default)]
pub struct Thumbs {
    image_id: u64,
    map: HashMap<String, (u64, TextureHandle)>,
    pending: HashMap<String, u64>,
    /// Asked for while drawing and not yet queued: (key, fingerprint, settings).
    pub wanted: Vec<(String, u64, Settings)>,
}

impl Thumbs {
    /// Starts a new cache for image `image_id` (0 = no image).
    pub fn reset(&mut self, image_id: u64) {
        *self = Self {
            image_id,
            ..Default::default()
        };
    }

    /// The thumbnail for `key` rendered with `s`; asks for a new one if missing or out of date (the old
    /// one is returned meanwhile).
    pub fn get(&mut self, key: &str, s: &Settings) -> Option<TextureHandle> {
        if self.image_id == 0 {
            return None;
        }
        let h = settings_hash(s);
        let have = self.map.get(key);
        if have.map(|(hh, _)| *hh) != Some(h)
            && self.pending.get(key) != Some(&h)
            && !self.wanted.iter().any(|(k, ..)| k == key)
        {
            self.wanted.push((key.to_string(), h, s.clone()));
        }
        have.map(|(_, t)| t.clone())
    }

    /// Job key sent to the render worker: `key|fingerprint`.
    pub fn job_key(key: &str, h: u64) -> String {
        format!("{key}|{h:x}")
    }

    pub fn mark_queued(&mut self, key: &str, h: u64) {
        self.pending.insert(key.to_string(), h);
    }

    /// A finished thumbnail from the worker.
    pub fn done(&mut self, image_id: u64, job_key: &str, tex: TextureHandle) {
        if image_id != self.image_id {
            return;
        }
        let Some((key, h)) = job_key.rsplit_once('|') else {
            return;
        };
        let h = u64::from_str_radix(h, 16).unwrap_or(0);
        if self.pending.get(key) == Some(&h) {
            self.pending.remove(key);
        }
        self.map.insert(key.to_string(), (h, tex));
    }
}

/// Paints a thumbnail (or a placeholder) centred in `rect`.
fn paint_thumb(ui: &Ui, rect: Rect, tex: Option<&TextureHandle>) {
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 3.0, Color32::from_gray(30));
    match tex {
        Some(t) => {
            let size = t.resolution_vec2();
            let k = (rect.width() / size.x).min(rect.height() / size.y);
            let r = Rect::from_center_size(rect.center(), size * k);
            p.image(
                t.id(),
                r,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "…",
                FontId::proportional(16.0),
                LATER,
            );
        }
    }
}

// ---- state ------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CatFilter {
    #[default]
    All,
    Builtin,
    Personal,
}

/// A small dialog opened from the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    RenamePreset {
        id: String,
        name: String,
    },
    DeletePreset {
        id: String,
        dont_ask: bool,
    },
    CreateCategory {
        name: String,
        favorite: bool,
        /// Presets to put in it right away ("Make a copy to… › Create").
        add: Vec<String>,
    },
    RenameCategory {
        key: String,
        name: String,
    },
    DeleteCategory {
        key: String,
    },
}

pub struct LeftState {
    pub search: String,
    /// Selected category key.
    pub category: String,
    /// Categories switch: off shows every preset.
    pub categories_on: bool,
    pub cat_filter: CatFilter,
    pub cat_favorites: bool,
    pub preset_favorites: bool,
    pub preset_recent: bool,
    open: HashMap<&'static str, bool>,
    /// Filter whose look thumbnails are unfolded.
    looks_open: Option<usize>,
    /// Last preset clicked (highlighted).
    pub current: Option<String>,
    pub dialog: Option<Dialog>,
    /// Scroll position of the panel (read by tests).
    pub scroll_y: f32,
}

impl Default for LeftState {
    fn default() -> Self {
        Self {
            search: String::new(),
            category: "b:all".into(),
            categories_on: true,
            cat_filter: CatFilter::All,
            cat_favorites: false,
            preset_favorites: false,
            preset_recent: false,
            open: HashMap::new(),
            looks_open: None,
            current: None,
            dialog: None,
            scroll_y: 0.0,
        }
    }
}

impl LeftState {
    fn is_open(&self, id: &'static str) -> bool {
        self.open.get(id).copied().unwrap_or(true)
    }
    fn toggle(&mut self, id: &'static str) {
        let o = self.is_open(id);
        self.open.insert(id, !o);
    }
}

/// Things the app has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum LeftAction {
    SavePreset,
    Import,
    /// Export all custom (false) or all imported (true) presets.
    ExportAll(bool),
    ExportPreset(String),
    UpdatePreset(String),
    SelectHistory(usize),
    RemoveLastEdit(usize),
    Workspace,
}

#[derive(Default)]
pub struct LeftOut {
    /// Settings to apply as one history step: (label, settings).
    pub apply: Option<(String, Settings)>,
    /// Settings to preview while hovering an entry.
    pub hover: Option<Settings>,
    pub actions: Vec<LeftAction>,
    /// The library was changed and should be saved.
    pub library_changed: bool,
}

pub struct LeftIn<'a> {
    pub settings: &'a Settings,
    pub history: &'a History,
    pub original: Option<&'a TextureHandle>,
    pub workspace: &'a Workspace,
}

// ---- filters and looks ------------------------------------------------------------------------

/// The 9 filters (key, check, add). Also used by the right panel's "+ Add filter" menu.
pub(crate) type FilterEntry = (&'static str, fn(&Settings) -> bool, fn(&mut Settings));

pub(crate) const FILTERS: [FilterEntry; 11] = [
    (
        "filter.color_filter",
        |s| s.color_filter.present,
        |s| s.color_filter.present = true,
    ),
    (
        "filter.basic",
        |s| s.basic.present,
        |s| s.basic.present = true,
    ),
    (
        "filter.selective_tones",
        |s| s.selective_tones.present,
        |s| s.selective_tones.present = true,
    ),
    (
        "filter.dodge_burn",
        |s| s.dodge_burn.present,
        |s| s.dodge_burn.present = true,
    ),
    (
        "filter.light_shaping",
        |s| s.light_shaping.present,
        |s| s.light_shaping.present = true,
    ),
    ("filter.haze", |s| s.haze.present, |s| s.haze.present = true),
    (
        "filter.film_grain",
        |s| s.film_grain.present,
        |s| s.film_grain.present = true,
    ),
    (
        "filter.toning",
        |s| s.toning.present,
        |s| s.toning.present = true,
    ),
    (
        "filter.vignette",
        |s| s.vignette.present,
        |s| s.vignette.present = true,
    ),
    (
        "filter.burn_edges",
        |s| s.burn_edges.present,
        |s| s.burn_edges.present = true,
    ),
    (
        "filter.borders",
        |s| s.borders.present,
        |s| s.borders.present = true,
    ),
];

/// Filters that have looks: Color Filter, Film Grain, Toning, Vignette, Burn Edges, Borders.
fn has_looks(i: usize) -> bool {
    matches!(i, 0 | 4..=8)
}

/// Looks of filter `i` applied on top of `base`: (id, name, settings).
pub fn looks(i: usize, base: &Settings) -> Vec<(String, String, Settings)> {
    let with = |f: &dyn Fn(&mut Settings)| {
        let mut s = base.clone();
        f(&mut s);
        s
    };
    match i {
        0 => ColorFilterPreset::ALL
            .into_iter()
            .map(|p| {
                let s = with(&|s| {
                    s.color_filter.present = true;
                    s.color_filter.set_preset(p);
                });
                let name = tr(&format!("cf.{}", p.name().to_lowercase())).to_string();
                (p.name().to_string(), name, s)
            })
            .collect(),
        4 => FILM_GRAIN_PROFILES
            .iter()
            .map(|p| {
                let s = with(&|s| {
                    s.film_grain.present = true;
                    s.film_grain.profile_id = p.id.to_string();
                });
                (p.id.to_string(), p.name.to_string(), s)
            })
            .collect(),
        5 => TONINGS
            .iter()
            .map(|p| {
                let s = with(&|s| {
                    p.apply_to(&mut s.toning);
                    s.toning.present = true;
                    if s.toning.strength == 0.0 {
                        s.toning.strength = 100.0;
                    }
                });
                (p.id.to_string(), p.name.to_string(), s)
            })
            .collect(),
        6 => VIGNETTES
            .iter()
            .map(|p| {
                let s = with(&|s| {
                    p.apply_to(&mut s.vignette);
                    s.vignette.present = true;
                });
                (p.id.to_string(), p.name.to_string(), s)
            })
            .collect(),
        7 => BURNS
            .iter()
            .map(|p| {
                let s = with(&|s| {
                    p.apply_to(&mut s.burn_edges);
                    s.burn_edges.present = true;
                });
                (p.id.to_string(), p.name.to_string(), s)
            })
            .collect(),
        8 => (1..=BORDER_TYPE_TABLE.len())
            .map(|n| {
                let id = format!("type_{n}");
                let s = with(&|s| {
                    s.borders.present = true;
                    s.borders.border_id = id.clone();
                });
                let name = border_name(&id).unwrap_or_default();
                (id, name, s)
            })
            .collect(),
        _ => Vec::new(),
    }
}

// ---- search -----------------------------------------------------------------------------------

/// Byte ranges where a word of `name` starts with `q` (prefix match, case-insensitive).
fn match_ranges(name: &str, q: &str) -> Vec<(usize, usize)> {
    if q.is_empty() {
        return Vec::new();
    }
    let lower = name.to_lowercase();
    if lower.len() != name.len() {
        // Lower-casing changed the byte layout: match without highlighting positions.
        return if lower.contains(q) {
            vec![(0, 0)]
        } else {
            Vec::new()
        };
    }
    lower
        .char_indices()
        .filter(|(i, _)| {
            (*i == 0 || lower[..*i].ends_with([' ', ':', '(', '-', '_', '/']))
                && lower[*i..].starts_with(q)
        })
        .map(|(i, _)| (i, i + q.len()))
        .collect()
}

pub fn matches(name: &str, q: &str) -> bool {
    q.is_empty() || !match_ranges(name, q).is_empty()
}

/// `name` with the search matches on a yellow background.
fn highlighted(name: &str, q: &str, color: Color32, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::proportional(size);
    let plain = TextFormat::simple(font.clone(), color);
    let hit = TextFormat {
        background: YELLOW,
        color: Color32::BLACK,
        ..TextFormat::simple(font, Color32::BLACK)
    };
    let mut at = 0;
    for (a, b) in match_ranges(name, q) {
        if b <= at || a == b {
            continue;
        }
        job.append(&name[at..a], 0.0, plain.clone());
        job.append(&name[a..b], 0.0, hit.clone());
        at = b;
    }
    job.append(&name[at..], 0.0, plain);
    job
}

// ---- section header ---------------------------------------------------------------------------

/// Section header: chevron + title + count, `right` filled from the right edge. Returns true if the
/// chevron was clicked.
fn header(
    ui: &mut Ui,
    open: bool,
    title: &str,
    count: Option<usize>,
    right: impl FnOnce(&mut Ui),
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        let chevron = if open { "⏷" } else { "⏵" };
        let r = ui.add(
            egui::Button::new(RichText::new(format!("{chevron}  {title}")).strong()).frame(false),
        );
        clicked = r.clicked();
        if let Some(n) = count {
            ui.weak(format!("({n})"));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    clicked
}

/// The "≡" menu shared by the preset sections.
fn section_menu(ui: &mut Ui, out: &mut LeftOut) {
    ui.menu_button("≡", |ui| {
        for (key, a) in [
            ("left.menu.save", LeftAction::SavePreset),
            ("left.menu.import", LeftAction::Import),
            ("left.menu.export_custom", LeftAction::ExportAll(false)),
            ("left.menu.export_imported", LeftAction::ExportAll(true)),
        ] {
            if ui.button(tr(key)).clicked() {
                ui.close();
                out.actions.push(a);
            }
        }
    });
}

fn toggle_label(ui: &mut Ui, on: bool, text: &str) -> bool {
    let t = if on {
        RichText::new(text)
            .color(Color32::BLACK)
            .background_color(YELLOW)
    } else {
        RichText::new(text)
    };
    ui.add(egui::Button::new(t).small()).clicked()
}

// ---- the panel --------------------------------------------------------------------------------

pub fn show(
    ui: &mut Ui,
    st: &mut LeftState,
    lib: &mut Library,
    thumbs: &mut Thumbs,
    input: &LeftIn,
) -> LeftOut {
    let mut out = LeftOut::default();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut st.search)
                .hint_text(tr("left.search"))
                .desired_width(ui.available_width() - 28.0),
        );
        if !st.search.is_empty() && ui.small_button("✕").clicked() {
            st.search.clear();
        }
    });
    let q = st.search.trim().to_lowercase();
    let avail = ui.available_height();
    let thumb_h = if input.original.is_some() { 150.0 } else { 0.0 };
    let ws = input.workspace;

    let scroll = egui::ScrollArea::vertical()
        .id_salt("left_scroll")
        .max_height((avail - thumb_h - 8.0).max(100.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Keep the right edge free for the (floating) scroll bar: buttons placed there would
            // otherwise sit under it, and a click would jump the list instead.
            let w = ui.available_width() - ui.spacing().scroll.bar_width - 6.0;
            ui.set_max_width(w);
            if ws.categories {
                categories(ui, st, lib, &q, &mut out);
                ui.separator();
            }
            if ws.presets {
                presets(ui, st, lib, thumbs, ws, input.settings, &q, &mut out);
                ui.separator();
            }
            if ws.filters {
                filters(ui, st, thumbs, input.settings, &mut out);
                ui.separator();
            }
            if ws.last_edits {
                last_edits(ui, st, lib, thumbs, &mut out);
                ui.separator();
            }
            if ws.history {
                history(ui, st, input.history, &mut out);
            }
        });
    st.scroll_y = scroll.state.clamped_offset().y;

    if let Some(t) = input.original {
        ui.separator();
        ui.label(tr("left.original"));
        let size = t.resolution_vec2();
        let k = (ui.available_width() / size.x).min(120.0 / size.y);
        ui.image((t.id(), vec2(size.x * k, size.y * k)));
    }
    out
}

fn categories(ui: &mut Ui, st: &mut LeftState, lib: &mut Library, q: &str, out: &mut LeftOut) {
    let all = lib.all_categories();
    let shown: Vec<CategoryInfo> = all
        .iter()
        .filter(|c| !lib.hidden_categories.contains(&c.key))
        .filter(|c| match st.cat_filter {
            CatFilter::All => true,
            CatFilter::Builtin => c.builtin,
            CatFilter::Personal => !c.builtin,
        })
        .filter(|c| !st.cat_favorites || lib.favorite_categories.contains(&c.key))
        .filter(|c| matches(&c.name, q))
        .cloned()
        .collect();
    let open = st.is_open("categories");
    let mut on = st.categories_on;
    let toggled = header(ui, open, tr("left.categories"), Some(shown.len()), |ui| {
        ui.menu_button("+", |ui| {
            if ui.button(tr("left.create_category")).clicked() {
                ui.close();
                st.dialog = Some(Dialog::CreateCategory {
                    name: String::new(),
                    favorite: false,
                    add: Vec::new(),
                });
            }
            if ui.button(tr("left.manage_workspace")).clicked() {
                ui.close();
                out.actions.push(LeftAction::Workspace);
            }
        });
        crate::widgets::toggle_switch(ui, &mut on).on_hover_text(tr("left.categories_switch"));
    });
    st.categories_on = on;
    if toggled {
        st.toggle("categories");
    }
    if !open {
        return;
    }
    ui.add_enabled_ui(st.categories_on, |ui| {
        ui.horizontal(|ui| {
            for (f, key) in [
                (CatFilter::Builtin, "left.builtin"),
                (CatFilter::Personal, "left.personal"),
            ] {
                if toggle_label(ui, st.cat_filter == f, tr(key)) {
                    st.cat_filter = if st.cat_filter == f {
                        CatFilter::All
                    } else {
                        f
                    };
                }
            }
            if toggle_label(ui, st.cat_favorites, "★") {
                st.cat_favorites = !st.cat_favorites;
            }
        });
        // Current category with previous / next arrows.
        ui.horizontal(|ui| {
            let i = shown.iter().position(|c| c.key == st.category);
            if ui.small_button("◀").clicked() && !shown.is_empty() {
                let n = i.map_or(0, |i| (i + shown.len() - 1) % shown.len());
                st.category = shown[n].key.clone();
            }
            let name = all
                .iter()
                .find(|c| c.key == st.category)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(name).color(YELLOW).strong()).truncate());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("▶").clicked() && !shown.is_empty() {
                    let n = i.map_or(0, |i| (i + 1) % shown.len());
                    st.category = shown[n].key.clone();
                }
            });
        });
        egui::ScrollArea::vertical()
            .id_salt("cat_tiles")
            .max_height(150.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let w = ((ui.available_width() - 6.0) / 2.0).floor();
                for row in shown.chunks(2) {
                    ui.horizontal(|ui| {
                        for c in row {
                            category_tile(ui, c, w, st, lib, q, out);
                        }
                    });
                }
            });
    });
}

fn category_tile(
    ui: &mut Ui,
    c: &CategoryInfo,
    w: f32,
    st: &mut LeftState,
    lib: &mut Library,
    q: &str,
    out: &mut LeftOut,
) {
    let sel = st.category == c.key;
    let bg = ui.painter().add(Shape::Noop);
    let r = ui.allocate_ui_with_layout(vec2(w, 24.0), Layout::right_to_left(Align::Center), |ui| {
        ui.set_width(w);
        ui.set_height(24.0);
        ui.menu_button("⋯", |ui| category_menu(ui, c, st, lib, out));
        let fav = lib.favorite_categories.contains(&c.key);
        if ui
            .add(egui::Button::new(if fav { "★" } else { "☆" }).frame(false))
            .on_hover_text(tr("left.favorite"))
            .clicked()
        {
            lib.toggle_category_favorite(&c.key);
            out.library_changed = true;
        }
        if c.builtin {
            ui.weak("🔒").on_hover_text(tr("left.locked"));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add_space(4.0);
            let color = if sel { YELLOW } else { TEXT };
            if ui
                .add(
                    egui::Label::new(highlighted(&c.name, q, color, 12.5))
                        .sense(Sense::click())
                        .truncate(),
                )
                .clicked()
            {
                st.category = c.key.clone();
            }
        });
    });
    let rect = r.response.rect;
    ui.painter().set(
        bg,
        Shape::rect_filled(rect, 4.0, if sel { TILE_SEL } else { TILE }),
    );
    if sel {
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(1.0, YELLOW),
            egui::StrokeKind::Inside,
        );
    }
}

fn category_menu(
    ui: &mut Ui,
    c: &CategoryInfo,
    st: &mut LeftState,
    lib: &mut Library,
    out: &mut LeftOut,
) {
    ui.menu_button(tr("left.copy_to"), |ui| {
        let members = lib.members(&c.key);
        for t in lib
            .all_categories()
            .into_iter()
            .filter(|t| t.editable && t.key != c.key)
        {
            if ui.button(&t.name).clicked() {
                ui.close();
                lib.add_to_category(&t.key, &members);
                out.library_changed = true;
            }
        }
        if ui.button(tr("left.create_category")).clicked() {
            ui.close();
            st.dialog = Some(Dialog::CreateCategory {
                name: String::new(),
                favorite: false,
                add: members,
            });
        }
    });
    if ui.button(tr("left.hide")).clicked() {
        ui.close();
        lib.set_category_hidden(&c.key, true);
        if st.category == c.key {
            st.category = "b:all".into();
        }
        out.library_changed = true;
    }
    if c.editable {
        if ui.button(tr("left.rename")).clicked() {
            ui.close();
            st.dialog = Some(Dialog::RenameCategory {
                key: c.key.clone(),
                name: c.name.clone(),
            });
        }
        if ui.button(tr("left.delete")).clicked() {
            ui.close();
            st.dialog = Some(Dialog::DeleteCategory { key: c.key.clone() });
        }
    }
}

/// Preset keys shown in the Presets section.
fn preset_keys(st: &LeftState, lib: &Library, q: &str) -> Vec<(String, String, Settings)> {
    let everything = || {
        let mut v = lib.members("b:all");
        v.extend(lib.members("p:custom"));
        v.extend(lib.members("p:imported"));
        v
    };
    let keys = if !q.is_empty() || !st.categories_on {
        everything()
    } else {
        lib.members(&st.category)
    };
    keys.into_iter()
        .filter(|k| {
            let fav = st.preset_favorites && lib.is_favorite(k);
            let recent = st.preset_recent && lib.recent.contains(k);
            (!st.preset_favorites && !st.preset_recent) || fav || recent
        })
        .filter_map(|k| lib.resolve(&k).map(|(n, s)| (k, n, s)))
        .filter(|(_, n, _)| matches(n, q))
        .collect()
}

#[allow(clippy::too_many_arguments)] // the section needs the whole panel context
fn presets(
    ui: &mut Ui,
    st: &mut LeftState,
    lib: &mut Library,
    thumbs: &mut Thumbs,
    ws: &Workspace,
    current: &Settings,
    q: &str,
    out: &mut LeftOut,
) {
    let items = preset_keys(st, lib, q);
    let open = st.is_open("presets");
    if header(ui, open, tr("left.presets"), Some(items.len()), |ui| {
        section_menu(ui, out)
    }) {
        st.toggle("presets");
    }
    if !open {
        return;
    }
    ui.horizontal(|ui| {
        if toggle_label(
            ui,
            st.preset_favorites,
            &format!("★ {}", tr("left.favorites")),
        ) {
            st.preset_favorites = !st.preset_favorites;
        }
        if toggle_label(ui, st.preset_recent, &format!("🕘 {}", tr("left.recent"))) {
            st.preset_recent = !st.preset_recent;
        }
    });
    if items.is_empty() {
        ui.weak(tr("left.no_presets"));
        return;
    }
    let cols = if ws.large_thumbs { 1 } else { 2 };
    let gap = 6.0;
    let cw = ((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).floor();
    let ih = (cw * 0.68).round();
    for row in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (key, name, s) in row {
                preset_cell(ui, key, name, s, current, cw, ih, st, lib, thumbs, q, out);
            }
        });
        ui.add_space(4.0);
    }
}

#[allow(clippy::too_many_arguments)] // one cell needs the whole panel context
fn preset_cell(
    ui: &mut Ui,
    key: &str,
    name: &str,
    s: &Settings,
    current: &Settings,
    cw: f32,
    ih: f32,
    st: &mut LeftState,
    lib: &mut Library,
    thumbs: &mut Thumbs,
    q: &str,
    out: &mut LeftOut,
) {
    ui.allocate_ui_with_layout(vec2(cw, ih + 22.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(cw);
        let (rect, resp) = ui.allocate_exact_size(vec2(cw, ih), Sense::click());
        if ui.is_rect_visible(rect) {
            let tex = thumbs.get(key, s);
            paint_thumb(ui, rect, tex.as_ref());
            if st.current.as_deref() == Some(key) {
                ui.painter().rect_stroke(
                    rect,
                    3.0,
                    Stroke::new(2.0, YELLOW),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if resp.hovered() {
            out.hover = Some(lib.with_locals(key, s, current));
        }
        if resp.clicked() {
            st.current = Some(key.to_string());
            lib.mark_used(key);
            out.library_changed = true;
            out.apply = Some((name.to_string(), lib.with_locals(key, s, current)));
        }
        resp.on_hover_text(name);
        ui.allocate_ui_with_layout(vec2(cw, 20.0), Layout::right_to_left(Align::Center), |ui| {
            ui.menu_button("⋯", |ui| preset_menu(ui, key, st, lib, out));
            let fav = lib.is_favorite(key);
            if ui
                .add(egui::Button::new(if fav { "★" } else { "☆" }).frame(false))
                .on_hover_text(tr("left.favorite"))
                .clicked()
            {
                lib.toggle_favorite(key);
                out.library_changed = true;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(highlighted(name, q, TEXT, 11.5)).truncate());
            });
        });
    });
}

fn preset_menu(ui: &mut Ui, key: &str, st: &mut LeftState, lib: &mut Library, out: &mut LeftOut) {
    ui.menu_button(tr("left.add_to_category"), |ui| {
        let targets: Vec<CategoryInfo> = lib
            .all_categories()
            .into_iter()
            .filter(|t| t.editable)
            .collect();
        if targets.is_empty() {
            ui.weak(tr("left.no_personal_categories"));
        }
        for t in targets {
            if ui.button(&t.name).clicked() {
                ui.close();
                lib.add_to_category(&t.key, &[key.to_string()]);
                out.library_changed = true;
            }
        }
        if ui.button(tr("left.create_category")).clicked() {
            ui.close();
            st.dialog = Some(Dialog::CreateCategory {
                name: String::new(),
                favorite: false,
                add: vec![key.to_string()],
            });
        }
    });
    let Some(id) = key.strip_prefix("u:") else {
        return;
    };
    let Some(p) = lib.user(id) else { return };
    let (imported, current) = (p.imported, p.file.name.clone());
    ui.separator();
    if ui.button(tr("left.rename")).clicked() {
        ui.close();
        st.dialog = Some(Dialog::RenamePreset {
            id: id.to_string(),
            name: current,
        });
    }
    if !imported
        && ui
            .button(tr("left.update"))
            .on_hover_text(tr("left.update_hint"))
            .clicked()
    {
        ui.close();
        out.actions.push(LeftAction::UpdatePreset(id.to_string()));
    }
    if ui.button(tr("left.export")).clicked() {
        ui.close();
        out.actions.push(LeftAction::ExportPreset(id.to_string()));
    }
    if ui.button(tr("left.delete")).clicked() {
        ui.close();
        if lib.skip_delete_confirm {
            lib.delete(id);
            out.library_changed = true;
        } else {
            st.dialog = Some(Dialog::DeletePreset {
                id: id.to_string(),
                dont_ask: false,
            });
        }
    }
}

fn filters(ui: &mut Ui, st: &mut LeftState, thumbs: &mut Thumbs, s: &Settings, out: &mut LeftOut) {
    let open = st.is_open("filters");
    if header(ui, open, tr("left.filters"), Some(FILTERS.len()), |_| {}) {
        st.toggle("filters");
    }
    if !open {
        return;
    }
    for (i, (key, present, add)) in FILTERS.iter().enumerate() {
        ui.horizontal(|ui| {
            let on = present(s);
            let label = if on {
                format!("✔ {}", tr(key))
            } else {
                format!("+ {}", tr(key))
            };
            if ui
                .add_enabled(!on, egui::Button::new(label).frame(false))
                .on_hover_text(tr("left.add_filter"))
                .clicked()
            {
                let mut n = s.clone();
                add(&mut n);
                out.apply = Some((tr(key).to_string(), n));
            }
            if has_looks(i) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let unfolded = st.looks_open == Some(i);
                    if ui
                        .add(egui::Button::new(if unfolded { "⏷" } else { "⏵" }).frame(false))
                        .on_hover_text(tr("left.looks"))
                        .clicked()
                    {
                        st.looks_open = if unfolded { None } else { Some(i) };
                    }
                });
            }
        });
        if st.looks_open == Some(i) {
            look_grid(ui, i, key, s, thumbs, out);
        }
    }
}

fn look_grid(
    ui: &mut Ui,
    i: usize,
    filter_key: &str,
    base: &Settings,
    thumbs: &mut Thumbs,
    out: &mut LeftOut,
) {
    let items = looks(i, base);
    let cols = 3;
    let gap = 4.0;
    let cw = ((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).floor();
    let ih = (cw * 0.68).round();
    for row in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (id, name, s) in row {
                ui.allocate_ui_with_layout(
                    vec2(cw, ih + 16.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(cw);
                        let (rect, resp) = ui.allocate_exact_size(vec2(cw, ih), Sense::click());
                        if ui.is_rect_visible(rect) {
                            let tex = thumbs.get(&format!("look:{i}:{id}"), s);
                            paint_thumb(ui, rect, tex.as_ref());
                        }
                        if resp.hovered() {
                            out.hover = Some(s.clone());
                        }
                        if resp.clicked() {
                            out.apply = Some((format!("{}: {name}", tr(filter_key)), s.clone()));
                        }
                        ui.add(egui::Label::new(RichText::new(name).size(10.5)).truncate());
                    },
                );
            }
        });
    }
    ui.add_space(4.0);
}

fn last_edits(
    ui: &mut Ui,
    st: &mut LeftState,
    lib: &mut Library,
    thumbs: &mut Thumbs,
    out: &mut LeftOut,
) {
    let open = st.is_open("last_edits");
    if header(
        ui,
        open,
        tr("left.last_edits"),
        Some(lib.last_edits.len()),
        |_| {},
    ) {
        st.toggle("last_edits");
    }
    if !open {
        return;
    }
    if lib.last_edits.is_empty() {
        ui.weak(tr("left.no_last_edits"));
    }
    let w = ui.available_width();
    let mut remove = None;
    for (i, e) in lib.last_edits.iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
        if ui.is_rect_visible(rect) {
            if resp.hovered() {
                ui.painter().rect_filled(rect, 3.0, TILE);
            }
            let t = Rect::from_min_size(rect.min + vec2(2.0, 2.0), vec2(54.0, 36.0));
            let tex = thumbs.get(&format!("last:{i}"), &e.settings);
            paint_thumb(ui, t, tex.as_ref());
            ui.painter().text(
                egui::pos2(t.right() + 8.0, rect.center().y),
                Align2::LEFT_CENTER,
                &e.when,
                FontId::proportional(12.5),
                TEXT,
            );
        }
        if resp.hovered() {
            out.hover = Some(e.settings.clone());
            let trash = Rect::from_center_size(
                egui::pos2(rect.right() - 14.0, rect.center().y),
                vec2(22.0, 22.0),
            );
            if ui
                .put(trash, egui::Button::new("🗑").frame(false))
                .on_hover_text(tr("left.remove"))
                .clicked()
            {
                remove = Some(i);
                continue;
            }
        }
        if resp.clicked() {
            out.apply = Some((trf("left.last_edit_label", &[&e.when]), e.settings.clone()));
        }
    }
    if let Some(i) = remove {
        out.actions.push(LeftAction::RemoveLastEdit(i));
    }
}

fn history(ui: &mut Ui, st: &mut LeftState, h: &History, out: &mut LeftOut) {
    let open = st.is_open("history");
    if header(ui, open, tr("left.history"), Some(h.steps().len()), |_| {}) {
        st.toggle("history");
    }
    if !open {
        return;
    }
    let pos = h.pos();
    let mut last_group: Option<&str> = None;
    for (i, step) in h.steps().iter().enumerate() {
        if let Some(g) = step.group.as_deref() {
            if last_group != Some(g) {
                ui.weak(g);
            }
        }
        last_group = step.group.as_deref();
        let color = match i.cmp(&pos) {
            std::cmp::Ordering::Equal => YELLOW,
            std::cmp::Ordering::Less => TEXT,
            std::cmp::Ordering::Greater => LATER,
        };
        let indent = if step.group.is_some() { "    " } else { "" };
        let r = ui.add(
            egui::Label::new(
                RichText::new(format!("{indent}{}. {}", i + 1, step.label)).color(color),
            )
            .sense(Sense::click())
            .truncate(),
        );
        if r.clicked() {
            out.actions.push(LeftAction::SelectHistory(i));
        }
    }
}

// ---- dialogs ----------------------------------------------------------------------------------

fn dialog_window(title: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string())
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
}

/// Text field that takes focus when the dialog opens. Returns true when Enter was pressed.
fn name_field(ui: &mut Ui, name: &mut String) -> bool {
    let r = ui.add(egui::TextEdit::singleline(name).desired_width(260.0));
    if !r.has_focus() && !r.lost_focus() && ui.memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

/// Shows the open panel dialog, if any.
pub fn dialogs(ctx: &egui::Context, st: &mut LeftState, lib: &mut Library, out: &mut LeftOut) {
    let Some(d) = st.dialog.as_mut() else { return };
    // Esc = Cancel. Enter = the highlighted button (in name dialogs, Enter in the field does the same).
    let (enter_key, esc) = crate::widgets::dialog_keys(ctx);
    let mut close = esc;
    let mut error: Option<String> = None;
    match d {
        Dialog::RenamePreset { id, name } => {
            dialog_window(tr("left.rename_preset")).show(ctx, |ui| {
                let enter = name_field(ui, name);
                let status = lib.name_status(name);
                if status == NameStatus::Builtin {
                    ui.colored_label(RED, tr("save.builtin"));
                }
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty() && status != NameStatus::Builtin;
                    if crate::widgets::default_button_enabled(
                        ui,
                        tr("button.ok"),
                        enter || enter_key,
                        ok,
                    ) && lib.rename(id, name).is_ok()
                    {
                        out.library_changed = true;
                        close = true;
                    }
                    if crate::widgets::cancel_button(ui, tr("button.cancel"), false) {
                        close = true;
                    }
                });
            });
        }
        Dialog::DeletePreset { id, dont_ask } => {
            dialog_window(tr("left.delete_preset")).show(ctx, |ui| {
                let name = lib
                    .user(id)
                    .map(|p| p.file.name.clone())
                    .unwrap_or_default();
                ui.label(trf("left.delete_preset_q", &[&name]));
                ui.checkbox(dont_ask, tr("left.dont_ask"));
                ui.horizontal(|ui| {
                    if crate::widgets::default_button(ui, tr("left.delete"), enter_key) {
                        lib.delete(id);
                        lib.skip_delete_confirm = *dont_ask;
                        out.library_changed = true;
                        close = true;
                    }
                    if crate::widgets::cancel_button(ui, tr("button.cancel"), false) {
                        close = true;
                    }
                });
            });
        }
        Dialog::CreateCategory {
            name,
            favorite,
            add,
        } => {
            dialog_window(tr("left.create_category")).show(ctx, |ui| {
                ui.label(tr("left.category_name"));
                let enter = name_field(ui, name);
                ui.checkbox(favorite, tr("left.mark_favorite"));
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty();
                    if crate::widgets::default_button_enabled(
                        ui,
                        tr("left.create"),
                        enter || enter_key,
                        ok,
                    ) {
                        match lib.create_category(name, *favorite) {
                            Ok(key) => {
                                lib.add_to_category(&key, add);
                                out.library_changed = true;
                                close = true;
                            }
                            Err(_) => error = Some(tr("left.category_exists").to_string()),
                        }
                    }
                    if crate::widgets::cancel_button(ui, tr("button.cancel"), false) {
                        close = true;
                    }
                });
            });
        }
        Dialog::RenameCategory { key, name } => {
            dialog_window(tr("left.rename_category")).show(ctx, |ui| {
                let enter = name_field(ui, name);
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty();
                    if crate::widgets::default_button_enabled(
                        ui,
                        tr("button.ok"),
                        enter || enter_key,
                        ok,
                    ) && lib.rename_category(key, name).is_ok()
                    {
                        out.library_changed = true;
                        close = true;
                    }
                    if crate::widgets::cancel_button(ui, tr("button.cancel"), false) {
                        close = true;
                    }
                });
            });
        }
        Dialog::DeleteCategory { key } => {
            dialog_window(tr("left.delete_category")).show(ctx, |ui| {
                ui.label(tr("left.delete_category_q"));
                ui.horizontal(|ui| {
                    if crate::widgets::default_button(ui, tr("left.delete"), enter_key) {
                        lib.delete_category(key);
                        out.library_changed = true;
                        close = true;
                    }
                    if crate::widgets::cancel_button(ui, tr("button.cancel"), false) {
                        close = true;
                    }
                });
            });
        }
    }
    if let Some(e) = error {
        ctx.debug_painter().text(
            ctx.content_rect().center() + vec2(0.0, 70.0),
            Align2::CENTER_CENTER,
            e,
            FontId::proportional(13.0),
            RED,
        );
    }
    if close {
        if let Some(Dialog::DeleteCategory { key }) = &st.dialog {
            if *key == st.category {
                st.category = "b:all".into();
            }
        }
        st.dialog = None;
    }
}

/// The Save Preset dialog (§8.2).
pub struct SavePresetDialog {
    pub name: String,
    pub include_local: bool,
}

pub enum SaveResult {
    Open,
    Save { name: String, include_local: bool },
    Cancel,
}

impl Default for SavePresetDialog {
    fn default() -> Self {
        Self {
            name: String::new(),
            include_local: true,
        }
    }
}

impl SavePresetDialog {
    pub fn show(&mut self, ctx: &egui::Context, lib: &Library) -> SaveResult {
        let mut res = SaveResult::Open;
        let (enter_key, esc) = crate::widgets::dialog_keys(ctx);
        if esc {
            return SaveResult::Cancel;
        }
        dialog_window(tr("save.title")).show(ctx, |ui| {
            ui.label(tr("save.name"));
            let enter = name_field(ui, &mut self.name);
            ui.checkbox(&mut self.include_local, tr("save.include_local"));
            let status = lib.name_status(&self.name);
            match status {
                NameStatus::UpdatesExisting => {
                    ui.colored_label(YELLOW, tr("save.update_existing"));
                }
                NameStatus::Builtin => {
                    ui.colored_label(RED, tr("save.builtin"));
                }
                _ => {}
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let ok = matches!(status, NameStatus::New | NameStatus::UpdatesExisting);
                if crate::widgets::default_button_enabled(
                    ui,
                    tr("button.save"),
                    enter || enter_key,
                    ok,
                ) {
                    res = SaveResult::Save {
                        name: self.name.trim().to_string(),
                        include_local: self.include_local,
                    };
                }
                if crate::widgets::cancel_button(ui, tr("button.cancel"), false) {
                    res = SaveResult::Cancel;
                }
            });
        });
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_is_a_word_prefix_match() {
        assert!(matches("021 Dark Sky", "sky"));
        assert!(matches("021 Dark Sky", "da"));
        assert!(!matches("021 Dark Sky", "ark"));
        assert!(matches("Anything", ""));
        assert_eq!(match_ranges("Soft Glow", "gl"), vec![(5, 7)]);
    }

    /// Runs one frame of the panel in a 300×800 window.
    fn frame(ctx: &egui::Context, st: &mut LeftState, lib: &mut Library, events: Vec<egui::Event>) {
        let s = Settings::neutral();
        let h = History::new("Open", s.clone());
        let ws = Workspace::default();
        let input = LeftIn {
            settings: &s,
            history: &h,
            original: None,
            workspace: &ws,
        };
        let mut thumbs = Thumbs::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300.0, 800.0))),
            events,
            time: Some(ctx.input(|i| i.time) + 0.1),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            show(ui, st, lib, &mut thumbs, &input);
        });
        out.textures_delta.clear();
    }

    /// Scrolls the panel with the mouse wheel by `dy` points (negative = down) and lets it settle.
    fn wheel(ctx: &egui::Context, st: &mut LeftState, lib: &mut Library, dy: f32) {
        let p = egui::pos2(150.0, 400.0);
        frame(
            ctx,
            st,
            lib,
            vec![
                egui::Event::PointerMoved(p),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, dy),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Default::default(),
                },
            ],
        );
        for _ in 0..20 {
            frame(ctx, st, lib, vec![]);
        }
    }

    #[test]
    fn unfolding_looks_keeps_the_scroll_position() {
        let ctx = egui::Context::default();
        let mut st = LeftState::default();
        let mut lib = Library::default();
        frame(&ctx, &mut st, &mut lib, vec![]);
        for _ in 0..30 {
            wheel(&ctx, &mut st, &mut lib, -400.0);
        }
        wheel(&ctx, &mut st, &mut lib, 300.0);
        let before = st.scroll_y;
        assert!(before > 1000.0, "scrolled to {before}");
        st.looks_open = Some(6);
        for _ in 0..10 {
            frame(&ctx, &mut st, &mut lib, vec![]);
        }
        assert_eq!(st.scroll_y, before);
    }
    #[test]
    fn every_filter_with_looks_has_some() {
        let s = Settings::neutral();
        for i in 0..FILTERS.len() {
            assert_eq!(has_looks(i), !looks(i, &s).is_empty(), "filter {i}");
        }
        // Each look changes the settings it is applied to.
        for (_, name, l) in looks(5, &s) {
            assert!(l.toning.present, "{name}");
        }
    }
}
