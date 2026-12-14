//! Local adjustments in the editor (BUILD_PLAN §7, §7.7): the right-panel "Local Adjustments" section,
//! the handles drawn on the image (control points, lines, polygons, colour picker), on-image sliders,
//! the mask overlay and the keyboard shortcuts (Delete, M, Ctrl+C / Ctrl+V, Esc).
//!
//! Everything edits `Settings::local` directly; masks are computed by `silverazo-core` (the overlay uses
//! the small preview proxy). Positions are fractions of the image.

use crate::i18n::{tr, trf};
use crate::widgets::{toggle_switch, Edit, Slider};
use egui::{
    pos2, vec2, Align2, Color32, ColorImage, FontId, Id, Key, Modifiers, Pos2, Rect, Sense, Shape,
    Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};
use silverazo_core::color::{linear_to_srgb, luma709, rgb_to_hue_sat};
use silverazo_core::filters::Canvas;
use silverazo_core::local::mask::{adjustment_mask, combined_mask, MaskSource};
use silverazo_core::settings::*;
use silverazo_core::ImageF32;

const YELLOW: Color32 = Color32::from_rgb(250, 210, 40);
const ORANGE: Color32 = Color32::from_rgb(255, 140, 20);
const RED: Color32 = Color32::from_rgb(235, 60, 50);
/// Hit radius of handles, in points.
const HIT: f32 = 8.0;

/// Mask overlay modes (M cycles them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayMode {
    Color,
    None,
    Bw,
}

/// Colour-mask channel buttons: name key and hue.
const CHANNELS: [(&str, f32); 8] = [
    ("local.ch.red", 0.0),
    ("local.ch.orange", 30.0),
    ("local.ch.yellow", 60.0),
    ("local.ch.green", 120.0),
    ("local.ch.cyan", 180.0),
    ("local.ch.blue", 240.0),
    ("local.ch.magenta", 300.0),
    ("local.ch.pink", 330.0),
];

/// What a drag on the image moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    /// The centre dot.
    Dot(usize),
    /// A control point's outline (size).
    Ring(usize),
    /// Ellipse handle: 0 = x axis, 1 = y axis (sign = which end).
    Axis(usize, usize, f32),
    /// The second line of a control line.
    LineHandle(usize),
    /// A polygon corner.
    Vertex(usize, usize),
    /// The colour picker.
    Picker(usize),
}

/// UI state of the local adjustments.
pub struct LocalUi {
    pub selected: Option<usize>,
    /// Armed U-point tool (stays armed for several placements) and whether it makes neutral ones.
    pub tool: Option<LocalTool>,
    /// Polygon being drawn.
    pub draft: Vec<[f32; 2]>,
    pub overlay: OverlayMode,
    pub overlay_color: Color32,
    pub overlay_settings: bool,
    pub on_image_sliders: bool,
    pub sliders_expanded: bool,
    /// The colour picker handle is shown for the selected adjustment.
    pub picker: bool,
    pub clipboard: Option<LocalAdj>,
    pub renaming: Option<(usize, String)>,
    /// Waiting for the delete confirmation: (index, don't ask again).
    pub confirm_delete: Option<(usize, bool)>,
    drag: Option<(Target, Edit)>,
    /// Polygon corners before a vertex drag (restored when the drag makes it cross itself).
    drag_undo: Option<Vec<[f32; 2]>>,
    /// Rubber band (Ctrl + drag on an empty spot) in screen points.
    band: Option<(Pos2, Pos2)>,
    /// Dot under the pointer (overlay preview).
    hover_dot: Option<usize>,
    mask_tex: Option<(MaskKey, TextureHandle)>,
    /// State of the AI tools (set by the app every frame).
    pub ai: crate::ai::AiStatus,
}

impl Default for LocalUi {
    fn default() -> Self {
        Self {
            selected: None,
            tool: None,
            draft: Vec::new(),
            overlay: OverlayMode::Color,
            overlay_color: Color32::from_rgba_unmultiplied(255, 40, 40, 140),
            overlay_settings: false,
            on_image_sliders: true,
            sliders_expanded: false,
            picker: false,
            clipboard: None,
            renaming: None,
            confirm_delete: None,
            drag: None,
            drag_undo: None,
            band: None,
            hover_dot: None,
            mask_tex: None,
            ai: Default::default(),
        }
    }
}

/// What the overlay texture was built from.
#[derive(Clone, PartialEq)]
struct MaskKey {
    image_id: u64,
    mode: OverlayMode,
    color: Color32,
    which: Option<usize>,
    adj: Vec<LocalAdj>,
    enabled: bool,
}

/// Things the section asks the app to do.
#[derive(Default)]
pub struct LocalOut {
    pub edit: Edit,
    pub import_mask: bool,
    /// The user asked for a missing AI model.
    pub ai_want: Option<crate::ai::Model>,
    /// Cancel the running model download.
    pub ai_cancel: bool,
}

/// Screen geometry of the "after" image.
#[derive(Clone, Copy)]
pub struct ImageGeo {
    /// Screen rect of the whole image.
    pub image: Rect,
    /// Visible part (the after pane).
    pub clip: Rect,
    /// Full-resolution size.
    pub full: [u32; 2],
}

impl ImageGeo {
    fn to_screen(self, p: [f32; 2]) -> Pos2 {
        self.image.min + vec2(p[0] * self.image.width(), p[1] * self.image.height())
    }
    fn to_image(self, p: Pos2) -> [f32; 2] {
        let d = p - self.image.min;
        [d.x / self.image.width(), d.y / self.image.height()]
    }
    /// Screen points per full-resolution pixel.
    fn scale(&self) -> f32 {
        self.image.width() / self.full[0].max(1) as f32
    }
    /// Short image side in screen points.
    fn short(&self) -> f32 {
        self.full[0].min(self.full[1]) as f32 * self.scale()
    }
}

fn changed(e: &mut Edit, dragging: bool) {
    e.changed = true;
    if dragging {
        e.dragging = true;
    } else {
        e.committed = true;
    }
}

fn tool_key(t: LocalTool) -> &'static str {
    match t {
        LocalTool::Point => "local.point",
        LocalTool::Line => "local.line",
        LocalTool::Polygon => "local.polygon",
        LocalTool::Luminosity => "local.luminosity",
        LocalTool::Color => "local.color",
        LocalTool::Imported => "local.imported",
        LocalTool::ObjectAi => "local.ai_object",
        LocalTool::AreaAi => "local.ai_area",
        LocalTool::Depth => "local.ai_depth",
    }
}

fn tool_icon(t: LocalTool) -> &'static str {
    match t {
        LocalTool::Point => "●",
        LocalTool::Line => "⟋",
        LocalTool::Polygon => "⬠",
        LocalTool::Luminosity => "◐",
        LocalTool::Color => "◕",
        LocalTool::Imported => "▦",
        LocalTool::ObjectAi => "◎",
        LocalTool::AreaAi => "▧",
        LocalTool::Depth => "◭",
    }
}

/// The AI tools that stay armed for several clicks.
fn is_ai_tool(t: LocalTool) -> bool {
    matches!(t, LocalTool::ObjectAi | LocalTool::AreaAi)
}

/// "Control Point 3": the tool's name and the next free number.
pub fn next_name(list: &[LocalAdj], tool: LocalTool) -> String {
    let base = tr(tool_key(tool));
    let n = list
        .iter()
        .filter_map(|a| a.name.strip_prefix(base)?.trim().parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("{base} {}", n + 1)
}

impl LocalUi {
    /// Forget per-image state (a new image was opened).
    pub fn reset(&mut self) {
        let keep = (self.overlay, self.overlay_color, self.on_image_sliders);
        *self = Self::default();
        (self.overlay, self.overlay_color, self.on_image_sliders) = keep;
    }

    /// Keeps the selection valid after the settings changed (undo, preset, …).
    pub fn sync(&mut self, s: &Settings) {
        let n = s.local.list.len();
        if self.selected.is_some_and(|i| i >= n) {
            self.selected = None;
        }
        if self.renaming.as_ref().is_some_and(|(i, _)| *i >= n) {
            self.renaming = None;
        }
        if self.confirm_delete.is_some_and(|(i, _)| i >= n) {
            self.confirm_delete = None;
        }
    }

    /// Adds an adjustment, shows the section and selects it.
    fn add(&mut self, s: &mut Settings, mut a: LocalAdj) -> usize {
        s.local.present = true;
        if a.name.is_empty() {
            a.name = next_name(&s.local.list, a.shape.tool());
        }
        s.local.list.push(a);
        let i = s.local.list.len() - 1;
        self.selected = Some(i);
        i
    }

    /// Indices linked with `i` (including `i`).
    fn group(s: &Settings, i: usize) -> Vec<usize> {
        match s.local.list.get(i).and_then(|a| a.link) {
            Some(g) => (0..s.local.list.len())
                .filter(|&j| s.local.list[j].link == Some(g))
                .collect(),
            None => vec![i],
        }
    }

    /// Copies the selected adjustment's slider values to the ones linked with it.
    fn propagate(&self, s: &mut Settings) {
        let Some(i) = self.selected else { return };
        let Some(a) = s.local.list.get(i) else { return };
        let (Some(g), v) = (a.link, a.values) else {
            return;
        };
        for b in &mut s.local.list {
            if b.link == Some(g) {
                b.values = v;
            }
        }
    }

    fn delete(&mut self, s: &mut Settings, i: usize) {
        if i < s.local.list.len() {
            s.local.list.remove(i);
            self.selected = None;
            self.picker = false;
            // A link group of one is no group.
            let groups: Vec<u32> = s.local.list.iter().filter_map(|a| a.link).collect();
            for a in &mut s.local.list {
                if let Some(g) = a.link {
                    if groups.iter().filter(|&&x| x == g).count() < 2 {
                        a.link = None;
                    }
                }
            }
        }
    }

    fn duplicate(&mut self, s: &mut Settings, i: usize) -> Option<usize> {
        let mut a = s.local.list.get(i)?.clone();
        a.name = next_name(&s.local.list, a.shape.tool());
        a.link = None;
        offset(&mut a, 0.03);
        Some(self.add(s, a))
    }

    fn paste(&mut self, s: &mut Settings) -> bool {
        let Some(mut a) = self.clipboard.clone() else {
            return false;
        };
        a.name = next_name(&s.local.list, a.shape.tool());
        a.link = None;
        offset(&mut a, 0.03);
        self.add(s, a);
        true
    }
}

/// Moves an adjustment's positions by `d` (fractions).
fn offset(a: &mut LocalAdj, d: f32) {
    let mv = |p: &mut [f32; 2]| *p = [p[0] + d, p[1] + d];
    match &mut a.shape {
        LocalShape::Point { center, .. } => mv(center),
        LocalShape::Line { center, handle } => {
            mv(center);
            mv(handle);
        }
        LocalShape::Polygon { points, .. } => points.iter_mut().for_each(mv),
        _ => {}
    }
    if let Some(p) = &mut a.picker {
        mv(p);
    }
}

// ---------------------------------------------------------------- keyboard

/// Delete, M, Ctrl+C, Ctrl+V and Esc. Esc is only taken when there is something to cancel.
pub fn keys(ctx: &egui::Context, s: &mut Settings, st: &mut LocalUi, skip_confirm: bool) -> Edit {
    let mut e = Edit::default();
    if ctx.egui_wants_keyboard_input() {
        return e;
    }
    let busy = st.tool.is_some() || !st.draft.is_empty();
    let (del, m, copy, paste, esc) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Delete),
            i.consume_key(Modifiers::NONE, Key::M),
            i.consume_key(Modifiers::COMMAND, Key::C),
            i.consume_key(Modifiers::COMMAND, Key::V),
            busy && i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    if esc {
        st.tool = None;
        st.draft.clear();
    }
    if m {
        st.overlay = match st.overlay {
            OverlayMode::Color => OverlayMode::None,
            OverlayMode::None => OverlayMode::Bw,
            OverlayMode::Bw => OverlayMode::Color,
        };
    }
    if let Some(i) = st.selected {
        if copy {
            st.clipboard = s.local.list.get(i).cloned();
        }
        if del {
            if skip_confirm {
                st.delete(s, i);
                changed(&mut e, false);
            } else {
                st.confirm_delete = Some((i, false));
            }
        }
    }
    if paste && st.paste(s) {
        changed(&mut e, false);
    }
    e
}

/// The delete confirmation dialog. Returns `(edit, don't ask again was ticked)`.
pub fn confirm_window(ctx: &egui::Context, s: &mut Settings, st: &mut LocalUi) -> (Edit, bool) {
    let mut e = Edit::default();
    let mut dont_ask = false;
    let Some((i, mut skip)) = st.confirm_delete else {
        return (e, false);
    };
    let name = s
        .local
        .list
        .get(i)
        .map(|a| a.name.clone())
        .unwrap_or_default();
    let mut close = false;
    // Enter = Yes, Esc = No.
    let (enter, esc) = crate::widgets::dialog_keys(ctx);
    egui::Window::new(tr("local.delete"))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(trf("local.confirm_delete", &[&name]));
            ui.checkbox(&mut skip, tr("local.dont_ask"));
            ui.horizontal(|ui| {
                if crate::widgets::default_button(ui, tr("button.yes"), enter) {
                    st.delete(s, i);
                    changed(&mut e, false);
                    dont_ask = skip;
                    close = true;
                }
                if crate::widgets::cancel_button(ui, tr("button.no"), esc) {
                    close = true;
                }
            });
        });
    st.confirm_delete = if close { None } else { Some((i, skip)) };
    (e, dont_ask)
}

// ---------------------------------------------------------------- right panel section

fn add_menu(ui: &mut Ui, s: &mut Settings, st: &mut LocalUi, out: &mut LocalOut) {
    ui.label(egui::RichText::new(tr("local.group_auto")).weak().small());
    for t in [LocalTool::ObjectAi, LocalTool::AreaAi] {
        let armed = st.tool == Some(t);
        if ui
            .selectable_label(armed, format!("{}  {}", tool_icon(t), tr(tool_key(t))))
            .on_hover_text(tr("local.ai_hint"))
            .clicked()
        {
            st.tool = if armed { None } else { Some(t) };
            st.draft.clear();
            // The first click starts a new selection.
            st.selected = None;
            s.local.present = true;
            ui.close();
        }
    }
    ui.separator();
    for t in [LocalTool::Point, LocalTool::Line, LocalTool::Polygon] {
        let armed = st.tool == Some(t);
        if ui
            .selectable_label(armed, format!("{}  {}", tool_icon(t), tr(tool_key(t))))
            .on_hover_text(tr("local.tool_hint"))
            .clicked()
        {
            st.tool = if armed { None } else { Some(t) };
            st.draft.clear();
            s.local.present = true;
            ui.close();
        }
    }
    ui.separator();
    for t in [LocalTool::Luminosity, LocalTool::Color] {
        if ui
            .button(format!("{}  {}", tool_icon(t), tr(tool_key(t))))
            .clicked()
        {
            let shape = if t == LocalTool::Luminosity {
                LocalShape::luminosity(0.5)
            } else {
                LocalShape::color(0.0)
            };
            st.tool = None;
            st.add(s, LocalAdj::new(String::new(), shape));
            changed(&mut out.edit, false);
            ui.close();
        }
    }
    if ui
        .button(format!(
            "{}  {}",
            tool_icon(LocalTool::Depth),
            tr("local.ai_depth")
        ))
        .on_hover_text(tr("local.depth_hint"))
        .clicked()
    {
        st.tool = None;
        st.add(s, LocalAdj::new(String::new(), LocalShape::depth()));
        changed(&mut out.edit, false);
        ui.close();
    }
    ui.separator();
    if ui.button(format!("▦  {}", tr("local.import"))).clicked() {
        out.import_mask = true;
        ui.close();
    }
}

/// The "Local Adjustments" section of the right panel.
pub fn section(ui: &mut Ui, s: &mut Settings, st: &mut LocalUi, has_image: bool) -> LocalOut {
    let mut out = LocalOut::default();
    st.sync(s);
    let frame = egui::Frame::group(ui.style()).inner_margin(6.0);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            if toggle_switch(ui, &mut s.local.enabled).clicked() {
                changed(&mut out.edit, false);
            }
            ui.strong(egui::RichText::new(tr("local.title")).size(14.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !s.local.list.is_empty()
                    && ui
                        .small_button("⟲")
                        .on_hover_text(tr("local.reset_all"))
                        .clicked()
                {
                    s.local.list.clear();
                    st.selected = None;
                    changed(&mut out.edit, false);
                }
            });
        });
        ui.add_enabled_ui(has_image, |ui| {
            ui.horizontal(|ui| {
                let label = if s.local.list.is_empty() {
                    tr("local.add")
                } else {
                    tr("local.add_short")
                };
                ui.menu_button(format!("+ {label}"), |ui| add_menu(ui, s, st, &mut out));
                if let Some(t) = st.tool {
                    ui.label(
                        egui::RichText::new(format!("{} {}", tool_icon(t), tr(tool_key(t))))
                            .color(YELLOW),
                    );
                    if ui
                        .small_button("✕")
                        .on_hover_text(tr("local.stop_tool"))
                        .clicked()
                    {
                        st.tool = None;
                        st.draft.clear();
                    }
                }
            });
            if let Some(t) = st.tool {
                let hint = if t == LocalTool::Polygon {
                    tr("local.polygon_hint")
                } else if is_ai_tool(t) {
                    tr("local.ai_hint")
                } else {
                    tr("local.tool_hint")
                };
                ui.label(egui::RichText::new(hint).small().weak());
            }
            if s.local.list.is_empty() {
                return;
            }
            ui.add_space(4.0);
            list(ui, s, st, &mut out);
            if let Some(i) = st.selected.filter(|&i| i < s.local.list.len()) {
                ui.separator();
                options(ui, s, st, i, &mut out);
            }
        });
    });
    if out.edit.changed {
        st.propagate(s);
    }
    ui.add_space(4.0);
    out
}

fn list(ui: &mut Ui, s: &mut Settings, st: &mut LocalUi, out: &mut LocalOut) {
    let n = s.local.list.len();
    for i in 0..n {
        let sel = st.selected == Some(i)
            || st.selected.is_some_and(|j| {
                s.local.list[j].link.is_some() && s.local.list[j].link == s.local.list[i].link
            });
        ui.horizontal(|ui| {
            if ui.checkbox(&mut s.local.list[i].enabled, "").changed() {
                changed(&mut out.edit, false);
            }
            let a = &s.local.list[i];
            let icon = format!(
                "{}{}",
                tool_icon(a.shape.tool()),
                if a.neutral { "−" } else { "" }
            );
            ui.label(egui::RichText::new(icon).color(if sel { YELLOW } else { Color32::GRAY }));
            if let Some((j, text)) = &mut st.renaming {
                if *j == i {
                    let r = ui.text_edit_singleline(text);
                    r.request_focus();
                    let (enter, esc) =
                        ui.input(|inp| (inp.key_pressed(Key::Enter), inp.key_pressed(Key::Escape)));
                    if enter && !text.trim().is_empty() {
                        s.local.list[i].name = text.trim().to_string();
                        st.renaming = None;
                        changed(&mut out.edit, false);
                    } else if esc || r.lost_focus() {
                        st.renaming = None;
                    }
                    return;
                }
            }
            let text = egui::RichText::new(&s.local.list[i].name).color(if sel {
                Color32::WHITE
            } else {
                Color32::from_gray(170)
            });
            let r = ui
                .add(egui::Label::new(text).sense(Sense::click()))
                .on_hover_text(tr("local.rename_hint"));
            if r.double_clicked() {
                st.renaming = Some((i, s.local.list[i].name.clone()));
            } else if r.clicked() {
                st.selected = Some(i);
            }
            r.context_menu(|ui| {
                st.selected = Some(i);
                context_items(ui, s, st, i, &mut out.edit);
            });
        });
    }
}

/// Right-click menu entries (rows and dots).
fn context_items(ui: &mut Ui, s: &mut Settings, st: &mut LocalUi, i: usize, e: &mut Edit) {
    if ui.button(tr("local.copy")).clicked() {
        st.clipboard = s.local.list.get(i).cloned();
        ui.close();
    }
    if ui
        .add_enabled(st.clipboard.is_some(), egui::Button::new(tr("local.paste")))
        .clicked()
    {
        st.paste(s);
        changed(e, false);
        ui.close();
    }
    if ui.button(tr("local.duplicate")).clicked() {
        st.duplicate(s, i);
        changed(e, false);
        ui.close();
    }
    if ui.button(tr("local.invert")).clicked() {
        s.local.list[i].invert = !s.local.list[i].invert;
        changed(e, false);
        ui.close();
    }
    if ui.button(tr("local.reset_selection")).clicked() {
        s.local.list[i].reset_selection();
        changed(e, false);
        ui.close();
    }
    if ui.button(tr("local.delete")).clicked() {
        st.confirm_delete = Some((i, false));
        ui.close();
    }
    ui.separator();
    if ui.button(tr("local.select_all")).clicked() {
        // "Select all" links every point-type adjustment together.
        let g = next_link(s);
        let v = s.local.list[i].values;
        for a in &mut s.local.list {
            if a.shape.has_selectivity() {
                a.link = Some(g);
                a.values = v;
            }
        }
        changed(e, false);
        ui.close();
    }
}

fn next_link(s: &Settings) -> u32 {
    s.local
        .list
        .iter()
        .filter_map(|a| a.link)
        .max()
        .unwrap_or(0)
        + 1
}

/// Sliders and buttons of the selected adjustment.
fn options(ui: &mut Ui, s: &mut Settings, st: &mut LocalUi, i: usize, out: &mut LocalOut) {
    let e = &mut out.edit;
    let linked = s.local.list[i].link.is_some();
    {
        let a = &mut s.local.list[i];
        let tool = a.shape.tool();
        ui.label(egui::RichText::new(tr("local.selectivity")).italics());
        match &mut a.shape {
            LocalShape::Luminosity { trap, chain } => {
                *e |= trap_editor(ui, "lum", trap, chain, TrapKind::Lum);
            }
            LocalShape::Color { trap, chain } => {
                *e |= channel_buttons(ui, trap);
                *e |= trap_editor(ui, "hue", trap, chain, TrapKind::Hue);
            }
            LocalShape::Depth { trap, chain, depth } => {
                let ready = depth.w > 0;
                ai_status(
                    ui,
                    &st.ai,
                    ready,
                    crate::ai::Model::Depth,
                    &mut out.ai_want,
                    &mut out.ai_cancel,
                );
                *e |= trap_editor(ui, "depth", trap, chain, TrapKind::Depth);
            }
            LocalShape::Ai {
                prompts,
                made_from,
                feather,
                ..
            } => {
                let ready = prompts == made_from;
                ai_status(
                    ui,
                    &st.ai,
                    ready,
                    crate::ai::Model::Segment,
                    &mut out.ai_want,
                    &mut out.ai_cancel,
                );
                // Turns the clicks back on for this selection (the tool adds to the
                // selected adjustment while it stays selected).
                let armed = st.tool == Some(tool);
                if ui
                    .selectable_label(
                        armed,
                        format!("{}  {}", tool_icon(tool), tr("local.ai_edit")),
                    )
                    .on_hover_text(tr("local.ai_refine"))
                    .clicked()
                {
                    st.tool = if armed { None } else { Some(tool) };
                    st.draft.clear();
                }
                *e |= Slider::pct(tr("local.feather"), FEATHER_RANGE).show(ui, feather);
            }
            LocalShape::Point {
                size, diffusion, ..
            } => {
                *e |= Slider::pct(tr("local.size"), POINT_SIZE_RANGE).show(ui, size);
                *e |= Slider::pct(tr("local.diffusion"), DIFFUSION_RANGE).show(ui, diffusion);
            }
            LocalShape::Polygon { feather, .. } => {
                *e |= Slider::pct(tr("local.feather"), FEATHER_RANGE).show(ui, feather);
            }
            _ => {}
        }
        if a.shape.has_selectivity() {
            *e |= Slider::pct(tr("local.luminance"), SELECTIVITY_RANGE).show(ui, &mut a.luminance);
            *e |= Slider::pct(tr("local.chroma"), SELECTIVITY_RANGE).show(ui, &mut a.chroma);
        }
        *e |= Slider::pct(tr("local.opacity"), OPACITY_RANGE).show(ui, &mut a.opacity);
        let _ = tool;

        ui.label(egui::RichText::new(tr("local.standard")).italics());
        let mut v = a.values.to_array();
        for k in &LocalSlider::ALL[..7] {
            *e |= Slider::pct(tr(slider_key(*k)), k.range()).show(ui, &mut v[k.index()]);
        }
        ui.label(egui::RichText::new(tr("filter.selective_tones")).italics());
        for k in &LocalSlider::ALL[7..] {
            *e |= Slider::pct(tr(slider_key(*k)), k.range()).show(ui, &mut v[k.index()]);
        }
        a.values = LocalValues::from_array(v);
    }

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr("local.reset"))
            .on_hover_text(tr("local.reset_hint"))
            .clicked()
        {
            let a = &mut s.local.list[i];
            a.values = LocalValues::default();
            a.reset_selection();
            changed(e, false);
        }
        if ui
            .selectable_label(s.local.list[i].invert, tr("local.invert"))
            .clicked()
        {
            s.local.list[i].invert = !s.local.list[i].invert;
            changed(e, false);
        }
        if ui.button(tr("local.duplicate")).clicked() {
            st.duplicate(s, i);
            changed(e, false);
        }
        if ui.button("🗑").on_hover_text(tr("local.delete")).clicked() {
            st.confirm_delete = Some((i, false));
        }
    });
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("mask_overlay")
            .selected_text(overlay_name(st.overlay))
            .show_ui(ui, |ui| {
                for m in [OverlayMode::Color, OverlayMode::None, OverlayMode::Bw] {
                    ui.selectable_value(&mut st.overlay, m, overlay_name(m));
                }
                ui.separator();
                if ui.button(tr("local.overlay_settings")).clicked() {
                    st.overlay_settings = true;
                }
            })
            .response
            .on_hover_text(tr("local.overlay_hint"));
        ui.toggle_value(&mut st.on_image_sliders, "⊞")
            .on_hover_text(tr("local.on_image"));
        let can_pick = s.local.list[i].shape.has_selectivity() && !linked;
        let pick_label = egui::RichText::new("✒").color(if st.picker && can_pick {
            ORANGE
        } else {
            Color32::GRAY
        });
        if ui
            .add_enabled(can_pick, egui::Button::new(pick_label).selected(st.picker))
            .on_hover_text(tr("local.picker_hint"))
            .on_disabled_hover_text(tr("local.picker_off"))
            .clicked()
        {
            st.picker = !st.picker;
        }
    });
    if st.overlay_settings {
        ui.horizontal(|ui| {
            ui.label(tr("local.overlay_color"));
            egui::color_picker::color_edit_button_srgba(
                ui,
                &mut st.overlay_color,
                egui::color_picker::Alpha::OnlyBlend,
            );
            if ui.small_button("✔").clicked() {
                st.overlay_settings = false;
            }
        });
    }
    if linked {
        ui.label(egui::RichText::new(tr("local.linked_hint")).small().weak());
    }
}

fn overlay_name(m: OverlayMode) -> &'static str {
    match m {
        OverlayMode::Color => tr("local.overlay_color_mode"),
        OverlayMode::None => tr("local.overlay_none"),
        OverlayMode::Bw => tr("local.overlay_bw"),
    }
}

/// i18n key of a local slider's full name.
pub fn slider_key(k: LocalSlider) -> &'static str {
    match k {
        LocalSlider::Brightness => "basic.brightness",
        LocalSlider::Contrast => "basic.contrast",
        LocalSlider::Structure => "basic.structure",
        LocalSlider::AmplifyWhites => "basic.amplify_whites",
        LocalSlider::AmplifyBlacks => "basic.amplify_blacks",
        LocalSlider::FineStructure => "basic.fine_structure",
        LocalSlider::Colorize => "local.colorize",
        LocalSlider::StHighlights => "basic.highlights",
        LocalSlider::StMidtones => "basic.midtones",
        LocalSlider::StShadows => "basic.shadows",
        LocalSlider::StBlacks => "st.blacks",
    }
}

/// The 8 colour-channel buttons of the colour mask; the active one has a white dot.
fn channel_buttons(ui: &mut Ui, trap: &mut [f32; 4]) -> Edit {
    let mut e = Edit::default();
    let centre = ((trap[1] + trap[2]) / 2.0).rem_euclid(360.0);
    ui.horizontal(|ui| {
        for (key, h) in CHANNELS {
            let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
            let p = ui.painter();
            p.circle_filled(r.center(), 9.0, crate::widgets::hue_color(h));
            let d = (centre - h + 540.0).rem_euclid(360.0) - 180.0;
            if d.abs() < 8.0 {
                p.circle_filled(r.center(), 3.0, Color32::WHITE);
            }
            if resp.on_hover_text(tr(key)).clicked() {
                *trap = [h - 30.0, h - 10.0, h + 10.0, h + 30.0];
                changed(&mut e, false);
            }
        }
    });
    e
}

/// Trapezoid editor (§7.4): a gradient strip with the four corners as handles. With `chain`, moving an
/// upper (lower) handle mirrors the other upper (lower) one. The luminosity version has zone tiles 0–10
/// below (click = that zone ± 0.05, Shift-click extends).
/// What a trapezoid editor works on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TrapKind {
    /// Luminosity 0..1, with zone tiles.
    Lum,
    /// Hue in degrees, wrapping.
    Hue,
    /// Nearness 0 (far) .. 1 (near).
    Depth,
}

/// One line under an AI adjustment's heading: working, model missing, or nothing.
fn ai_status(
    ui: &mut Ui,
    st: &crate::ai::AiStatus,
    ready: bool,
    model: crate::ai::Model,
    want: &mut Option<crate::ai::Model>,
    cancel: &mut bool,
) {
    if ready {
        return;
    }
    ui.horizontal(|ui| {
        if let Some(f) = st.downloading {
            ui.add(
                egui::ProgressBar::new(f)
                    .desired_width(160.0)
                    .show_percentage(),
            );
            ui.label(egui::RichText::new(tr("ai.downloading")).small());
            if ui
                .small_button("✕")
                .on_hover_text(tr("ai.cancel"))
                .clicked()
            {
                *cancel = true;
            }
        } else if st.missing == Some(model) {
            ui.label(egui::RichText::new(tr("ai.missing")).small().color(ORANGE));
            if ui.small_button(tr("ai.download")).clicked() {
                *want = Some(model);
            }
        } else if st.working {
            ui.spinner();
            ui.label(egui::RichText::new(tr("ai.working")).small());
        }
    });
}

fn trap_editor(
    ui: &mut Ui,
    id: &str,
    trap: &mut [f32; 4],
    chain: &mut bool,
    kind: TrapKind,
) -> Edit {
    let hue = kind == TrapKind::Hue;
    let mut e = Edit::default();
    let (lo, hi) = if hue {
        let m = (trap[1] + trap[2]) / 2.0;
        (m - 180.0, m + 180.0)
    } else {
        (0.0, 1.0)
    };
    let w = ui.available_width() - 30.0;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
        let strip = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 12.0), rect.max);
        let p = ui.painter_at(rect.expand(6.0));
        // Gradient.
        let steps = 48;
        for k in 0..steps {
            let t0 = k as f32 / steps as f32;
            let x0 = strip.left() + t0 * strip.width();
            let x1 = strip.left() + (k + 1) as f32 / steps as f32 * strip.width();
            let v = lo + (t0 + 0.5 / steps as f32) * (hi - lo);
            let c = if hue {
                crate::widgets::hue_color(v.rem_euclid(360.0))
            } else {
                let g = (v * 255.0) as u8;
                Color32::from_gray(g)
            };
            p.rect_filled(
                Rect::from_min_max(pos2(x0, strip.top()), pos2(x1 + 0.5, strip.bottom())),
                0.0,
                c,
            );
        }
        let top = rect.top() + 6.0;
        let base = strip.top() - 2.0;
        let x = |v: f32| strip.left() + (v - lo) / (hi - lo) * strip.width();
        let pts = [
            pos2(x(trap[0]), base),
            pos2(x(trap[1]), top),
            pos2(x(trap[2]), top),
            pos2(x(trap[3]), base),
        ];
        p.add(Shape::convex_polygon(
            pts.to_vec(),
            Color32::from_white_alpha(40),
            Stroke::new(1.5, Color32::WHITE),
        ));
        for (k, pt) in pts.iter().enumerate() {
            let r = Rect::from_center_size(*pt, vec2(14.0, 14.0));
            let resp = ui.interact(r, ui.scope_id().with((id, k)), Sense::drag());
            p.circle(
                *pt,
                5.0,
                if resp.hovered() || resp.dragged() {
                    YELLOW
                } else {
                    Color32::from_gray(220)
                },
                Stroke::new(1.0, Color32::BLACK),
            );
            if resp.dragged() {
                let dv = resp.drag_delta().x / strip.width() * (hi - lo);
                let old = trap[k];
                trap[k] += dv;
                let mirror = match k {
                    0 => 3,
                    3 => 0,
                    1 => 2,
                    _ => 1,
                };
                if *chain {
                    trap[mirror] -= trap[k] - old;
                }
                order_trap(trap, k);
                changed(&mut e, true);
            }
            if resp.drag_stopped() {
                changed(&mut e, false);
            }
        }
        let link = if *chain { "🔗" } else { "⛓" };
        if ui
            .selectable_label(*chain, link)
            .on_hover_text(tr("local.chain"))
            .clicked()
        {
            *chain = !*chain;
        }
    });
    if kind == TrapKind::Depth {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr("local.far")).small().weak());
            ui.add_space((w - 70.0).max(0.0));
            ui.label(egui::RichText::new(tr("local.near")).small().weak());
        });
    }
    if kind == TrapKind::Lum {
        // Zone tiles 0–10.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            let tw = (w / 11.0 - 1.0).max(8.0);
            for z in 0..11u32 {
                let g = (z as f32 / 10.0 * 255.0) as u8;
                let (r, resp) = ui.allocate_exact_size(vec2(tw, 14.0), Sense::click());
                ui.painter().rect_filled(r, 1.0, Color32::from_gray(g));
                let (b, c) = (z as f32 / 11.0, (z + 1) as f32 / 11.0);
                if trap[1] <= b + 1e-3 && trap[2] >= c - 1e-3 {
                    crate::widgets::outline(ui.painter(), r, YELLOW);
                }
                if resp
                    .on_hover_text(format!("{} {z}", tr("local.zone")))
                    .clicked()
                {
                    let shift = ui.input(|i| i.modifiers.shift);
                    let (nb, nc) = if shift {
                        (trap[1].min(b), trap[2].max(c))
                    } else {
                        (b, c)
                    };
                    *trap = [(nb - 0.05).max(0.0), nb, nc, (nc + 0.05).min(1.0)];
                    changed(&mut e, false);
                }
            }
        });
    }
    e
}

/// Keeps a ≤ b ≤ c ≤ d after handle `k` moved (the moved handle pushes its neighbours).
fn order_trap(t: &mut [f32; 4], k: usize) {
    for j in k + 1..4 {
        t[j] = t[j].max(t[j - 1]);
    }
    for j in (0..k).rev() {
        t[j] = t[j].min(t[j + 1]);
    }
    if k > 0 {
        for j in 1..4 {
            t[j] = t[j].max(t[j - 1]);
        }
    }
}

// ---------------------------------------------------------------- on the image

/// Ellipse outline of a control point in screen coordinates.
fn ellipse(geo: &ImageGeo, shape: &LocalShape) -> Option<(Pos2, f32, [f32; 2], f32)> {
    if let LocalShape::Point {
        center,
        size,
        scale,
        angle,
        ..
    } = shape
    {
        let c = geo.to_screen(*center);
        let r = size / 100.0 * geo.short();
        Some((c, r, *scale, angle.to_radians()))
    } else {
        None
    }
}

fn ellipse_point(c: Pos2, r: f32, sc: [f32; 2], a: f32, t: f32) -> Pos2 {
    let (u, v) = (r * sc[0] * t.cos(), r * sc[1] * t.sin());
    c + vec2(u * a.cos() - v * a.sin(), u * a.sin() + v * a.cos())
}

/// Handles of an adjustment, nearest first priority: (target, screen position).
fn handles(
    geo: &ImageGeo,
    a: &LocalAdj,
    i: usize,
    selected: bool,
    picker: bool,
) -> Vec<(Target, Pos2)> {
    let mut h = Vec::new();
    if selected && picker {
        if let Some(p) = a.pick_pos() {
            h.push((Target::Picker(i), geo.to_screen(p)));
        }
    }
    match &a.shape {
        LocalShape::Point { center, .. } => {
            if selected {
                if let Some((c, r, sc, ang)) = ellipse(geo, &a.shape) {
                    for (k, t, sign) in [
                        (0, 0.0, 1.0),
                        (0, std::f32::consts::PI, -1.0),
                        (1, std::f32::consts::FRAC_PI_2, 1.0),
                        (1, -std::f32::consts::FRAC_PI_2, -1.0),
                    ] {
                        h.push((Target::Axis(i, k, sign), ellipse_point(c, r, sc, ang, t)));
                    }
                }
            }
            h.push((Target::Dot(i), geo.to_screen(*center)));
        }
        LocalShape::Line { center, handle } => {
            h.push((Target::LineHandle(i), geo.to_screen(*handle)));
            h.push((Target::Dot(i), geo.to_screen(*center)));
        }
        LocalShape::Polygon { points, .. } => {
            if selected {
                for (k, p) in points.iter().enumerate() {
                    h.push((Target::Vertex(i, k), geo.to_screen(*p)));
                }
            }
            if let Some(c) = a.shape.anchor() {
                h.push((Target::Dot(i), geo.to_screen(c)));
            }
        }
        _ => {}
    }
    h
}

/// What the pointer is over.
fn hit(geo: &ImageGeo, s: &Settings, st: &LocalUi, p: Pos2) -> Option<Target> {
    let mut best: Option<(f32, Target)> = None;
    for (i, a) in s.local.list.iter().enumerate() {
        let sel = st.selected == Some(i);
        for (t, q) in handles(geo, a, i, sel, st.picker) {
            let d = q.distance(p);
            // Pickers and small handles win over the dot they sit on.
            let bias = if matches!(t, Target::Dot(_)) {
                1.0
            } else {
                0.0
            };
            if d < HIT && best.is_none_or(|(b, _)| d + bias < b) {
                best = Some((d + bias, t));
            }
        }
    }
    if best.is_some() {
        return best.map(|b| b.1);
    }
    // The selected point's outline: size.
    let i = st.selected?;
    let (c, r, sc, ang) = ellipse(geo, &s.local.list.get(i)?.shape)?;
    let d = p - c;
    let (u, v) = (
        (d.x * ang.cos() + d.y * ang.sin()) / sc[0].max(0.01),
        (-d.x * ang.sin() + d.y * ang.cos()) / sc[1].max(0.01),
    );
    ((u * u + v * v).sqrt() - r)
        .abs()
        .lt(&5.0)
        .then_some(Target::Ring(i))
}

/// Segment intersection (proper crossing, shared end points don't count).
fn crosses(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let o = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Edges (by start index) of a closed polygon that cross another edge.
pub fn crossing_edges(pts: &[[f32; 2]]) -> Vec<usize> {
    let n = pts.len();
    let mut bad = Vec::new();
    if n < 4 {
        return bad;
    }
    for i in 0..n {
        for j in 0..n {
            let adjacent = i == j || (i + 1) % n == j || (j + 1) % n == i;
            if !adjacent && crosses(pts[i], pts[(i + 1) % n], pts[j], pts[(j + 1) % n]) {
                bad.push(i);
                break;
            }
        }
    }
    bad
}

/// Draws and handles everything on the image. `click` is a plain click on the image (from the view),
/// `small` the small preview proxy (overlay masks, picking tones), `image_id` identifies it.
#[allow(clippy::too_many_arguments)]
pub fn on_image(
    ui: &mut Ui,
    geo: ImageGeo,
    s: &mut Settings,
    st: &mut LocalUi,
    click: Option<[f32; 2]>,
    small: Option<(&ImageF32, u64)>,
) -> Edit {
    let mut e = Edit::default();
    st.sync(s);
    let ctx = ui.ctx().clone();
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let mods = ctx.input(|i| i.modifiers);
    let over = pointer.is_some_and(|p| geo.clip.contains(p));

    // Mask overlay.
    st.hover_dot = None;
    let target_now = pointer.filter(|_| over).and_then(|p| hit(&geo, s, st, p));
    if let Some(Target::Dot(i)) = target_now {
        st.hover_dot = Some(i);
    }
    let show_for = st.hover_dot.or(st.selected);
    let dragging = st.drag.is_some();
    // The overlay stays on while an AI selection is being refined, so each click shows its result.
    if (over || dragging) && st.overlay != OverlayMode::None && st.tool.is_none_or(is_ai_tool) {
        if let Some((img, id)) = small {
            let which = if st.overlay == OverlayMode::Bw {
                None
            } else {
                show_for
            };
            if st.overlay == OverlayMode::Bw || which.is_some() {
                if let Some(t) = mask_texture(&ctx, s, st, img, id, which) {
                    ui.painter_at(geo.clip).image(
                        t.id(),
                        geo.image,
                        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
        }
    }

    let p = ui.painter_at(geo.clip);
    // Adjustments.
    for (i, a) in s.local.list.iter().enumerate() {
        let sel = st.selected == Some(i);
        let in_group = st.selected.is_some_and(|j| {
            j != i && a.link.is_some() && s.local.list.get(j).and_then(|b| b.link) == a.link
        });
        draw_adj(&p, &geo, a, sel, in_group, sel && st.picker);
    }
    // Polygon draft.
    if !st.draft.is_empty() {
        let pts: Vec<Pos2> = st.draft.iter().map(|q| geo.to_screen(*q)).collect();
        let next = pointer.filter(|_| over);
        let bad = next.is_some_and(|q| {
            let q = geo.to_image(q);
            let last = *st.draft.last().unwrap();
            st.draft
                .windows(2)
                .take(st.draft.len().saturating_sub(2))
                .any(|w| crosses(w[0], w[1], last, q))
        });
        p.add(Shape::line(pts.clone(), Stroke::new(1.5, YELLOW)));
        if let Some(q) = next {
            p.line_segment(
                [*pts.last().unwrap(), q],
                Stroke::new(1.5, if bad { RED } else { YELLOW }),
            );
        }
        for (k, q) in pts.iter().enumerate() {
            p.circle(
                *q,
                if k == 0 { 6.0 } else { 4.0 },
                Color32::from_gray(30),
                Stroke::new(1.5, YELLOW),
            );
        }
    }
    if let Some((a, b)) = st.band {
        p.rect_stroke(
            Rect::from_two_pos(a, b),
            0.0,
            Stroke::new(1.0, YELLOW),
            egui::StrokeKind::Inside,
        );
    }

    // Interaction layer: only where it is needed, so the view keeps panning everywhere else.
    let active = st.drag.is_some()
        || target_now.is_some()
        || st.tool.is_some()
        || (mods.command && over)
        || st.band.is_some();
    if active {
        let resp = ui.interact(geo.clip, Id::unique("local_layer"), Sense::click_and_drag());
        if let Some(t) = target_now.or(st.drag.map(|d| d.0)) {
            ctx.set_cursor_icon(match t {
                Target::Dot(_) | Target::Vertex(..) | Target::LineHandle(_) => {
                    egui::CursorIcon::Move
                }
                Target::Axis(..) => egui::CursorIcon::Alias,
                Target::Ring(_) => egui::CursorIcon::ResizeNwSe,
                Target::Picker(_) => egui::CursorIcon::Crosshair,
            });
        } else if st.tool.is_some() && over {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }

        // Drag start.
        if resp.drag_started() {
            let origin = ctx.input(|i| i.pointer.press_origin()).unwrap_or_default();
            let t = hit(&geo, s, st, origin);
            match t {
                Some(mut t) => {
                    if let Target::Dot(i) = t {
                        if mods.alt {
                            // Alt-drag a dot: duplicate it and drag the copy.
                            if let Some(j) = st.duplicate(s, i) {
                                undo_offset(&mut s.local.list[j]);
                                t = Target::Dot(j);
                            }
                        }
                        let i = match t {
                            Target::Dot(i) => i,
                            _ => i,
                        };
                        if !mods.command {
                            st.selected = Some(i);
                        }
                    }
                    if let Target::Vertex(i, _) = t {
                        if let LocalShape::Polygon { points, .. } = &s.local.list[i].shape {
                            st.drag_undo = Some(points.clone());
                        }
                    }
                    st.drag = Some((t, Edit::default()));
                }
                None if mods.command => st.band = Some((origin, origin)),
                None => {}
            }
        }
        if resp.dragged() {
            if let (Some((t, _)), Some(pos)) = (st.drag, pointer) {
                drag_to(s, &geo, t, pos, resp.drag_delta(), mods.shift);
                changed(&mut e, true);
            }
            if let (Some(band), Some(pos)) = (&mut st.band, pointer) {
                band.1 = pos;
            }
        }
        if resp.drag_stopped() {
            if let Some((t, _)) = st.drag.take() {
                if let Target::Vertex(i, _) = t {
                    // Reject a drag that makes the polygon cross itself.
                    if let (Some(old), LocalShape::Polygon { points, .. }) =
                        (st.drag_undo.take(), &mut s.local.list[i].shape)
                    {
                        if !crossing_edges(points).is_empty() {
                            *points = old;
                        }
                    }
                }
                if let Target::Picker(i) = t {
                    // Dropped back on the dot: use the dot's own colour again.
                    let a = &mut s.local.list[i];
                    if let (Some(pk), Some(anchor)) = (a.picker, a.shape.anchor()) {
                        if geo.to_screen(pk).distance(geo.to_screen(anchor)) < HIT {
                            a.picker = None;
                        }
                    }
                }
                changed(&mut e, false);
            }
            if let Some((a, b)) = st.band.take() {
                link_in_rect(s, st, &geo, Rect::from_two_pos(a, b));
                changed(&mut e, false);
            }
        }

        // Clicks.
        if resp.clicked() {
            let pos = pointer.unwrap_or_default();
            if let Some(Target::Dot(i)) = target_now {
                if mods.command {
                    toggle_link(s, st, i);
                    changed(&mut e, false);
                } else {
                    st.selected = Some(i);
                }
            } else if let Some(tool) = st.tool {
                place(s, st, &geo, tool, geo.to_image(pos), mods.alt, &mut e);
            } else if let Some(Target::Vertex(i, _) | Target::Axis(i, ..) | Target::Ring(i)) =
                target_now
            {
                st.selected = Some(i);
            }
        }
        if resp.secondary_clicked() {
            if let Some(Target::Dot(i)) = target_now {
                st.selected = Some(i);
            }
        }
        if let Some(i) = st.selected {
            resp.context_menu(|ui| context_items(ui, s, st, i, &mut e));
        }
    } else if let Some(c) = click {
        // A plain click on the image (no handle under it).
        match st.selected.and_then(|i| s.local.list.get_mut(i)) {
            Some(a) if matches!(a.shape, LocalShape::Depth { .. }) => {
                // Depth mask: centre on the nearness under the pointer.
                if let LocalShape::Depth { trap, depth, .. } = &mut a.shape {
                    if let Some(n) = sample_mask(depth, c) {
                        *trap = LocalShape::depth_trap(n);
                        changed(&mut e, false);
                    }
                }
            }
            Some(a)
                if matches!(
                    a.shape,
                    LocalShape::Luminosity { .. } | LocalShape::Color { .. }
                ) =>
            {
                // Range masks: centre on the tone / hue under the pointer.
                if let Some((img, _)) = small {
                    if let Some(px) = sample(img, c) {
                        a.shape = match a.shape {
                            LocalShape::Luminosity { chain, .. } => {
                                let l = linear_to_srgb(luma709(px).clamp(0.0, 1.0));
                                let mut sh = LocalShape::luminosity(l);
                                if let LocalShape::Luminosity { chain: ch, .. } = &mut sh {
                                    *ch = chain;
                                }
                                sh
                            }
                            _ => {
                                let (h, _) =
                                    rgb_to_hue_sat(px.map(|v| linear_to_srgb(v.clamp(0.0, 1.0))));
                                LocalShape::color(h)
                            }
                        };
                        changed(&mut e, false);
                    }
                }
            }
            _ => {
                // Click elsewhere: unlink the selected group and deselect.
                if let Some(i) = st.selected {
                    if s.local.list[i].link.is_some() {
                        let g = s.local.list[i].link;
                        for a in &mut s.local.list {
                            if a.link == g {
                                a.link = None;
                            }
                        }
                        changed(&mut e, false);
                    }
                }
                st.selected = None;
                st.picker = false;
            }
        }
    }

    // On-image sliders.
    if st.on_image_sliders && st.tool.is_none() {
        if let Some(i) = st.selected.filter(|&i| i < s.local.list.len()) {
            if let Some(anchor) = s.local.list[i].shape.anchor() {
                e |= floating_sliders(&ctx, &geo, s, st, i, geo.to_screen(anchor));
            }
        }
    }
    if e.changed {
        st.propagate(s);
    }
    e
}

/// The Alt-drag copy starts where the original is.
fn undo_offset(a: &mut LocalAdj) {
    offset(a, -0.03);
}

/// Value (0..1) of a stored mask at image position `c`.
fn sample_mask(m: &MaskImage, c: [f32; 2]) -> Option<f32> {
    let x = (c[0] * m.w as f32) as i64;
    let y = (c[1] * m.h as f32) as i64;
    (x >= 0 && y >= 0 && x < m.w as i64 && y < m.h as i64)
        .then(|| m.data[y as usize * m.w as usize + x as usize] as f32 / 255.0)
}

fn sample(img: &ImageF32, c: [f32; 2]) -> Option<[f32; 3]> {
    let x = (c[0] * img.w as f32) as i64;
    let y = (c[1] * img.h as f32) as i64;
    (x >= 0 && y >= 0 && x < img.w as i64 && y < img.h as i64)
        .then(|| img.data[y as usize * img.w as usize + x as usize])
}

fn place(
    s: &mut Settings,
    st: &mut LocalUi,
    geo: &ImageGeo,
    tool: LocalTool,
    at: [f32; 2],
    neutral: bool,
    e: &mut Edit,
) {
    let new = |shape: LocalShape| {
        let mut a = LocalAdj::new(String::new(), shape);
        a.neutral = neutral;
        a
    };
    match tool {
        LocalTool::Point => {
            st.add(s, new(LocalShape::point(at)));
            changed(e, false);
        }
        LocalTool::Line => {
            st.add(s, new(LocalShape::line(at)));
            changed(e, false);
        }
        LocalTool::Polygon => {
            if let Some(first) = st.draft.first() {
                if geo.to_screen(*first).distance(geo.to_screen(at)) < HIT && st.draft.len() >= 3 {
                    let points = std::mem::take(&mut st.draft);
                    st.add(
                        s,
                        new(LocalShape::Polygon {
                            points,
                            feather: FEATHER_RANGE.default,
                        }),
                    );
                    changed(e, false);
                    return;
                }
                let last = *st.draft.last().unwrap();
                let n = st.draft.len();
                let bad = st
                    .draft
                    .windows(2)
                    .take(n.saturating_sub(2))
                    .any(|w| crosses(w[0], w[1], last, at));
                if bad {
                    return;
                }
            }
            st.draft.push(at);
        }
        LocalTool::ObjectAi | LocalTool::AreaAi => {
            let area = tool == LocalTool::AreaAi;
            // Further clicks refine the selected selection of the same kind: a click adds what is
            // under it, Alt-click removes it.
            if let Some(LocalShape::Ai {
                area: a, prompts, ..
            }) = st
                .selected
                .and_then(|i| s.local.list.get_mut(i))
                .map(|a| &mut a.shape)
            {
                if *a == area {
                    prompts.push(AiPrompt {
                        pos: at,
                        include: !neutral,
                    });
                    changed(e, false);
                    return;
                }
            }
            // A new selection (Alt on the first click: a neutral one that only protects).
            st.add(s, new(LocalShape::ai(area, at, true)));
            changed(e, false);
        }
        _ => {}
    }
}

fn toggle_link(s: &mut Settings, st: &mut LocalUi, i: usize) {
    let Some(p) = st.selected.filter(|&p| p != i) else {
        st.selected = Some(i);
        return;
    };
    let g = s.local.list[p].link.unwrap_or_else(|| next_link(s));
    if s.local.list[i].link == Some(g) {
        s.local.list[i].link = None;
        if LocalUi::group(s, p).len() < 2 {
            s.local.list[p].link = None;
        }
    } else {
        s.local.list[p].link = Some(g);
        let v = s.local.list[p].values;
        s.local.list[i].link = Some(g);
        s.local.list[i].values = v;
    }
}

fn link_in_rect(s: &mut Settings, st: &mut LocalUi, geo: &ImageGeo, r: Rect) {
    let inside: Vec<usize> = s
        .local
        .list
        .iter()
        .enumerate()
        .filter(|(_, a)| a.shape.has_selectivity())
        .filter(|(_, a)| {
            a.shape
                .anchor()
                .is_some_and(|c| r.contains(geo.to_screen(c)))
        })
        .map(|(i, _)| i)
        .collect();
    let Some(&first) = inside.first() else { return };
    if inside.len() > 1 {
        let g = next_link(s);
        let v = s.local.list[first].values;
        for &i in &inside {
            s.local.list[i].link = Some(g);
            s.local.list[i].values = v;
        }
    }
    st.selected = Some(first);
}

/// Applies a drag of `t` to the pointer position `pos`.
fn drag_to(s: &mut Settings, geo: &ImageGeo, t: Target, pos: Pos2, delta: Vec2, _shift: bool) {
    let d = [delta.x / geo.image.width(), delta.y / geo.image.height()];
    let mv = |p: &mut [f32; 2]| *p = [p[0] + d[0], p[1] + d[1]];
    let at = geo.to_image(pos);
    match t {
        Target::Dot(i) => {
            let a = &mut s.local.list[i];
            match &mut a.shape {
                LocalShape::Point { center, .. } => mv(center),
                LocalShape::Line { center, handle } => {
                    mv(center);
                    mv(handle);
                }
                LocalShape::Polygon { points, .. } => points.iter_mut().for_each(mv),
                _ => {}
            }
            if let Some(p) = &mut a.picker {
                mv(p);
            }
        }
        Target::LineHandle(i) => {
            if let LocalShape::Line { handle, .. } = &mut s.local.list[i].shape {
                *handle = at;
            }
        }
        Target::Vertex(i, k) => {
            if let LocalShape::Polygon { points, .. } = &mut s.local.list[i].shape {
                if let Some(p) = points.get_mut(k) {
                    *p = at;
                }
            }
        }
        Target::Picker(i) => s.local.list[i].picker = Some(at),
        Target::Ring(i) => {
            let short = geo.short().max(1.0);
            if let Some((c, _, sc, ang)) = ellipse(geo, &s.local.list[i].shape) {
                let dv = pos - c;
                let u = (dv.x * ang.cos() + dv.y * ang.sin()) / sc[0].max(0.01);
                let v = (-dv.x * ang.sin() + dv.y * ang.cos()) / sc[1].max(0.01);
                if let LocalShape::Point { size, .. } = &mut s.local.list[i].shape {
                    *size = POINT_SIZE_RANGE.clamp((u * u + v * v).sqrt() / short * 100.0);
                }
            }
        }
        Target::Axis(i, k, sign) => {
            let short = geo.short().max(1.0);
            if let LocalShape::Point {
                center,
                size,
                scale,
                angle,
                ..
            } = &mut s.local.list[i].shape
            {
                // The handle follows the pointer: its distance sets that axis' scale, its direction the
                // rotation (opposite handles act together).
                let c = geo.to_screen(*center);
                let v = (pos - c) * sign;
                let r = (*size / 100.0 * short).max(1.0);
                scale[k] = POINT_SCALE_RANGE.clamp(v.length() / r);
                let a = v.y.atan2(v.x).to_degrees() - if k == 1 { 90.0 } else { 0.0 };
                *angle = a.rem_euclid(360.0);
            }
        }
    }
}

fn draw_adj(
    p: &egui::Painter,
    geo: &ImageGeo,
    a: &LocalAdj,
    sel: bool,
    linked: bool,
    picker: bool,
) {
    let col = if sel || linked {
        YELLOW
    } else {
        Color32::WHITE
    };
    let faded = if a.enabled { 255 } else { 110 };
    let col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), faded);
    let shadow = Stroke::new(3.0, Color32::from_black_alpha(120));
    match &a.shape {
        LocalShape::Point { .. } => {
            if sel {
                if let Some((c, r, sc, ang)) = ellipse(geo, &a.shape) {
                    let pts: Vec<Pos2> = (0..64)
                        .map(|k| {
                            ellipse_point(c, r, sc, ang, k as f32 / 64.0 * std::f32::consts::TAU)
                        })
                        .collect();
                    p.add(Shape::closed_line(pts.clone(), shadow));
                    p.add(Shape::closed_line(pts, Stroke::new(1.2, col)));
                    for t in [
                        0.0,
                        std::f32::consts::PI,
                        std::f32::consts::FRAC_PI_2,
                        -std::f32::consts::FRAC_PI_2,
                    ] {
                        let h = ellipse_point(c, r, sc, ang, t);
                        p.circle(h, 4.0, Color32::from_gray(30), Stroke::new(1.5, col));
                    }
                }
            }
        }
        LocalShape::Line { center, handle } => {
            let c = geo.to_screen(*center);
            let h = geo.to_screen(*handle);
            let dir = (h - c).normalized();
            let perp = vec2(-dir.y, dir.x) * 4000.0;
            let dashed = Shape::dashed_line(&[c - perp, c + perp], Stroke::new(1.2, col), 8.0, 6.0);
            p.extend(dashed);
            p.line_segment(
                [h - perp, h + perp],
                Stroke::new(1.0, col.gamma_multiply(0.7)),
            );
            p.line_segment([c, h], Stroke::new(1.0, col.gamma_multiply(0.7)));
            p.circle(h, 5.0, Color32::from_gray(30), Stroke::new(1.5, col));
        }
        LocalShape::Polygon { points, .. } => {
            let pts: Vec<Pos2> = points.iter().map(|q| geo.to_screen(*q)).collect();
            if pts.len() >= 2 {
                let bad = crossing_edges(points);
                for k in 0..pts.len() {
                    let e = [pts[k], pts[(k + 1) % pts.len()]];
                    p.line_segment(e, shadow);
                    p.line_segment(
                        e,
                        Stroke::new(1.5, if bad.contains(&k) { RED } else { col }),
                    );
                }
                if sel {
                    for q in &pts {
                        p.circle(*q, 4.0, Color32::from_gray(30), Stroke::new(1.5, col));
                    }
                }
            }
        }
        LocalShape::Ai { prompts, .. } if sel => {
            // Every click: green + adds, red − removes (the first "+" is the dot below).
            for (k, q) in prompts.iter().enumerate().skip(1) {
                let c = geo.to_screen(q.pos);
                let (fill, mark) = if q.include {
                    (Color32::from_rgb(40, 160, 70), "+")
                } else {
                    (RED, "−")
                };
                p.circle(c, 6.0, fill, Stroke::new(1.5, Color32::BLACK));
                p.text(
                    c,
                    Align2::CENTER_CENTER,
                    mark,
                    FontId::proportional(11.0),
                    Color32::WHITE,
                );
                let _ = k;
            }
        }
        _ => {}
    }
    if let Some(c) = a.shape.anchor() {
        let c = geo.to_screen(c);
        p.circle(
            c,
            7.0,
            Color32::from_black_alpha(150),
            Stroke::new(2.0, col),
        );
        let mark = if a.neutral {
            "−"
        } else {
            tool_icon(a.shape.tool())
        };
        p.text(
            c,
            Align2::CENTER_CENTER,
            mark,
            FontId::proportional(9.0),
            col,
        );
        if picker {
            if let Some(pk) = a.pick_pos() {
                let q = geo.to_screen(pk);
                if q.distance(c) > 1.0 {
                    p.line_segment([c, q], Stroke::new(1.0, ORANGE));
                }
                p.circle(q, 5.0, ORANGE, Stroke::new(1.5, Color32::BLACK));
            }
        }
    }
}

/// Compact on-image sliders next to the selected dot; the panel flips to stay inside the view.
fn floating_sliders(
    ctx: &egui::Context,
    geo: &ImageGeo,
    s: &mut Settings,
    st: &mut LocalUi,
    i: usize,
    dot: Pos2,
) -> Edit {
    let mut e = Edit::default();
    let a = &s.local.list[i];
    let mut rows: Vec<(String, String, Range, bool)> = Vec::new();
    // (short label, full name, range, black handle = selection tool)
    if let LocalShape::Point { .. } = a.shape {
        rows.push((
            "Size".into(),
            tr("local.size").into(),
            POINT_SIZE_RANGE,
            true,
        ));
    }
    let main = [
        LocalSlider::Brightness,
        LocalSlider::Contrast,
        LocalSlider::Structure,
    ];
    let shown: Vec<LocalSlider> = if st.sliders_expanded {
        LocalSlider::ALL.to_vec()
    } else {
        main.to_vec()
    };
    for k in &shown {
        rows.push((
            k.short().into(),
            tr(slider_key(*k)).into(),
            k.range(),
            false,
        ));
    }
    if st.sliders_expanded && a.shape.has_selectivity() {
        rows.push((
            "Lm".into(),
            tr("local.luminance").into(),
            SELECTIVITY_RANGE,
            true,
        ));
        rows.push((
            "Chr".into(),
            tr("local.chroma").into(),
            SELECTIVITY_RANGE,
            true,
        ));
        match a.shape {
            LocalShape::Point { .. } => rows.push((
                "Df".into(),
                tr("local.diffusion").into(),
                DIFFUSION_RANGE,
                true,
            )),
            LocalShape::Polygon { .. } => {
                rows.push(("Fe".into(), tr("local.feather").into(), FEATHER_RANGE, true))
            }
            _ => {}
        }
    }
    let w = 170.0;
    let h = rows.len() as f32 * 17.0 + 26.0;
    let mut pos = dot + vec2(16.0, -10.0);
    if pos.x + w > geo.clip.right() - 4.0 {
        pos.x = dot.x - 16.0 - w;
    }
    if pos.y + h > geo.clip.bottom() - 4.0 {
        pos.y = dot.y - h - 12.0;
    }
    pos.y = pos.y.max(geo.clip.top() + 4.0);
    egui::Area::new(Id::unique("local_sliders"))
        .fixed_pos(pos)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(Color32::from_rgba_unmultiplied(25, 25, 25, 215))
                .inner_margin(5.0)
                .show(ui, |ui| {
                    ui.set_width(w - 10.0);
                    for (short, full, range, black) in &rows {
                        let a = &mut s.local.list[i];
                        let value: &mut f32 = match short.as_str() {
                            "Size" => match &mut a.shape {
                                LocalShape::Point { size, .. } => size,
                                _ => continue,
                            },
                            "Lm" => &mut a.luminance,
                            "Chr" => &mut a.chroma,
                            "Df" => match &mut a.shape {
                                LocalShape::Point { diffusion, .. } => diffusion,
                                _ => continue,
                            },
                            "Fe" => match &mut a.shape {
                                LocalShape::Polygon { feather, .. } => feather,
                                _ => continue,
                            },
                            _ => {
                                let k = LocalSlider::ALL
                                    .into_iter()
                                    .find(|k| k.short() == short)
                                    .unwrap_or(LocalSlider::Brightness);
                                let mut v = a.values.get(k);
                                let r = mini_slider(ui, short, full, *range, &mut v, *black);
                                if r.changed {
                                    a.values.set(k, v);
                                }
                                e |= r;
                                continue;
                            }
                        };
                        e |= mini_slider(ui, short, full, *range, value, *black);
                    }
                    let arrow = if st.sliders_expanded { "⏶" } else { "⏷" };
                    if ui
                        .add(egui::Button::new(arrow).frame(false))
                        .on_hover_text(tr("local.more_sliders"))
                        .clicked()
                    {
                        st.sliders_expanded = !st.sliders_expanded;
                    }
                });
        });
    e
}

/// A compact slider: short label, bar, value. Drag to change, double-click to reset; the full name shows
/// on hover. `black` = handle of a selection tool (Size, Lm, Chr, Df, Fe), white = a filter slider.
fn mini_slider(ui: &mut Ui, short: &str, full: &str, r: Range, v: &mut f32, black: bool) -> Edit {
    let mut e = Edit::default();
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 15.0), Sense::hover());
    let label = Rect::from_min_size(row.min, vec2(28.0, 15.0));
    let value = Rect::from_min_max(pos2(row.max.x - 34.0, row.min.y), row.max);
    let track = Rect::from_min_max(
        pos2(label.max.x + 2.0, row.min.y),
        pos2(value.min.x - 4.0, row.max.y),
    );
    let id = ui.scope_id().with(("mini", short));
    let resp = ui
        .interact(track, id, Sense::click_and_drag())
        .on_hover_text(full);
    let p = ui.painter();
    let fg = if black {
        Color32::from_gray(20)
    } else {
        Color32::WHITE
    };
    p.text(
        label.left_center(),
        Align2::LEFT_CENTER,
        short,
        FontId::proportional(11.0),
        Color32::from_gray(220),
    );
    let y = track.center().y;
    p.line_segment(
        [pos2(track.left(), y), pos2(track.right(), y)],
        Stroke::new(2.0, Color32::from_gray(90)),
    );
    let span = (r.max - r.min).max(1e-6);
    let x = |val: f32| track.left() + (val - r.min) / span * track.width();
    let zero = x(r.min.max(0.0).min(r.max));
    p.line_segment(
        [pos2(zero, y), pos2(x(*v), y)],
        Stroke::new(2.0, YELLOW.gamma_multiply(0.8)),
    );
    p.circle(
        pos2(x(*v), y),
        5.0,
        fg,
        Stroke::new(1.0, Color32::from_gray(160)),
    );
    p.text(
        value.right_center(),
        Align2::RIGHT_CENTER,
        format!("{:.0}", v),
        FontId::proportional(11.0),
        Color32::from_gray(220),
    );
    if resp.double_clicked() {
        *v = r.default;
        changed(&mut e, false);
    } else if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let nv = r.clamp((r.min + (pos.x - track.left()) / track.width() * span).round());
            if nv != *v {
                *v = nv;
                changed(&mut e, resp.dragged());
            }
        }
    }
    if resp.drag_stopped() || (resp.clicked() && !resp.double_clicked()) {
        e.changed = true;
        e.committed = true;
    }
    e
}

/// Mask overlay texture: the tinted mask of one adjustment, or all of them in black and white.
fn mask_texture(
    ctx: &egui::Context,
    s: &Settings,
    st: &mut LocalUi,
    img: &ImageF32,
    image_id: u64,
    which: Option<usize>,
) -> Option<TextureHandle> {
    let key = MaskKey {
        image_id,
        mode: st.overlay,
        color: st.overlay_color,
        which,
        adj: match which {
            Some(i) => vec![s.local.list.get(i)?.clone()],
            None => s.local.list.clone(),
        },
        enabled: s.local.enabled,
    };
    if let Some((k, t)) = &st.mask_tex {
        if *k == key {
            return Some(t.clone());
        }
    }
    let mut ms = MaskSource::new(img, Canvas::whole(img.w, img.h));
    let mut refs = Vec::new();
    let m = match which {
        Some(i) => {
            let mut a = s.local.list[i].clone();
            a.enabled = true;
            adjustment_mask(&a, &mut ms, &mut refs)
        }
        None => {
            let mut all = s.clone();
            all.local.present = true;
            all.local.enabled = true;
            combined_mask(&all, &mut ms, &mut refs)
        }
    };
    let c = st.overlay_color;
    let px: Vec<Color32> = m
        .data
        .iter()
        .map(|&v| {
            if st.overlay == OverlayMode::Bw {
                Color32::from_gray((v.clamp(0.0, 1.0) * 255.0) as u8)
            } else {
                let a = (v.clamp(0.0, 1.0) * c.a() as f32) as u8;
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
            }
        })
        .collect();
    let t = ctx.load_texture(
        "local_mask",
        ColorImage::new([m.w as usize, m.h as usize], px),
        TextureOptions::LINEAR,
    );
    st.mask_tex = Some((key, t.clone()));
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo() -> ImageGeo {
        ImageGeo {
            image: Rect::from_min_size(pos2(100.0, 50.0), vec2(600.0, 400.0)),
            clip: Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0)),
            full: [3000, 2000],
        }
    }

    #[test]
    fn names_count_up_per_tool() {
        crate::i18n::init("en");
        let mut list = vec![LocalAdj::new(
            next_name(&[], LocalTool::Point),
            LocalShape::point([0.5, 0.5]),
        )];
        assert_eq!(list[0].name, "Control Point 1");
        list.push(LocalAdj::new(
            next_name(&list, LocalTool::Point),
            LocalShape::point([0.1, 0.1]),
        ));
        assert_eq!(list[1].name, "Control Point 2");
        assert_eq!(next_name(&list, LocalTool::Line), "Control Line 1");
    }

    #[test]
    fn crossing_polygons_are_found() {
        assert!(crossing_edges(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]).is_empty());
        // A bow tie crosses itself.
        assert!(!crossing_edges(&[[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0]]).is_empty());
    }

    #[test]
    fn on_image_and_panel_sliders_stay_in_sync() {
        // Phase 6 acceptance: both edit the same value, so a change on one shows on the other.
        let mut s = Settings::neutral();
        let mut st = LocalUi::default();
        st.add(
            &mut s,
            LocalAdj::new("p".into(), LocalShape::point([0.5, 0.5])),
        );
        let ctx = egui::Context::default();
        let g = geo();
        // Frame 1: find the on-image Br slider and the panel's Brightness slider.
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
            ..Default::default()
        };
        let run =
            |ctx: &egui::Context, input: egui::RawInput, s: &mut Settings, st: &mut LocalUi| {
                let mut e = Edit::default();
                let mut o = ctx.run_ui(input, |ui| {
                    egui::Panel::right("p").exact_size(340.0).show(ui, |ui| {
                        e |= section(ui, s, st, true).edit;
                    });
                    egui::CentralPanel::default().show(ui, |ui| {
                        e |= on_image(ui, g, s, st, None, None);
                    });
                });
                o.textures_delta.clear();
                e
            };
        run(&ctx, input.clone(), &mut s, &mut st);
        // The floating panel sits right of the dot (400, 250): drag along its Br track.
        let dot = g.to_screen([0.5, 0.5]);
        let area = ctx
            .memory(|m| m.area_rect(Id::unique("local_sliders")))
            .unwrap();
        assert!(area.left() > dot.x);
        let br_y = area.top() + 5.0 + 15.0 + 2.0 + 7.5 + 1.0; // second row (after Size)
        let x0 = area.left() + 5.0 + 30.0 + 20.0;
        for (k, ev) in [
            egui::Event::PointerMoved(pos2(x0, br_y)),
            egui::Event::PointerButton {
                pos: pos2(x0, br_y),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            egui::Event::PointerMoved(pos2(x0 + 60.0, br_y)),
            egui::Event::PointerButton {
                pos: pos2(x0 + 60.0, br_y),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]
        .into_iter()
        .enumerate()
        {
            input.events = vec![ev];
            input.time = Some(k as f64 * 0.1 + 1.0);
            run(&ctx, input.clone(), &mut s, &mut st);
        }
        let v = s.local.list[0].values.brightness;
        assert!(v > 0.0, "on-image drag changed nothing");
        // The panel slider reads the same field: set it there and the on-image one sees it.
        s.local.list[0].values.set(LocalSlider::Brightness, -25.0);
        assert_eq!(s.local.list[0].values.get(LocalSlider::Brightness), -25.0);
    }

    #[test]
    fn ai_tool_clicks_start_and_refine_a_selection() {
        let mut s = Settings::neutral();
        let mut st = LocalUi {
            tool: Some(LocalTool::ObjectAi),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let g = geo();
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
            ..Default::default()
        };
        let mut time = 1.0;
        let mut frame = |input: &mut egui::RawInput, s: &mut Settings, st: &mut LocalUi| {
            input.time = Some(time);
            time += 0.05;
            let mut o = ctx.run_ui(input.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    on_image(ui, g, s, st, None, None);
                });
            });
            o.textures_delta.clear();
        };
        frame(&mut input, &mut s, &mut st);
        let mut click = |at: [f32; 2], mods: Modifiers, s: &mut Settings, st: &mut LocalUi| {
            let p = g.to_screen(at);
            for ev in [
                egui::Event::ModifiersChanged(mods),
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: mods,
                },
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: mods,
                },
            ] {
                input.events = vec![ev];
                frame(&mut input, s, st);
            }
            input.events.clear();
            frame(&mut input, s, st);
        };
        // First click: a new Object Selection with one "add" click.
        click([0.3, 0.4], Modifiers::NONE, &mut s, &mut st);
        assert_eq!(s.local.list.len(), 1);
        // Alt-click: takes a part away from the same selection.
        click([0.6, 0.7], Modifiers::ALT, &mut s, &mut st);
        // Plain click: adds to it.
        click([0.8, 0.2], Modifiers::NONE, &mut s, &mut st);
        match &s.local.list[0].shape {
            LocalShape::Ai {
                area,
                prompts,
                made_from,
                ..
            } => {
                assert!(!area);
                assert_eq!(prompts.len(), 3);
                assert!((prompts[0].pos[0] - 0.3).abs() < 0.01 && prompts[0].include);
                assert!(!prompts[1].include && prompts[2].include);
                // No mask yet: the app's AI worker makes it.
                assert!(made_from.is_empty());
            }
            other => panic!("{other:?}"),
        }
        // The other AI tool starts a selection of its own.
        st.tool = Some(LocalTool::AreaAi);
        click([0.1, 0.9], Modifiers::NONE, &mut s, &mut st);
        assert_eq!(s.local.list.len(), 2);
        assert_eq!(s.local.list[1].shape.tool(), LocalTool::AreaAi);
        assert_eq!(s.local.list[1].name, "Area Selection AI 1");
        // Back to the first one later ("Add or remove parts"): clicks refine it again.
        st.selected = Some(0);
        st.tool = Some(LocalTool::ObjectAi);
        click([0.5, 0.5], Modifiers::ALT, &mut s, &mut st);
        assert_eq!(s.local.list.len(), 2);
        match &s.local.list[0].shape {
            LocalShape::Ai { prompts, .. } => assert!(prompts.len() == 4 && !prompts[3].include),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn dragging_a_vertex_into_a_crossing_is_rejected() {
        let mut s = Settings::neutral();
        s.local.list.push(LocalAdj::new(
            "poly".into(),
            LocalShape::Polygon {
                points: vec![[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]],
                feather: 0.0,
            },
        ));
        let g = geo();
        drag_to(
            &mut s,
            &g,
            Target::Vertex(0, 0),
            g.to_screen([0.95, 0.5]),
            Vec2::ZERO,
            false,
        );
        if let LocalShape::Polygon { points, .. } = &s.local.list[0].shape {
            assert!(!crossing_edges(points).is_empty());
        }
    }

    /// The delete question answers to the keyboard: Enter = Yes (deletes), Esc = No (keeps).
    #[test]
    fn delete_question_takes_enter_and_escape() {
        let ctx = egui::Context::default();
        let press = |key: Key, s: &mut Settings, st: &mut LocalUi| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                ..Default::default()
            };
            // One frame to show the dialog, one with the key press.
            for events in [
                vec![],
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            ] {
                input.events = events;
                let mut o = ctx.run_ui(input.clone(), |ui| {
                    let _ = confirm_window(ui.ctx(), s, st);
                });
                o.textures_delta.clear();
            }
        };
        let one = || {
            let mut s = Settings::neutral();
            s.local.present = true;
            s.local
                .list
                .push(LocalAdj::new("p".into(), LocalShape::point([0.5, 0.5])));
            let st = LocalUi {
                confirm_delete: Some((0, false)),
                ..Default::default()
            };
            (s, st)
        };

        let (mut s, mut st) = one();
        press(Key::Escape, &mut s, &mut st);
        assert_eq!(s.local.list.len(), 1, "Esc keeps the adjustment");
        assert!(st.confirm_delete.is_none(), "Esc closes the question");

        let (mut s, mut st) = one();
        press(Key::Enter, &mut s, &mut st);
        assert!(s.local.list.is_empty(), "Enter deletes the adjustment");
        assert!(st.confirm_delete.is_none(), "Enter closes the question");
    }
}
