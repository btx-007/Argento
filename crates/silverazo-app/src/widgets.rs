//! Custom widgets (BUILD_PLAN §9): the Silverazo slider, section headers, the curve editor and hue tracks.

use crate::i18n::tr;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, Mesh, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui,
};
use silverazo_core::filters::curves::CurveLut;
use silverazo_core::settings::{identity_curve, Range};

/// Keyboard for a dialog: `(enter, escape)` pressed this frame. Both keys are taken, so nothing behind
/// the dialog reacts. Enter is left alone while a text field is being typed in (its own Enter handling
/// applies there). Call it before drawing the dialog's buttons.
pub fn dialog_keys(ctx: &egui::Context) -> (bool, bool) {
    let typing = ctx.text_edit_focused();
    ctx.input_mut(|i| {
        let enter = !typing && i.consume_key(egui::Modifiers::NONE, Key::Enter);
        let esc = i.consume_key(egui::Modifiers::NONE, Key::Escape);
        (enter, esc)
    })
}

/// A dialog's default button: highlighted, and also pressed by Enter (`enter` from [`dialog_keys`]).
pub fn default_button(ui: &mut Ui, text: &str, enter: bool) -> bool {
    default_button_enabled(ui, text, enter, true)
}

/// [`default_button`] that can be greyed out (then neither click nor Enter counts).
pub fn default_button_enabled(ui: &mut Ui, text: &str, enter: bool, enabled: bool) -> bool {
    let r = ui
        .add_enabled(enabled, egui::Button::new(text).selected(true))
        .on_hover_text(tr("dialog.enter_hint"));
    enabled && (r.clicked() || enter)
}

/// A dialog's cancel button: also pressed by Escape (`esc` from [`dialog_keys`]).
pub fn cancel_button(ui: &mut Ui, text: &str, esc: bool) -> bool {
    let r = ui.button(text).on_hover_text(tr("dialog.esc_hint"));
    r.clicked() || esc
}

/// Result of an editing widget this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Edit {
    /// The value changed (render a preview).
    pub changed: bool,
    /// A finished change: drag released, click, key, reset or typed value (one undo step).
    pub committed: bool,
    /// The pointer is dragging this widget (preview at low resolution).
    pub dragging: bool,
}

impl Edit {
    pub fn merge(&mut self, o: Edit) {
        self.changed |= o.changed;
        self.committed |= o.committed;
        self.dragging |= o.dragging;
    }
}

impl std::ops::BitOrAssign for Edit {
    fn bitor_assign(&mut self, o: Edit) {
        self.merge(o);
    }
}

/// Track decoration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    Plain,
    /// Rainbow hue gradient (for hue sliders, 0..360).
    Hue,
}

/// A slider description.
#[derive(Clone, Copy)]
pub struct Slider<'a> {
    pub label: &'a str,
    pub range: Range,
    pub unit: &'a str,
    pub decimals: usize,
    pub step: f32,
    pub swatch: Option<Color32>,
    pub track: Track,
}

impl<'a> Slider<'a> {
    /// A percentage slider with whole steps.
    pub fn pct(label: &'a str, range: Range) -> Self {
        Self {
            label,
            range,
            unit: " %",
            decimals: 0,
            step: 1.0,
            swatch: None,
            track: Track::Plain,
        }
    }
    pub fn unit(mut self, unit: &'a str) -> Self {
        self.unit = unit;
        self
    }
    pub fn decimals(mut self, decimals: usize, step: f32) -> Self {
        self.decimals = decimals;
        self.step = step;
        self
    }
    pub fn swatch(mut self, c: Color32) -> Self {
        self.swatch = Some(c);
        self
    }
    pub fn hue(mut self) -> Self {
        self.track = Track::Hue;
        self.unit = "°";
        self
    }

    /// Shows the slider. Behaviour (§9): label left, value right, centre-zero fill for bipolar ranges,
    /// double-click resets, click the value to type, ↑/↓ ±1 step, Shift ±10, PageUp/PageDown max/min.
    pub fn show(self, ui: &mut Ui, value: &mut f32) -> Edit {
        let mut e = Edit::default();
        let r = self.range;
        let h = 20.0;
        let full = ui.available_width();
        let (row, _) = ui.allocate_exact_size(vec2(full, h), Sense::hover());
        let label_w = 112.0;
        let value_w = 54.0;
        let mut label_rect = Rect::from_min_size(row.min, vec2(label_w, h));
        let track_rect = Rect::from_min_max(
            pos2(row.min.x + label_w + 4.0, row.min.y),
            pos2(row.max.x - value_w - 6.0, row.max.y),
        );
        let value_rect = Rect::from_min_max(pos2(row.max.x - value_w, row.min.y), row.max);
        let id = ui.scope_id().with(("slider", self.label));

        // Label (with optional colour swatch); double-click resets too.
        let painter = ui.painter_at(row);
        if let Some(c) = self.swatch {
            let sw =
                Rect::from_center_size(label_rect.left_center() + vec2(6.0, 0.0), vec2(10.0, 10.0));
            painter.rect_filled(sw, 2.0, c);
            label_rect.min.x += 16.0;
        }
        let label_resp = ui.interact(label_rect, id.with("label"), Sense::click());
        painter.text(
            label_rect.left_center(),
            Align2::LEFT_CENTER,
            self.label,
            FontId::proportional(13.5),
            ui.visuals().text_color(),
        );

        // Track.
        let resp = ui.interact(track_rect, id.with("track"), Sense::click_and_drag());
        let span = (r.max - r.min).max(1e-6);
        let to_x = |v: f32| track_rect.left() + (v - r.min) / span * track_rect.width();
        let line_y = track_rect.center().y;
        let v = ui.visuals();
        let line = Rect::from_min_max(
            pos2(track_rect.left(), line_y - 2.0),
            pos2(track_rect.right(), line_y + 2.0),
        );
        match self.track {
            Track::Plain => {
                painter.rect_filled(line, 2.0, v.widgets.inactive.bg_fill);
                let zero = if r.min < 0.0 && r.max > 0.0 {
                    0.0
                } else {
                    r.min
                };
                let (a, b) = (to_x(zero), to_x(*value));
                let fill =
                    Rect::from_min_max(pos2(a.min(b), line.top()), pos2(a.max(b), line.bottom()));
                painter.rect_filled(fill, 2.0, v.selection.bg_fill);
                if r.min < 0.0 && r.max > 0.0 {
                    let cx = to_x(0.0);
                    painter.line_segment(
                        [pos2(cx, line_y - 5.0), pos2(cx, line_y + 5.0)],
                        Stroke::new(1.0, v.weak_text_color()),
                    );
                }
            }
            Track::Hue => paint_hue_track(&painter, line.expand2(vec2(0.0, 1.5))),
        }
        let knob = pos2(to_x(*value), line_y);
        let knob_color = if resp.hovered() || resp.dragged() {
            v.widgets.hovered.fg_stroke.color
        } else {
            v.widgets.inactive.fg_stroke.color
        };
        painter.circle(
            knob,
            6.0,
            v.widgets.inactive.bg_fill,
            Stroke::new(2.0, knob_color),
        );

        let snap = |x: f32| {
            let t = ((x - track_rect.left()) / track_rect.width()).clamp(0.0, 1.0);
            let raw = r.min + t * span;
            ((raw / self.step).round() * self.step).clamp(r.min, r.max)
        };
        if resp.dragged() || resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let nv = snap(p.x);
                if nv != *value {
                    *value = nv;
                    e.changed = true;
                }
            }
        }
        e.dragging = resp.dragged();
        if resp.drag_stopped() || resp.clicked() {
            e.committed = true;
        }
        if resp.double_clicked() || label_resp.double_clicked() {
            *value = r.default;
            e.changed = true;
            e.committed = true;
        }

        // Keys while the pointer is over the slider.
        if resp.hovered() || label_resp.hovered() {
            let delta = ui.input_mut(|i| {
                let mut d: Option<f32> = None;
                for (key, dir) in [(Key::ArrowUp, 1.0), (Key::ArrowDown, -1.0)] {
                    if i.consume_key(egui::Modifiers::SHIFT, key) {
                        d = Some(dir * 10.0);
                    } else if i.consume_key(egui::Modifiers::NONE, key) {
                        d = Some(dir);
                    }
                }
                if i.consume_key(egui::Modifiers::NONE, Key::PageUp) {
                    d = Some(f32::INFINITY);
                }
                if i.consume_key(egui::Modifiers::NONE, Key::PageDown) {
                    d = Some(f32::NEG_INFINITY);
                }
                d
            });
            if let Some(d) = delta {
                let nv = if d.is_infinite() {
                    if d > 0.0 {
                        r.max
                    } else {
                        r.min
                    }
                } else {
                    (*value + d * self.step).clamp(r.min, r.max)
                };
                if nv != *value {
                    *value = nv;
                    e.changed = true;
                    e.committed = true;
                }
            }
        }

        // Value: click to type.
        let edit_id = id.with("edit");
        let mut text: Option<String> = ui.data(|d| d.get_temp(edit_id));
        if let Some(t) = text.as_mut() {
            let out = ui.put(
                value_rect,
                egui::TextEdit::singleline(t)
                    .align(egui::Align2::RIGHT_CENTER)
                    .font(FontId::proportional(13.0)),
            );
            if !out.has_focus() && !out.lost_focus() {
                out.request_focus();
            }
            let done = out.lost_focus();
            if done {
                if let Ok(nv) = t
                    .trim()
                    .trim_end_matches(['%', '°', '×'])
                    .trim()
                    .parse::<f32>()
                {
                    let nv = nv.clamp(r.min, r.max);
                    if nv != *value {
                        *value = nv;
                        e.changed = true;
                        e.committed = true;
                    }
                }
                ui.data_mut(|d| d.remove::<String>(edit_id));
            } else {
                let t = t.clone();
                ui.data_mut(|d| d.insert_temp(edit_id, t));
            }
        } else {
            let vr = ui.interact(value_rect, edit_id.with("click"), Sense::click());
            let txt = format!("{:.*}{}", self.decimals, *value, self.unit);
            painter.text(
                value_rect.right_center(),
                Align2::RIGHT_CENTER,
                txt,
                FontId::proportional(13.0),
                if vr.hovered() {
                    v.strong_text_color()
                } else {
                    v.text_color()
                },
            );
            if vr.clicked() {
                ui.data_mut(|d| d.insert_temp(edit_id, format!("{:.*}", self.decimals, *value)));
            }
            vr.on_hover_text(tr("slider.type_hint"));
        }
        resp.on_hover_text(tr("slider.hint"));
        e
    }
}

/// Paints a rainbow hue gradient (0°..360°) into `rect`.
pub fn paint_hue_track(painter: &egui::Painter, rect: Rect) {
    let mut mesh = Mesh::default();
    let n = 36;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let x = rect.left() + t * rect.width();
        let c = hue_color(t * 360.0);
        mesh.colored_vertex(pos2(x, rect.top()), c);
        mesh.colored_vertex(pos2(x, rect.bottom()), c);
        if i > 0 {
            let k = (2 * i) as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Fully saturated colour of a hue in degrees.
pub fn hue_color(h: f32) -> Color32 {
    let [r, g, b] = silverazo_core::filters::toning::hue_srgb(h);
    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// Section frame with header: on/off switch, title, optional eye, reset arrow, close X, collapse chevron.
pub struct Section<'a> {
    pub id: &'a str,
    pub title: &'a str,
    /// `Some(&mut hide_global)` shows the eye icon.
    pub eye: Option<&'a mut bool>,
    pub closable: bool,
}

/// What the header buttons asked for.
#[derive(Default)]
pub struct SectionOut {
    pub edit: Edit,
    pub reset: bool,
    pub close: bool,
}

impl Section<'_> {
    pub fn show(
        self,
        ui: &mut Ui,
        enabled: &mut bool,
        body: impl FnOnce(&mut Ui) -> Edit,
    ) -> SectionOut {
        let mut out = SectionOut::default();
        let id = Id::unique(("section", self.id));
        let mut state =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
        let frame = egui::Frame::group(ui.style()).inner_margin(6.0);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                state.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
                if toggle_switch(ui, enabled).clicked() {
                    out.edit.changed = true;
                    out.edit.committed = true;
                }
                let title = ui.add(
                    egui::Label::new(egui::RichText::new(self.title).strong().size(14.5))
                        .sense(Sense::click()),
                );
                if title.clicked() {
                    state.toggle(ui);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.closable
                        && ui
                            .small_button("✕")
                            .on_hover_text(tr("section.close"))
                            .clicked()
                    {
                        out.close = true;
                    }
                    if ui
                        .small_button("⟲")
                        .on_hover_text(tr("section.reset"))
                        .clicked()
                    {
                        out.reset = true;
                    }
                    if let Some(hide) = self.eye {
                        let icon = if *hide { "◌" } else { "👁" };
                        if ui
                            .small_button(icon)
                            .on_hover_text(tr("section.hide_global"))
                            .clicked()
                        {
                            *hide = !*hide;
                            out.edit.changed = true;
                            out.edit.committed = true;
                        }
                    }
                });
            });
            state.show_body_unindented(ui, |ui| {
                ui.add_space(2.0);
                ui.add_enabled_ui(*enabled, |ui| {
                    out.edit |= body(ui);
                });
            });
            state.store(ui.ctx());
        });
        ui.add_space(4.0);
        out
    }
}

/// A small iOS-style on/off switch.
pub fn toggle_switch(ui: &mut Ui, on: &mut bool) -> Response {
    let size = vec2(28.0, 15.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let v = ui.visuals();
    let bg = if *on {
        v.selection.bg_fill
    } else {
        v.widgets.inactive.bg_fill
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), bg);
    let x = egui::lerp(rect.left() + 7.5..=rect.right() - 7.5, t);
    p.circle_filled(
        pos2(x, rect.center().y),
        5.5,
        v.widgets.active.fg_stroke.color,
    );
    resp.on_hover_text(tr("section.switch"))
}

/// A collapsible sub-group inside a section (Brightness, Contrast, …).
pub fn group(ui: &mut Ui, id: &str, title: &str, body: impl FnOnce(&mut Ui) -> Edit) -> Edit {
    let mut e = Edit::default();
    egui::CollapsingHeader::new(egui::RichText::new(title).italics())
        .id_salt(id)
        .default_open(true)
        .show(ui, |ui| e = body(ui));
    e
}

/// Curve editor (§6.5): points on a 0..1 square over the channel histogram. Click empty space to add a
/// point, drag to move, double-click a point to remove it (removing the last inner point resets to 45°).
pub fn curve_editor(
    ui: &mut Ui,
    id: &str,
    points: &mut Vec<[f32; 2]>,
    hist: Option<&[u32]>,
    color: Color32,
) -> Edit {
    let mut e = Edit::default();
    if points.len() < 2 {
        *points = identity_curve();
    }
    let w = ui.available_width().min(300.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, w * 0.62), Sense::click_and_drag());
    let rect = rect.shrink(4.0);
    let p = ui.painter_at(rect.expand(4.0));
    let v = ui.visuals();
    p.rect_filled(rect, 2.0, v.extreme_bg_color);
    for i in 1..4 {
        let t = i as f32 / 4.0;
        let s = Stroke::new(1.0, v.faint_bg_color);
        p.line_segment(
            [
                pos2(rect.left() + t * rect.width(), rect.top()),
                pos2(rect.left() + t * rect.width(), rect.bottom()),
            ],
            s,
        );
        p.line_segment(
            [
                pos2(rect.left(), rect.top() + t * rect.height()),
                pos2(rect.right(), rect.top() + t * rect.height()),
            ],
            s,
        );
    }
    if let Some(h) = hist {
        paint_histogram(&p, rect, h, Color32::from_gray(90));
    }
    let to_screen = |q: [f32; 2]| {
        pos2(
            rect.left() + q[0] * rect.width(),
            rect.bottom() - q[1] * rect.height(),
        )
    };
    let to_curve = |s: Pos2| {
        [
            ((s.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
            ((rect.bottom() - s.y) / rect.height()).clamp(0.0, 1.0),
        ]
    };
    // Curve.
    let lut = CurveLut::new(points);
    let line: Vec<Pos2> = (0..=96)
        .map(|i| {
            let x = i as f32 / 96.0;
            to_screen([x, lut.eval(x)])
        })
        .collect();
    p.add(Shape::line(line, Stroke::new(2.0, color)));
    for q in points.iter() {
        p.circle(
            to_screen(*q),
            4.0,
            v.extreme_bg_color,
            Stroke::new(1.5, color),
        );
    }

    let drag_id = Id::unique(("curve_drag", id));
    let nearest = |pos: Pos2, pts: &[[f32; 2]]| {
        pts.iter()
            .enumerate()
            .map(|(i, q)| (i, to_screen(*q).distance(pos)))
            .filter(|(_, d)| *d < 9.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    if resp.double_clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(i) = nearest(pos, points) {
                if i != 0 && i != points.len() - 1 {
                    points.remove(i);
                    if points.len() <= 2 {
                        *points = identity_curve();
                    }
                    e.changed = true;
                    e.committed = true;
                }
            }
        }
    } else if resp.drag_started() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let idx = match nearest(pos, points) {
                Some(i) => i,
                None => {
                    let q = to_curve(pos);
                    let at = points
                        .iter()
                        .position(|o| o[0] > q[0])
                        .unwrap_or(points.len() - 1);
                    if at == 0 {
                        0
                    } else {
                        points.insert(at, q);
                        e.changed = true;
                        if resp.clicked() {
                            e.committed = true;
                        }
                        at
                    }
                }
            };
            ui.data_mut(|d| d.insert_temp(drag_id, idx));
        }
    }
    if resp.dragged() {
        if let (Some(i), Some(pos)) = (
            ui.data(|d| d.get_temp::<usize>(drag_id)),
            resp.interact_pointer_pos(),
        ) {
            if i < points.len() {
                let mut q = to_curve(pos);
                let last = points.len() - 1;
                // End points keep their x; inner points stay between their neighbours.
                if i == 0 {
                    q[0] = points[0][0];
                } else if i == last {
                    q[0] = points[last][0];
                } else {
                    q[0] = q[0].clamp(points[i - 1][0] + 0.01, points[i + 1][0] - 0.01);
                }
                if points[i] != q {
                    points[i] = q;
                    e.changed = true;
                }
            }
        }
        e.dragging = true;
    }
    if resp.drag_stopped() {
        e.committed = true;
        ui.data_mut(|d| d.remove::<usize>(drag_id));
    }
    resp.on_hover_text(tr("curve.hint"));
    e
}

/// Filled histogram (log-ish scaled) inside `rect`.
pub fn paint_histogram(p: &egui::Painter, rect: Rect, h: &[u32], color: Color32) {
    let max = h
        .iter()
        .skip(1)
        .take(254)
        .copied()
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let n = h.len().max(1) as f32;
    let bw = rect.width() / n;
    for (i, &c) in h.iter().enumerate() {
        if c == 0 {
            continue;
        }
        let t = ((c as f32 / max).min(1.0)).sqrt();
        let x = rect.left() + i as f32 * bw;
        p.rect_filled(
            Rect::from_min_max(
                pos2(x, rect.bottom() - t * rect.height()),
                pos2(x + bw + 0.5, rect.bottom()),
            ),
            0.0,
            color,
        );
    }
}

/// Outline for a selected rectangle.
pub fn outline(p: &egui::Painter, r: Rect, c: Color32) {
    p.rect_stroke(r, 0.0, Stroke::new(1.5, c), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput};
    use silverazo_core::settings::SENSITIVITY_RANGE;

    /// Runs one frame with `events` and a slider bound to `value`; returns the slider's edit result.
    fn frame(ctx: &egui::Context, value: &mut f32, events: Vec<Event>, time: f64) -> Edit {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 100.0))),
            events,
            time: Some(time),
            ..Default::default()
        };
        let mut e = Edit::default();
        let mut out = ctx.run_ui(input, |ui| {
            e = Slider::pct("Test", SENSITIVITY_RANGE).show(ui, value);
        });
        out.textures_delta.clear(); // no renderer in tests
        e
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn click_sets_and_double_click_resets() {
        let ctx = egui::Context::default();
        let mut v = 0.0;
        let mut t = 0.0;
        let mut step = |v: &mut f32, ev: Vec<Event>| {
            t += 0.05;
            frame(&ctx, v, ev, t)
        };
        step(&mut v, vec![]); // lay out
                              // The track spans roughly x = 124..334 in a 400 px row; click near its right end.
        let p = pos2(320.0, 10.0);
        step(&mut v, vec![Event::PointerMoved(p)]);
        step(&mut v, vec![press(p, true)]);
        let e = step(&mut v, vec![press(p, false)]);
        assert!(v > 50.0, "click should move the value right, got {v}");
        assert!(e.changed && e.committed);
        // Second click shortly after: a double-click resets to the default.
        step(&mut v, vec![press(p, true)]);
        let e = step(&mut v, vec![press(p, false)]);
        assert_eq!(v, SENSITIVITY_RANGE.default);
        assert!(e.committed);
    }

    #[test]
    fn arrow_keys_step_while_hovered() {
        let ctx = egui::Context::default();
        let mut v = 0.0;
        let p = pos2(200.0, 10.0);
        frame(&ctx, &mut v, vec![], 0.0);
        frame(&ctx, &mut v, vec![Event::PointerMoved(p)], 0.1);
        let key = |k, shift: bool| Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: if shift {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            },
        };
        frame(&ctx, &mut v, vec![key(Key::ArrowUp, false)], 0.2);
        assert_eq!(v, 1.0);
        frame(&ctx, &mut v, vec![key(Key::ArrowDown, true)], 0.3);
        assert_eq!(v, -9.0);
        frame(&ctx, &mut v, vec![key(Key::PageUp, false)], 0.4);
        assert_eq!(v, SENSITIVITY_RANGE.max);
    }
}
