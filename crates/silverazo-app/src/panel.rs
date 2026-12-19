//! Right panel (BUILD_PLAN §9 "Right panel"): Export button, Loupe & Histogram block (pinnable), Film
//! Types, the added filter sections in pipeline order, Local Adjustments (Phase 6) and Save Preset
//! (Phase 5). Everything edits [`Settings`] directly; ranges and defaults come from `settings.rs`.

use crate::i18n::tr;
use crate::prefs::ExportFormat;
use crate::render::Histogram;
use crate::widgets::{curve_editor, group, paint_histogram, Edit, Section, Slider};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, TextureHandle, Ui};
use silverazo_core::presets::borders::{border_name, BORDER_TYPE_TABLE};
use silverazo_core::presets::burns::BURNS;
use silverazo_core::presets::films::FILMS;
use silverazo_core::presets::tonings::TONINGS;
use silverazo_core::presets::vignettes::VIGNETTES;
use silverazo_core::presets::FILM_GRAIN_PROFILES;
use silverazo_core::settings::*;

/// Histogram channel buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HistChannel {
    Rgb,
    R,
    G,
    B,
    #[default]
    L,
}

/// UI-only state of the right panel.
#[derive(Default)]
pub struct PanelState {
    pub hist_channel: HistChannel,
    pub clip_shadows: bool,
    pub clip_highlights: bool,
    /// Zone under the pointer in the zone row.
    pub zone_hover: Option<u8>,
    /// Zone overlay pinned by a click.
    pub zone_pinned: Option<u8>,
    /// Loupe pinned to a clicked spot.
    pub loupe_pinned: bool,
}

impl PanelState {
    /// Zone whose pixels are hatched in the view.
    pub fn zone(&self) -> Option<u8> {
        self.zone_hover.or(self.zone_pinned)
    }
}

/// Things the panel asks the app to do.
pub enum Action {
    QuickExport(ExportFormat),
    ExportPrefs,
    /// "Place center" for the vignette was clicked.
    PlaceCenter,
    TogglePinBlock,
}

#[derive(Default)]
pub struct PanelOut {
    pub edit: Edit,
    /// Settings to preview while the pointer is over a dropdown entry.
    pub hover: Option<Settings>,
    pub actions: Vec<Action>,
}

/// Inputs the panel shows.
pub struct PanelIn<'a> {
    pub hist: Option<&'a Histogram>,
    /// Loupe textures (before, after).
    pub loupe: Option<(&'a TextureHandle, &'a TextureHandle)>,
    pub has_image: bool,
    pub export_format: ExportFormat,
    pub placing_center: bool,
}

/// The top block: Export button and Loupe & Histogram.
pub fn top_block(
    ui: &mut Ui,
    st: &mut PanelState,
    input: &PanelIn,
    pinned: bool,
    out: &mut PanelOut,
) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let fmt = input.export_format;
        let label = format!(
            "{} {}",
            tr("panel.export_as"),
            if fmt == ExportFormat::Jpeg {
                "JPEG"
            } else {
                "TIFF"
            }
        );
        if ui
            .add_enabled(
                input.has_image,
                egui::Button::new(label).min_size(vec2(200.0, 24.0)),
            )
            .on_hover_text(tr("panel.export_hint"))
            .clicked()
        {
            out.actions.push(Action::QuickExport(fmt));
        }
        ui.menu_button("▾", |ui| {
            if ui.button("TIFF").clicked() {
                out.actions.push(Action::QuickExport(ExportFormat::Tiff16));
                ui.close();
            }
            if ui.button("JPEG").clicked() {
                out.actions.push(Action::QuickExport(ExportFormat::Jpeg));
                ui.close();
            }
            ui.separator();
            if ui.button(tr("menu.preferences")).clicked() {
                out.actions.push(Action::ExportPrefs);
                ui.close();
            }
        });
    });
    ui.add_space(4.0);
    egui::Frame::group(ui.style())
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong(tr("panel.loupe_histogram"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let icon = if pinned { "📌" } else { "📍" };
                    if ui
                        .selectable_label(pinned, icon)
                        .on_hover_text(tr("panel.pin_block"))
                        .clicked()
                    {
                        out.actions.push(Action::TogglePinBlock);
                    }
                });
            });
            loupe(ui, st, input);
            histogram(ui, st, input.hist);
        });
}

fn loupe(ui: &mut Ui, st: &mut PanelState, input: &PanelIn) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 150.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    if let Some((before, after)) = input.loupe {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let mid = rect.center().x;
        ui.painter_at(Rect::from_min_max(rect.min, pos2(mid, rect.max.y)))
            .image(before.id(), rect, uv, Color32::WHITE);
        ui.painter_at(Rect::from_min_max(pos2(mid, rect.min.y), rect.max))
            .image(after.id(), rect, uv, Color32::WHITE);
        p.line_segment(
            [pos2(mid, rect.top()), pos2(mid, rect.bottom())],
            Stroke::new(1.5, Color32::from_rgb(250, 210, 40)),
        );
    } else {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tr("panel.loupe_hint"),
            FontId::proportional(12.0),
            ui.visuals().weak_text_color(),
        );
    }
    // Pin: tilted = follows the pointer, upright = fixed to the clicked spot.
    let pin = Rect::from_min_size(rect.right_top() + vec2(-26.0, 4.0), vec2(22.0, 22.0));
    let r = ui.interact(pin, ui.scope_id().with("loupe_pin"), Sense::click());
    p.rect_filled(pin, 4.0, Color32::from_black_alpha(140));
    p.text(
        pin.center(),
        Align2::CENTER_CENTER,
        if st.loupe_pinned { "📌" } else { "📍" },
        FontId::proportional(13.0),
        Color32::WHITE,
    );
    if r.on_hover_text(tr("panel.loupe_pin")).clicked() {
        st.loupe_pinned = !st.loupe_pinned;
    }
}

fn histogram(ui: &mut Ui, st: &mut PanelState, hist: Option<&Histogram>) {
    ui.horizontal(|ui| {
        for (c, name) in [
            (HistChannel::Rgb, "RGB"),
            (HistChannel::R, "R"),
            (HistChannel::G, "G"),
            (HistChannel::B, "B"),
            (HistChannel::L, "L"),
        ] {
            ui.selectable_value(&mut st.hist_channel, c, name);
        }
    });
    // Zone system row: hover hatches that zone in the view, click pins it.
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    let zw = row.width() / 11.0;
    st.zone_hover = None;
    for z in 0..11u8 {
        let r = Rect::from_min_size(row.min + vec2(z as f32 * zw, 0.0), vec2(zw - 2.0, 18.0));
        let g = (z as f32 / 10.0 * 255.0) as u8;
        let resp = ui.interact(r, ui.scope_id().with(("zone", z)), Sense::click());
        let p = ui.painter();
        p.rect_filled(r, 2.0, Color32::from_gray(g));
        let pinned = st.zone_pinned == Some(z);
        if resp.hovered() || pinned {
            p.rect_stroke(
                r,
                2.0,
                Stroke::new(2.0, Color32::from_rgb(250, 210, 40)),
                egui::StrokeKind::Inside,
            );
        }
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            roman(z),
            FontId::proportional(10.0),
            if g > 128 {
                Color32::BLACK
            } else {
                Color32::WHITE
            },
        );
        if resp.hovered() {
            st.zone_hover = Some(z);
        }
        if resp.clicked() {
            st.zone_pinned = if pinned { None } else { Some(z) };
        }
        resp.on_hover_text(crate::i18n::trf("panel.zone", &[&z]));
    }
    // Histogram with clipping indicators.
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 90.0), Sense::click());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    if let Some(h) = hist {
        let area = rect.shrink2(vec2(2.0, 4.0));
        match st.hist_channel {
            HistChannel::Rgb => {
                paint_histogram(
                    &p,
                    area,
                    &h.r,
                    Color32::from_rgba_unmultiplied(230, 60, 60, 110),
                );
                paint_histogram(
                    &p,
                    area,
                    &h.g,
                    Color32::from_rgba_unmultiplied(60, 200, 60, 110),
                );
                paint_histogram(
                    &p,
                    area,
                    &h.b,
                    Color32::from_rgba_unmultiplied(70, 110, 240, 110),
                );
            }
            HistChannel::R => paint_histogram(&p, area, &h.r, Color32::from_rgb(220, 70, 70)),
            HistChannel::G => paint_histogram(&p, area, &h.g, Color32::from_rgb(70, 190, 70)),
            HistChannel::B => paint_histogram(&p, area, &h.b, Color32::from_rgb(80, 120, 235)),
            HistChannel::L => paint_histogram(&p, area, &h.l, Color32::from_gray(200)),
        }
    }
    let tri = |left: bool, on: bool| {
        let x = if left {
            rect.left() + 4.0
        } else {
            rect.right() - 4.0
        };
        let d = if left { 10.0 } else { -10.0 };
        let pts = vec![
            pos2(x, rect.top() + 4.0),
            pos2(x + d, rect.top() + 4.0),
            pos2(x, rect.top() + 14.0),
        ];
        let c = match (left, on) {
            (true, true) => Color32::from_rgb(60, 120, 255),
            (false, true) => Color32::from_rgb(255, 60, 60),
            _ => Color32::from_gray(110),
        };
        egui::Shape::convex_polygon(pts, c, Stroke::NONE)
    };
    p.add(tri(true, st.clip_shadows));
    p.add(tri(false, st.clip_highlights));
    if resp.clicked() {
        let pos = resp.interact_pointer_pos().unwrap_or(rect.center());
        if pos.x < rect.left() + 22.0 && pos.y < rect.top() + 20.0 {
            st.clip_shadows = !st.clip_shadows;
        } else if pos.x > rect.right() - 22.0 && pos.y < rect.top() + 20.0 {
            st.clip_highlights = !st.clip_highlights;
        } else {
            let both = !(st.clip_shadows && st.clip_highlights);
            st.clip_shadows = both;
            st.clip_highlights = both;
        }
    }
    resp.on_hover_text(tr("panel.clipping_hint"));
}

fn roman(z: u8) -> &'static str {
    [
        "0", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X",
    ][z as usize]
}

/// Dropdown whose entries preview on hover. `items` = (id, label). Returns the chosen id.
fn look_combo(
    ui: &mut Ui,
    id: &str,
    current: &str,
    items: impl Iterator<Item = (String, String)> + Clone,
    hover: &mut Option<String>,
) -> Option<String> {
    let mut chosen = None;
    let cur_label = items
        .clone()
        .find(|(i, _)| i == current)
        .map(|(_, l)| l)
        .unwrap_or_else(|| tr("panel.custom").to_string());
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width() - 8.0)
        .selected_text(cur_label)
        .show_ui(ui, |ui| {
            for (i, label) in items {
                let r = ui.selectable_label(i == current, label);
                if r.hovered() {
                    *hover = Some(i.clone());
                }
                if r.clicked() {
                    chosen = Some(i);
                }
            }
        });
    chosen
}

const SENS_COLORS: [Color32; 6] = [
    Color32::from_rgb(220, 50, 50),
    Color32::from_rgb(230, 210, 40),
    Color32::from_rgb(60, 180, 70),
    Color32::from_rgb(50, 200, 210),
    Color32::from_rgb(60, 100, 230),
    Color32::from_rgb(150, 70, 220),
];

/// Film Types section (always present).
pub fn film_types(ui: &mut Ui, s: &mut Settings, hist: Option<&Histogram>, out: &mut PanelOut) {
    let base = s.clone();
    let mut enabled = s.film.enabled;
    let sec = Section {
        id: "film",
        title: tr("section.film"),
        eye: None,
        closable: false,
    }
    .show(ui, &mut enabled, |ui| {
        let mut e = Edit::default();
        let f = &mut s.film;
        let mut hover = None;
        if let Some(id) = look_combo(
            ui,
            "film_combo",
            &f.film_id,
            FILMS.iter().map(|f| (f.id.to_string(), f.name.to_string())),
            &mut hover,
        ) {
            f.select_id(&id);
            e.changed = true;
            e.committed = true;
        }
        if let Some(id) = hover {
            let mut h = base.clone();
            h.film.select_id(&id);
            out.hover = Some(h);
        }
        e |= group(ui, "sens", tr("group.sensitivity"), |ui| {
            let mut e = Edit::default();
            let mut a = f.sensitivity.to_array();
            let names = [
                "sens.red",
                "sens.yellow",
                "sens.green",
                "sens.cyan",
                "sens.blue",
                "sens.violet",
            ];
            for i in 0..6 {
                e |= Slider::pct(tr(names[i]), SENSITIVITY_RANGE)
                    .swatch(SENS_COLORS[i])
                    .show(ui, &mut a[i]);
            }
            f.sensitivity = Sensitivity::from_array(a);
            e
        });
        e |= group(ui, "levels", tr("group.levels_curves"), |ui| {
            let mut e = Edit::default();
            e |= Slider::pct(tr("levels.shadows"), LEVELS_SHADOWS_RANGE)
                .show(ui, &mut f.levels.shadows);
            e |= Slider::pct(tr("levels.midtones"), LEVELS_MIDTONES_RANGE)
                .show(ui, &mut f.levels.midtones);
            e |= Slider::pct(tr("levels.highlights"), LEVELS_HIGHLIGHTS_RANGE)
                .show(ui, &mut f.levels.highlights);
            ui.horizontal(|ui| {
                for (c, name) in [
                    (CurveChannel::Rgb, "RGB"),
                    (CurveChannel::Red, "R"),
                    (CurveChannel::Green, "G"),
                    (CurveChannel::Blue, "B"),
                ] {
                    ui.selectable_value(&mut f.curves.channel, c, name);
                }
                if ui
                    .small_button("⟲")
                    .on_hover_text(tr("curve.reset"))
                    .clicked()
                {
                    let c = match f.curves.channel {
                        CurveChannel::Rgb => &mut f.curves.rgb,
                        CurveChannel::Red => &mut f.curves.red,
                        CurveChannel::Green => &mut f.curves.green,
                        CurveChannel::Blue => &mut f.curves.blue,
                    };
                    *c = identity_curve();
                    e.changed = true;
                    e.committed = true;
                }
            });
            let (points, color, h) = match f.curves.channel {
                CurveChannel::Rgb => (
                    &mut f.curves.rgb,
                    Color32::from_gray(230),
                    hist.map(|h| &h.l[..]),
                ),
                CurveChannel::Red => (
                    &mut f.curves.red,
                    Color32::from_rgb(230, 80, 80),
                    hist.map(|h| &h.r[..]),
                ),
                CurveChannel::Green => (
                    &mut f.curves.green,
                    Color32::from_rgb(80, 200, 80),
                    hist.map(|h| &h.g[..]),
                ),
                CurveChannel::Blue => (
                    &mut f.curves.blue,
                    Color32::from_rgb(90, 130, 240),
                    hist.map(|h| &h.b[..]),
                ),
            };
            e |= curve_editor(ui, "film_curve", points, h, color);
            e
        });
        e |= group(ui, "grain", tr("group.original_grain"), |ui| {
            let mut e = Edit::default();
            e |= Slider::pct(tr("grain.per_pixel"), GRAIN_PER_PIXEL_RANGE)
                .unit("")
                .show(ui, &mut f.grain_per_pixel);
            e |= Slider::pct(tr("grain.hardness"), GRAIN_HARDNESS_RANGE).show(ui, &mut f.hardness);
            e
        });
        e
    });
    if enabled != s.film.enabled {
        s.film.enabled = enabled;
    }
    out.edit |= sec.edit;
    if sec.reset {
        let keep = s.film.enabled;
        s.film = FilmTypes {
            enabled: keep,
            ..Default::default()
        };
        out.edit.changed = true;
        out.edit.committed = true;
    }
}

/// Generic helper: shows one closable filter section when present.
#[allow(clippy::too_many_arguments)] // one closure per section part keeps the call sites short
fn filter_section<T>(
    ui: &mut Ui,
    id: &str,
    title: &str,
    present: impl Fn(&T) -> bool,
    sec: &mut T,
    flags: impl Fn(&mut T) -> (&mut bool, Option<&mut bool>),
    out: &mut PanelOut,
    body: impl FnOnce(&mut Ui, &mut T, &mut PanelOut) -> Edit,
) -> bool
where
    T: SectionFlags,
{
    if !present(sec) {
        return false;
    }
    let mut enabled = *flags(sec).0;
    let mut hide = flags(sec).1.map(|h| *h);
    let mut inner_out = PanelOut::default();
    let res = Section {
        id,
        title,
        eye: hide.as_mut(),
        closable: true,
    }
    .show(ui, &mut enabled, |ui| body(ui, sec, &mut inner_out));
    out.hover = out.hover.take().or(inner_out.hover);
    out.actions.extend(inner_out.actions);
    out.edit |= inner_out.edit;
    {
        let (en, h) = flags(sec);
        *en = enabled;
        if let (Some(h), Some(v)) = (h, hide) {
            *h = v;
        }
    }
    out.edit |= res.edit;
    if res.reset {
        sec.reset_keep_open();
        out.edit.changed = true;
        out.edit.committed = true;
    }
    if res.close {
        *sec = T::default();
        out.edit.changed = true;
        out.edit.committed = true;
    }
    res.reset
}

/// Reset behaviour shared by all filter sections.
pub trait SectionFlags: Default {
    fn reset_keep_open(&mut self);
}

macro_rules! section_flags {
    ($($t:ty),*) => {$(
        impl SectionFlags for $t {
            fn reset_keep_open(&mut self) {
                let enabled = self.enabled;
                *self = Self { present: true, enabled, ..Default::default() };
            }
        }
    )*};
}
section_flags!(
    ColorFilter,
    BasicAdjustments,
    SelectiveTones,
    DodgeBurn,
    LightShaping,
    Haze,
    FilmGrain,
    Toning,
    Vignette,
    BurnEdges,
    Borders
);

/// All added filter sections in pipeline order.
pub fn filters(ui: &mut Ui, s: &mut Settings, input: &PanelIn, out: &mut PanelOut) {
    let base = s.clone();

    filter_section(
        ui,
        "cf",
        tr("filter.color_filter"),
        |c: &ColorFilter| c.present,
        &mut s.color_filter,
        |c| (&mut c.enabled, None),
        out,
        |ui, c, _| {
            let mut e = Edit::default();
            ui.horizontal_wrapped(|ui| {
                for p in ColorFilterPreset::ALL {
                    let sel = c.preset == p;
                    let label = egui::RichText::new(format!(
                        "● {}",
                        tr(&format!("cf.{}", p.name().to_lowercase()))
                    ))
                    .color(if p == ColorFilterPreset::Neutral {
                        Color32::GRAY
                    } else {
                        crate::widgets::hue_color(p.hue().unwrap_or(0.0))
                    });
                    if ui.selectable_label(sel, label).clicked() {
                        c.set_preset(p);
                        e.changed = true;
                        e.committed = true;
                    }
                }
            });
            e |= Slider::pct(tr("cf.hue"), COLOR_FILTER_HUE_RANGE)
                .hue()
                .show(ui, &mut c.hue);
            e |= Slider::pct(tr("cf.strength"), COLOR_FILTER_STRENGTH_RANGE)
                .show(ui, &mut c.strength);
            e
        },
    );

    // Resetting Basic Adjustments or Selective Tones deletes the local adjustments too; Alt+click on
    // the reset arrow keeps them (§7.7).
    let alt = ui.input(|i| i.modifiers.alt);
    let reset_basic = filter_section(
        ui,
        "basic",
        tr("filter.basic"),
        |b: &BasicAdjustments| b.present,
        &mut s.basic,
        |b| (&mut b.enabled, Some(&mut b.hide_global)),
        out,
        |ui, b, _| {
            let mut e = Edit::default();
            e |= group(ui, "g_bright", tr("group.brightness"), |ui| {
                let mut e = Edit::default();
                e |= Slider::pct(tr("basic.brightness"), BRIGHTNESS_RANGE)
                    .show(ui, &mut b.brightness);
                e |= Slider::pct(tr("basic.highlights"), TONE_RANGE).show(ui, &mut b.highlights);
                e |= Slider::pct(tr("basic.midtones"), TONE_RANGE).show(ui, &mut b.midtones);
                e |= Slider::pct(tr("basic.shadows"), TONE_RANGE).show(ui, &mut b.shadows);
                e |= Slider::pct(tr("basic.dynamic_brightness"), TONE_RANGE)
                    .show(ui, &mut b.dynamic_brightness);
                e
            });
            e |= group(ui, "g_contrast", tr("group.contrast"), |ui| {
                let mut e = Edit::default();
                e |= Slider::pct(tr("basic.contrast"), CONTRAST_RANGE).show(ui, &mut b.contrast);
                e |= Slider::pct(tr("basic.amplify_whites"), AMPLIFY_RANGE)
                    .show(ui, &mut b.amplify_whites);
                e |= Slider::pct(tr("basic.amplify_blacks"), AMPLIFY_RANGE)
                    .show(ui, &mut b.amplify_blacks);
                e |= Slider::pct(tr("basic.soft_contrast"), TONE_RANGE)
                    .show(ui, &mut b.soft_contrast);
                e
            });
            e |= group(ui, "g_structure", tr("group.structure"), |ui| {
                let mut e = Edit::default();
                e |= Slider::pct(tr("basic.structure"), TONE_RANGE).show(ui, &mut b.structure);
                e |= Slider::pct(tr("basic.highlights"), TONE_RANGE)
                    .show(ui, &mut b.structure_highlights);
                e |= Slider::pct(tr("basic.midtones"), TONE_RANGE)
                    .show(ui, &mut b.structure_midtones);
                e |=
                    Slider::pct(tr("basic.shadows"), TONE_RANGE).show(ui, &mut b.structure_shadows);
                e |= Slider::pct(tr("basic.fine_structure"), TONE_RANGE)
                    .show(ui, &mut b.fine_structure);
                e
            });
            e |= group(ui, "g_protect", tr("group.protection"), |ui| {
                let mut e = Edit::default();
                e |= Slider::pct(tr("basic.shadows"), PROTECT_RANGE)
                    .show(ui, &mut b.protect_shadows);
                e |= Slider::pct(tr("basic.highlights"), PROTECT_RANGE)
                    .show(ui, &mut b.protect_highlights);
                e
            });
            e
        },
    );

    let reset_st = filter_section(
        ui,
        "st",
        tr("filter.selective_tones"),
        |t: &SelectiveTones| t.present,
        &mut s.selective_tones,
        |t| (&mut t.enabled, Some(&mut t.hide_global)),
        out,
        |ui, t, _| {
            let mut e = Edit::default();
            e |= Slider::pct(tr("basic.highlights"), TONE_RANGE).show(ui, &mut t.highlights);
            e |= Slider::pct(tr("basic.midtones"), TONE_RANGE).show(ui, &mut t.midtones);
            e |= Slider::pct(tr("basic.shadows"), TONE_RANGE).show(ui, &mut t.shadows);
            e |= Slider::pct(tr("st.blacks"), TONE_RANGE).show(ui, &mut t.blacks);
            e
        },
    );
    if (reset_basic || reset_st) && !alt {
        s.local.list.clear();
    }

    filter_section(
        ui,
        "db",
        tr("filter.dodge_burn"),
        |d: &DodgeBurn| d.present,
        &mut s.dodge_burn,
        |d| (&mut d.enabled, None),
        out,
        |ui, d, _| {
            let mut e = Edit::default();
            e |= Slider::pct(tr("db.strength"), OVERALL_STRENGTH_RANGE).show(ui, &mut d.strength);
            e |= Slider::pct(tr("db.burn"), DODGE_BURN_STRENGTH_RANGE).show(ui, &mut d.burn);
            e |= Slider::pct(tr("db.dodge"), DODGE_BURN_STRENGTH_RANGE).show(ui, &mut d.dodge);
            e |= Slider::pct(tr("db.size"), DODGE_BURN_SIZE_RANGE).show(ui, &mut d.size);
            e |= Slider::pct(tr("db.threshold"), DODGE_BURN_THRESHOLD_RANGE)
                .show(ui, &mut d.threshold);
            e
        },
    );

    filter_section(
        ui,
        "ls",
        tr("filter.light_shaping"),
        |l: &LightShaping| l.present,
        &mut s.light_shaping,
        |l| (&mut l.enabled, None),
        out,
        |ui, l, _| {
            let mut e = Edit::default();
            e |= Slider::pct(tr("ls.strength"), OVERALL_STRENGTH_RANGE).show(ui, &mut l.strength);
            e |= Slider::pct(tr("ls.brighten"), LIGHT_SHAPING_STRENGTH_RANGE)
                .show(ui, &mut l.brighten);
            e |= Slider::pct(tr("ls.darken"), LIGHT_SHAPING_STRENGTH_RANGE).show(ui, &mut l.darken);
            e |= Slider::pct(tr("ls.size"), LIGHT_SHAPING_SIZE_RANGE).show(ui, &mut l.size);
            e |= Slider::pct(tr("ls.follow_edges"), LIGHT_SHAPING_EDGES_RANGE)
                .show(ui, &mut l.follow_edges);
            e |= Slider::pct(tr("ls.protect"), LIGHT_SHAPING_PROTECT_RANGE)
                .show(ui, &mut l.protect_highlights);
            e
        },
    );

    filter_section(
        ui,
        "haze",
        tr("filter.haze"),
        |h: &Haze| h.present,
        &mut s.haze,
        |h| (&mut h.enabled, None),
        out,
        |ui, h, _| Slider::pct(tr("haze.intensity"), HAZE_RANGE).show(ui, &mut h.intensity),
    );

    filter_section(
        ui,
        "fg",
        tr("filter.film_grain"),
        |g: &FilmGrain| g.present,
        &mut s.film_grain,
        |g| (&mut g.enabled, None),
        out,
        |ui, g, o| {
            let mut e = Edit::default();
            let mut hover = None;
            let items = std::iter::once((OFF.to_string(), tr("look.off").to_string())).chain(
                FILM_GRAIN_PROFILES
                    .iter()
                    .map(|p| (p.id.to_string(), p.name.to_string())),
            );
            if let Some(id) = look_combo(ui, "fg_combo", &g.profile_id, items, &mut hover) {
                g.profile_id = id;
                e.changed = true;
                e.committed = true;
            }
            if let Some(id) = hover {
                let mut h = base.clone();
                h.film_grain.profile_id = id;
                o.hover = Some(h);
            }
            e |= Slider::pct(tr("fg.intensity"), FILM_GRAIN_INTENSITY_RANGE)
                .show(ui, &mut g.intensity);
            e |= Slider::pct(tr("fg.size"), FILM_GRAIN_SIZE_RANGE)
                .unit("×")
                .decimals(2, 0.05)
                .show(ui, &mut g.size);
            e
        },
    );

    filter_section(
        ui,
        "toning",
        tr("filter.toning"),
        |t: &Toning| t.present,
        &mut s.toning,
        |t| (&mut t.enabled, None),
        out,
        |ui, t, o| {
            let mut e = Edit::default();
            let mut hover = None;
            if let Some(id) = look_combo(
                ui,
                "toning_combo",
                &t.toning_id,
                TONINGS
                    .iter()
                    .map(|p| (p.id.to_string(), p.name.to_string())),
                &mut hover,
            ) {
                if let Some(p) = TONINGS.iter().find(|p| p.id == id) {
                    p.apply_to(t);
                    if t.strength == 0.0 {
                        t.strength = 100.0;
                    }
                    e.changed = true;
                    e.committed = true;
                }
            }
            if let Some(id) = hover {
                let mut h = base.clone();
                if let Some(p) = TONINGS.iter().find(|p| p.id == id) {
                    p.apply_to(&mut h.toning);
                    h.toning.present = true;
                    if h.toning.strength == 0.0 {
                        h.toning.strength = 100.0;
                    }
                }
                o.hover = Some(h);
            }
            e |=
                Slider::pct(tr("toning.strength"), TONING_STRENGTH_RANGE).show(ui, &mut t.strength);
            e |= Slider::pct(tr("toning.silver_hue"), SILVER_HUE_RANGE)
                .hue()
                .show(ui, &mut t.silver_hue);
            e |= Slider::pct(tr("toning.silver_toning"), TONING_AMOUNT_RANGE)
                .show(ui, &mut t.silver_toning);
            e |= Slider::pct(tr("toning.balance"), TONING_BALANCE_RANGE).show(ui, &mut t.balance);
            e |= Slider::pct(tr("toning.paper_hue"), PAPER_HUE_RANGE)
                .hue()
                .show(ui, &mut t.paper_hue);
            e |= Slider::pct(tr("toning.paper_toning"), TONING_AMOUNT_RANGE)
                .show(ui, &mut t.paper_toning);
            e
        },
    );

    let placing = input.placing_center;
    filter_section(
        ui,
        "vig",
        tr("filter.vignette"),
        |v: &Vignette| v.present,
        &mut s.vignette,
        |v| (&mut v.enabled, None),
        out,
        |ui, v, o| {
            let mut e = Edit::default();
            let mut hover = None;
            if let Some(id) = look_combo(
                ui,
                "vig_combo",
                &v.vignette_id,
                VIGNETTES
                    .iter()
                    .map(|p| (p.id.to_string(), p.name.to_string())),
                &mut hover,
            ) {
                if let Some(p) = VIGNETTES.iter().find(|p| p.id == id) {
                    p.apply_to(v);
                    e.changed = true;
                    e.committed = true;
                }
            }
            if let Some(id) = hover {
                let mut h = base.clone();
                if let Some(p) = VIGNETTES.iter().find(|p| p.id == id) {
                    p.apply_to(&mut h.vignette);
                    h.vignette.present = true;
                }
                o.hover = Some(h);
            }
            e |= Slider::pct(tr("vig.amount"), VIGNETTE_AMOUNT_RANGE).show(ui, &mut v.amount);
            e |= Slider::pct(tr("vig.shape"), VIGNETTE_SHAPE_RANGE).show(ui, &mut v.shape);
            e |= Slider::pct(tr("vig.size"), VIGNETTE_SIZE_RANGE).show(ui, &mut v.size);
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(placing, tr("vig.place_center"))
                    .on_hover_text(tr("vig.place_center_hint"))
                    .clicked()
                {
                    o.actions.push(Action::PlaceCenter);
                }
                ui.weak(format!(
                    "{:.0} % · {:.0} %",
                    v.center[0] * 100.0,
                    v.center[1] * 100.0
                ));
                if ui
                    .small_button("⟲")
                    .on_hover_text(tr("vig.center_reset"))
                    .clicked()
                {
                    v.center = [VIGNETTE_CENTER_RANGE.default; 2];
                    e.changed = true;
                    e.committed = true;
                }
            });
            e
        },
    );

    filter_section(
        ui,
        "burn",
        tr("filter.burn_edges"),
        |b: &BurnEdges| b.present,
        &mut s.burn_edges,
        |b| (&mut b.enabled, None),
        out,
        |ui, b, o| {
            let mut e = Edit::default();
            let mut hover = None;
            if let Some(id) = look_combo(
                ui,
                "burn_combo",
                &b.burn_id,
                BURNS.iter().map(|p| (p.id.to_string(), p.name.to_string())),
                &mut hover,
            ) {
                if let Some(p) = BURNS.iter().find(|p| p.id == id) {
                    p.apply_to(b);
                    e.changed = true;
                    e.committed = true;
                }
            }
            if let Some(id) = hover {
                let mut h = base.clone();
                if let Some(p) = BURNS.iter().find(|p| p.id == id) {
                    p.apply_to(&mut h.burn_edges);
                    h.burn_edges.present = true;
                }
                o.hover = Some(h);
            }
            edge_selector(ui, &mut b.selected_edge, &b.edges);
            let i = b.selected_edge as usize;
            let edge = &mut b.edges[i];
            e |= Slider::pct(tr("burn.strength"), BURN_STRENGTH_RANGE).show(ui, &mut edge.strength);
            e |= Slider::pct(tr("burn.size"), BURN_SIZE_RANGE).show(ui, &mut edge.size);
            e |= Slider::pct(tr("burn.transition"), BURN_TRANSITION_RANGE)
                .show(ui, &mut edge.transition);
            e
        },
    );

    filter_section(
        ui,
        "borders",
        tr("filter.borders"),
        |b: &Borders| b.present,
        &mut s.borders,
        |b| (&mut b.enabled, None),
        out,
        |ui, b, o| {
            let mut e = Edit::default();
            let mut hover = None;
            let items = std::iter::once((OFF.to_string(), tr("look.off").to_string())).chain(
                (1..=BORDER_TYPE_TABLE.len()).map(|n| {
                    let id = format!("type_{n}");
                    let name = border_name(&id).unwrap_or_default();
                    (id, name)
                }),
            );
            if let Some(id) = look_combo(ui, "border_combo", &b.border_id, items, &mut hover) {
                b.border_id = id;
                e.changed = true;
                e.committed = true;
            }
            if let Some(id) = hover {
                let mut h = base.clone();
                h.borders.border_id = id;
                h.borders.present = true;
                o.hover = Some(h);
            }
            e |= Slider::pct(tr("border.size"), BORDER_SIZE_RANGE).show(ui, &mut b.size);
            e |= Slider::pct(tr("border.spread"), BORDER_SPREAD_RANGE).show(ui, &mut b.spread);
            e |= Slider::pct(tr("border.style"), BORDER_STYLE_RANGE).show(ui, &mut b.style);
            ui.horizontal(|ui| {
                if ui
                    .button(tr("border.vary"))
                    .on_hover_text(tr("border.vary_hint"))
                    .clicked()
                {
                    b.seed = rand_seed();
                    e.changed = true;
                    e.committed = true;
                }
                let r = ui.add(egui::DragValue::new(&mut b.seed).speed(1.0));
                if r.changed() {
                    e.changed = true;
                }
                if r.drag_stopped() || r.lost_focus() {
                    e.committed = true;
                }
            });
            e
        },
    );

    add_filter_menu(ui, s, out);
}

/// "+ Add filter" under the filters: brings back a filter removed with its ✕ (the same list as Filters
/// in the left panel). Shown only while at least one filter is missing.
fn add_filter_menu(ui: &mut Ui, s: &mut Settings, out: &mut PanelOut) {
    let missing: Vec<crate::left::FilterEntry> = crate::left::FILTERS
        .iter()
        .copied()
        .filter(|(_, present, _)| !present(s))
        .collect();
    if missing.is_empty() {
        return;
    }
    ui.menu_button(format!("+ {}", tr("panel.add_filter")), |ui| {
        for (key, _, add) in missing {
            if ui.button(tr(key)).clicked() {
                add(s);
                out.edit.changed = true;
                out.edit.committed = true;
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(tr("panel.add_filter_hint"));
}
/// Four buttons around a square choose the edge the sliders edit.
fn edge_selector(ui: &mut Ui, sel: &mut EdgeSide, edges: &[BurnEdge; 4]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
    let sq = Rect::from_center_size(rect.center(), vec2(60.0, 40.0));
    let p = ui.painter();
    p.rect_stroke(
        sq,
        2.0,
        Stroke::new(1.0, ui.visuals().weak_text_color()),
        egui::StrokeKind::Inside,
    );
    let buttons = [
        (
            EdgeSide::Top,
            Rect::from_center_size(sq.center_top() - vec2(0.0, 10.0), vec2(40.0, 16.0)),
            "▲",
        ),
        (
            EdgeSide::Right,
            Rect::from_center_size(sq.right_center() + vec2(16.0, 0.0), vec2(22.0, 30.0)),
            "▶",
        ),
        (
            EdgeSide::Bottom,
            Rect::from_center_size(sq.center_bottom() + vec2(0.0, 10.0), vec2(40.0, 16.0)),
            "▼",
        ),
        (
            EdgeSide::Left,
            Rect::from_center_size(sq.left_center() - vec2(16.0, 0.0), vec2(22.0, 30.0)),
            "◀",
        ),
    ];
    for (i, (side, r, icon)) in buttons.into_iter().enumerate() {
        let resp = ui.interact(r, ui.scope_id().with(("edge", i)), Sense::click());
        let active = *sel == side;
        let used = edges[i].strength > 0.0;
        let fill = if active {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().widgets.inactive.bg_fill
        };
        p.rect_filled(r, 3.0, fill);
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(11.0),
            if used {
                Color32::from_rgb(250, 210, 40)
            } else {
                ui.visuals().text_color()
            },
        );
        if resp.clicked() {
            *sel = side;
        }
    }
}

fn rand_seed() -> u32 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    (t as u32) ^ ((t >> 32) as u32).wrapping_mul(0x9E37_79B9)
}
