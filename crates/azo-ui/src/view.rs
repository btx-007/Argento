//! The image view (BUILD_PLAN §9): zoom (Fit / Fill / 1:1 / any percent, wheel at the cursor), pan
//! (drag, Space = hand), compare modes (quick compare, split with draggable divider, side by side with
//! synchronised zoom and pan), the floating navigator, overlays and the info line.
//!
//! Coordinates: `zoom` = physical screen pixels per full-resolution image pixel (1.0 = 1:1);
//! `center` = the full-resolution image point shown at the centre of each pane.

use crate::i18n::tr;
use azo_core::image::Region;
use egui::{
    pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, Vec2,
};
use serde::{Deserialize, Serialize};

/// How the view shows the before/after comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CompareMode {
    #[default]
    Single,
    Split,
    Side,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomMode {
    Fit,
    Fill,
    Custom,
}

/// Zoom steps of the zoom menu, in percent.
pub const ZOOM_STEPS: [f32; 12] = [
    10.0, 25.0, 33.0, 50.0, 66.0, 100.0, 150.0, 200.0, 300.0, 400.0, 800.0, 1600.0,
];

pub struct View {
    pub mode: ZoomMode,
    pub zoom: f32,
    pub center: Vec2,
    pub compare: CompareMode,
    /// Divider position 0..1 in split mode.
    pub split: f32,
    /// Split: vertical divider (before left) or horizontal (before top).
    pub split_vertical: bool,
    /// Side by side: left/right (true) or top/bottom (false).
    pub side_lr: bool,
    /// Next click on the image sets the vignette centre.
    pub placing_center: bool,
    /// Physical pixels per point, from the last frame.
    pub ppp: f32,
    /// Size of one pane in points, from the last frame.
    pub pane: Vec2,
    image: Vec2,
}

impl View {
    pub fn new(compare: CompareMode, zoom: ZoomPref) -> Self {
        let mut v = Self {
            mode: ZoomMode::Fit,
            zoom: 1.0,
            center: Vec2::ZERO,
            compare,
            split: 0.5,
            split_vertical: true,
            side_lr: true,
            placing_center: false,
            ppp: 1.0,
            pane: vec2(800.0, 600.0),
            image: Vec2::ZERO,
        };
        v.apply_pref(zoom);
        v
    }

    pub fn apply_pref(&mut self, z: ZoomPref) {
        match z {
            ZoomPref::Fill => self.mode = ZoomMode::Fill,
            ZoomPref::Percent(p) => {
                self.mode = ZoomMode::Custom;
                self.zoom = p as f32 / 100.0;
            }
            _ => self.mode = ZoomMode::Fit,
        }
    }

    /// The zoom as a preference value (to remember "last used").
    pub fn as_pref(&self) -> ZoomPref {
        match self.mode {
            ZoomMode::Fit => ZoomPref::Fit,
            ZoomMode::Fill => ZoomPref::Fill,
            ZoomMode::Custom => ZoomPref::Percent((self.zoom * 100.0).round() as u32),
        }
    }

    /// A new image: centre it and keep the zoom mode.
    pub fn reset_for(&mut self, w: u32, h: u32) {
        self.image = vec2(w as f32, h as f32);
        self.center = self.image / 2.0;
    }

    pub fn fit_zoom(&self) -> f32 {
        if self.image.x <= 0.0 {
            return 1.0;
        }
        (self.pane.x / self.image.x).min(self.pane.y / self.image.y) * self.ppp
    }

    fn fill_zoom(&self) -> f32 {
        if self.image.x <= 0.0 {
            return 1.0;
        }
        (self.pane.x / self.image.x).max(self.pane.y / self.image.y) * self.ppp
    }

    pub fn set_fit(&mut self) {
        self.mode = ZoomMode::Fit;
        self.center = self.image / 2.0;
    }

    pub fn set_fill(&mut self) {
        self.mode = ZoomMode::Fill;
        self.center = self.image / 2.0;
    }

    /// Sets a zoom in percent, keeping the centre.
    pub fn set_percent(&mut self, p: f32) {
        self.mode = ZoomMode::Custom;
        self.zoom = (p / 100.0).clamp(0.02, 16.0);
    }

    pub fn percent(&self) -> f32 {
        self.zoom * 100.0
    }

    /// Next/previous zoom step (Ctrl +/−).
    pub fn step(&mut self, up: bool) {
        let p = self.percent();
        let next = if up {
            ZOOM_STEPS.iter().copied().find(|s| *s > p * 1.01)
        } else {
            ZOOM_STEPS.iter().rev().copied().find(|s| *s < p * 0.99)
        };
        if let Some(n) = next {
            self.set_percent(n);
        }
    }

    /// Points per full-resolution pixel.
    fn s(&self) -> f32 {
        self.zoom / self.ppp
    }

    fn update_zoom(&mut self) {
        match self.mode {
            ZoomMode::Fit => {
                self.zoom = self.fit_zoom();
                self.center = self.image / 2.0;
            }
            ZoomMode::Fill => {
                self.zoom = self.fill_zoom();
                self.center = self.image / 2.0;
            }
            ZoomMode::Custom => {}
        }
        self.clamp_center();
    }

    fn clamp_center(&mut self) {
        let s = self.s();
        // A pane with no size (tiny or hidden window) gives zoom 0: keep the image centred instead
        // of dividing by zero (that crashed Silverazo when a photo arrived).
        if !(s.is_finite() && s > 0.0) {
            self.center = self.image / 2.0;
            return;
        }
        let half = self.pane / 2.0 / s;
        for (c, (img, h)) in [
            (&mut self.center.x, (self.image.x, half.x)),
            (&mut self.center.y, (self.image.y, half.y)),
        ] {
            *c = if img <= 2.0 * h {
                img / 2.0
            } else {
                c.clamp(h, img - h)
            };
        }
    }

    /// Screen rect of the whole image in a pane.
    pub fn image_rect(&self, pane: Rect) -> Rect {
        let s = self.s();
        Rect::from_min_size(pane.center() - self.center * s, self.image * s)
    }

    /// Full-resolution pixels visible in one pane.
    pub fn visible_region(&self) -> Region {
        let half = self.pane / 2.0 / self.s();
        let x0 = (self.center.x - half.x).max(0.0).floor();
        let y0 = (self.center.y - half.y).max(0.0).floor();
        let x1 = (self.center.x + half.x).min(self.image.x).ceil();
        let y1 = (self.center.y + half.y).min(self.image.y).ceil();
        Region {
            x: x0 as u32,
            y: y0 as u32,
            w: (x1 - x0).max(0.0) as u32,
            h: (y1 - y0).max(0.0) as u32,
        }
    }

    /// True when the image is larger than the pane (navigator shown, panning possible).
    pub fn zoomed_in(&self) -> bool {
        let shown = self.image * self.s();
        shown.x > self.pane.x + 1.0 || shown.y > self.pane.y + 1.0
    }
}

/// Textures and text the view draws.
pub struct Layers<'a> {
    pub after: Option<&'a TextureHandle>,
    pub before: &'a TextureHandle,
    /// Sharp 1:1 renders of a region: (after, before, region).
    pub tile: Option<(&'a TextureHandle, &'a TextureHandle, Region)>,
    pub overlay: Option<&'a TextureHandle>,
    /// Quick compare held: show only the reference.
    pub quick_before: bool,
    pub bg: Color32,
    /// Info line (file name, EXIF); the zoom is added. Empty = no info line (full-screen preview).
    pub info: String,
}

/// What happened in the view this frame.
#[derive(Default)]
pub struct ViewOut {
    /// Full-resolution image position under the pointer.
    pub hover: Option<Pos2>,
    /// A click (not a drag) on the image, in full-resolution coordinates.
    pub click: Option<Pos2>,
    /// The "after" image on screen: (visible pane part, whole-image rect). `None` while quick compare
    /// shows the reference.
    pub after: Option<(Rect, Rect)>,
}

const UV: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));

fn draw_image(
    p: &egui::Painter,
    v: &View,
    pane: Rect,
    main: &TextureHandle,
    tile: Option<(&TextureHandle, Region)>,
) {
    let ir = v.image_rect(pane);
    p.image(main.id(), ir, UV, Color32::WHITE);
    if let Some((t, r)) = tile {
        let s = v.s();
        let tr = Rect::from_min_size(
            ir.min + vec2(r.x as f32, r.y as f32) * s,
            vec2(r.w as f32, r.h as f32) * s,
        );
        p.image(t.id(), tr, UV, Color32::WHITE);
    }
}

fn label(p: &egui::Painter, at: Pos2, align: Align2, text: &str) {
    let galley = p.layout_no_wrap(
        text.to_string(),
        FontId::proportional(12.5),
        Color32::from_gray(230),
    );
    let rect = align.anchor_size(at, galley.size()).expand(4.0);
    p.rect_filled(rect, 3.0, Color32::from_black_alpha(150));
    p.galley(rect.min + vec2(4.0, 4.0), galley, Color32::WHITE);
}

pub fn show(ui: &mut Ui, v: &mut View, layers: Option<Layers>) -> ViewOut {
    let mut out = ViewOut::default();
    let rect = ui.available_rect_before_wrap();
    v.ppp = ui.ctx().pixels_per_point();
    let Some(l) = layers else {
        let resp = ui.allocate_rect(rect, Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, Color32::from_gray(38));
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tr("view.drop_here"),
            FontId::proportional(20.0),
            Color32::from_gray(140),
        );
        drop(resp);
        return out;
    };

    // Panes.
    let mode = if l.quick_before {
        CompareMode::Single
    } else {
        v.compare
    };
    let gap = 4.0;
    let panes: Vec<Rect> = match mode {
        CompareMode::Side if v.side_lr => {
            let w = (rect.width() - gap) / 2.0;
            vec![
                Rect::from_min_size(rect.min, vec2(w, rect.height())),
                Rect::from_min_size(rect.min + vec2(w + gap, 0.0), vec2(w, rect.height())),
            ]
        }
        CompareMode::Side => {
            let h = (rect.height() - gap) / 2.0;
            vec![
                Rect::from_min_size(rect.min, vec2(rect.width(), h)),
                Rect::from_min_size(rect.min + vec2(0.0, h + gap), vec2(rect.width(), h)),
            ]
        }
        _ => vec![rect],
    };
    v.pane = panes[0].size();
    v.update_zoom();

    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, l.bg);
    let after = l.after.unwrap_or(l.before);
    let tile_after = l.tile.map(|(a, _, r)| (a, r));
    let tile_before = l.tile.map(|(_, b, r)| (b, r));

    // Interaction on every pane (shared zoom and pan).
    let space = ui.input(|i| i.key_down(egui::Key::Space));
    for (i, pane) in panes.iter().enumerate() {
        let resp = ui.interact(
            *pane,
            ui.scope_id().with(("pane", i)),
            Sense::click_and_drag(),
        );
        let s = v.s();
        if let Some(pos) = resp.hover_pos() {
            let full = v.center + (pos - pane.center()) / s;
            if full.x >= 0.0 && full.y >= 0.0 && full.x < v.image.x && full.y < v.image.y {
                out.hover = Some(full.to_pos2());
            }
            let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.zoom_delta().ln() * 400.0);
            if scroll != 0.0 {
                let before = v.center + (pos - pane.center()) / s;
                v.mode = ZoomMode::Custom;
                v.zoom = (v.zoom * (scroll * 0.0015).exp()).clamp(0.02, 16.0);
                v.center = before - (pos - pane.center()) / v.s();
                v.clamp_center();
            }
        }
        if resp.dragged() {
            v.center -= resp.drag_delta() / v.s();
            if v.zoomed_in() {
                v.mode = ZoomMode::Custom;
            }
            v.clamp_center();
        }
        if resp.clicked() && !space {
            out.click = out.hover;
        }
        if resp.double_clicked() {
            if v.mode == ZoomMode::Fit {
                v.set_percent(100.0);
                if let Some(h) = out.hover {
                    v.center = h.to_vec2();
                }
            } else {
                v.set_fit();
            }
        }
        if space || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if v.placing_center && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
    }

    // Drawing.
    match mode {
        CompareMode::Single => {
            let pane = panes[0];
            let pp = ui.painter_at(pane);
            if l.quick_before {
                draw_image(&pp, v, pane, l.before, tile_before);
                label(
                    &pp,
                    pane.left_top() + vec2(10.0, 10.0),
                    Align2::LEFT_TOP,
                    tr("view.before"),
                );
            } else {
                draw_image(&pp, v, pane, after, tile_after);
                if let Some(o) = l.overlay {
                    pp.image(o.id(), v.image_rect(pane), UV, Color32::WHITE);
                }
                out.after = Some((pane, v.image_rect(pane)));
            }
        }
        CompareMode::Split => {
            let pane = panes[0];
            let (before_clip, after_clip, line) = if v.split_vertical {
                let x = pane.left() + v.split * pane.width();
                (
                    Rect::from_min_max(pane.min, pos2(x, pane.max.y)),
                    Rect::from_min_max(pos2(x, pane.min.y), pane.max),
                    [pos2(x, pane.top()), pos2(x, pane.bottom())],
                )
            } else {
                let y = pane.top() + v.split * pane.height();
                (
                    Rect::from_min_max(pane.min, pos2(pane.max.x, y)),
                    Rect::from_min_max(pos2(pane.min.x, y), pane.max),
                    [pos2(pane.left(), y), pos2(pane.right(), y)],
                )
            };
            draw_image(&ui.painter_at(before_clip), v, pane, l.before, tile_before);
            let ap = ui.painter_at(after_clip);
            draw_image(&ap, v, pane, after, tile_after);
            if let Some(o) = l.overlay {
                ap.image(o.id(), v.image_rect(pane), UV, Color32::WHITE);
            }
            out.after = Some((after_clip, v.image_rect(pane)));
            p.line_segment(line, Stroke::new(2.0, Color32::from_rgb(250, 210, 40)));
            label(
                &p,
                before_clip.left_top() + vec2(10.0, 10.0),
                Align2::LEFT_TOP,
                tr("view.before"),
            );
            label(
                &p,
                after_clip.right_top() + vec2(-10.0, 10.0),
                Align2::RIGHT_TOP,
                tr("view.after"),
            );
            // Divider: drag to move, the round button toggles the direction.
            let mid = pos2((line[0].x + line[1].x) / 2.0, (line[0].y + line[1].y) / 2.0);
            let handle_rect = if v.split_vertical {
                Rect::from_center_size(mid, vec2(10.0, pane.height()))
            } else {
                Rect::from_center_size(mid, vec2(pane.width(), 10.0))
            };
            let button = Rect::from_center_size(mid, vec2(26.0, 26.0));
            let b = ui.interact(button, ui.scope_id().with("split_dir"), Sense::click());
            p.circle(mid, 13.0, Color32::from_rgb(250, 210, 40), Stroke::NONE);
            p.text(
                mid,
                Align2::CENTER_CENTER,
                if v.split_vertical { "⇆" } else { "⇅" },
                FontId::proportional(15.0),
                Color32::BLACK,
            );
            if b.on_hover_text(tr("view.split_toggle")).clicked() {
                v.split_vertical = !v.split_vertical;
            }
            let h = ui.interact(
                handle_rect,
                ui.scope_id().with("split_handle"),
                Sense::drag(),
            );
            if h.hovered() || h.dragged() {
                ui.ctx().set_cursor_icon(if v.split_vertical {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::ResizeVertical
                });
            }
            if let Some(pos) = h.interact_pointer_pos().filter(|_| h.dragged()) {
                v.split = if v.split_vertical {
                    (pos.x - pane.left()) / pane.width()
                } else {
                    (pos.y - pane.top()) / pane.height()
                }
                .clamp(0.02, 0.98);
            }
        }
        CompareMode::Side => {
            draw_image(&ui.painter_at(panes[0]), v, panes[0], l.before, tile_before);
            let ap = ui.painter_at(panes[1]);
            draw_image(&ap, v, panes[1], after, tile_after);
            if let Some(o) = l.overlay {
                ap.image(o.id(), v.image_rect(panes[1]), UV, Color32::WHITE);
            }
            out.after = Some((panes[1], v.image_rect(panes[1])));
            label(
                &p,
                panes[0].left_top() + vec2(10.0, 10.0),
                Align2::LEFT_TOP,
                tr("view.before"),
            );
            label(
                &p,
                panes[1].left_top() + vec2(10.0, 10.0),
                Align2::LEFT_TOP,
                tr("view.after"),
            );
            let mid = if v.side_lr {
                pos2(panes[0].right() + gap / 2.0, rect.center().y)
            } else {
                pos2(rect.center().x, panes[0].bottom() + gap / 2.0)
            };
            let button = Rect::from_center_size(mid, vec2(26.0, 26.0));
            let b = ui.interact(button, ui.scope_id().with("side_dir"), Sense::click());
            p.circle(mid, 13.0, Color32::from_rgb(250, 210, 40), Stroke::NONE);
            p.text(
                mid,
                Align2::CENTER_CENTER,
                if v.side_lr { "⇅" } else { "⇆" },
                FontId::proportional(15.0),
                Color32::BLACK,
            );
            if b.on_hover_text(tr("view.side_toggle")).clicked() {
                v.side_lr = !v.side_lr;
            }
        }
    }

    // Navigator (top-right) when zoomed in: click or drag to move the visible frame.
    if v.zoomed_in() {
        let nw = 170.0;
        let nh = nw * v.image.y / v.image.x.max(1.0);
        let nav = Rect::from_min_size(rect.right_top() + vec2(-nw - 12.0, 12.0), vec2(nw, nh));
        p.rect_filled(nav.expand(3.0), 3.0, Color32::from_black_alpha(170));
        p.image(after.id(), nav, UV, Color32::WHITE);
        let r = v.visible_region();
        let k = nw / v.image.x;
        let frame = Rect::from_min_size(
            nav.min + vec2(r.x as f32, r.y as f32) * k,
            vec2(r.w as f32, r.h as f32) * k,
        );
        crate::widgets::outline(&p, frame, Color32::from_rgb(250, 210, 40));
        let nr = ui.interact(
            nav,
            ui.scope_id().with("navigator"),
            Sense::click_and_drag(),
        );
        if let Some(pos) = nr
            .interact_pointer_pos()
            .filter(|_| nr.dragged() || nr.clicked())
        {
            v.center = (pos - nav.min) / k;
            v.mode = ZoomMode::Custom;
            v.clamp_center();
        }
    }

    // Info line: file name + EXIF, zoom.
    if !l.info.is_empty() {
        label(
            &p,
            rect.left_bottom() + vec2(10.0, -10.0),
            Align2::LEFT_BOTTOM,
            &format!("{}   ·   {:.0} %", l.info, v.percent()),
        );
    }
    if v.placing_center {
        label(
            &p,
            rect.center_top() + vec2(0.0, 12.0),
            Align2::CENTER_TOP,
            tr("view.place_center"),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        let mut v = View::new(CompareMode::Single, ZoomPref::Fit);
        v.reset_for(6000, 4000);
        v.pane = vec2(1200.0, 800.0);
        v.ppp = 1.0;
        v
    }

    #[test]
    fn fit_shows_the_whole_image() {
        let mut v = view();
        v.update_zoom();
        assert!((v.zoom - 0.2).abs() < 1e-6);
        let r = v.visible_region();
        assert_eq!((r.x, r.y, r.w, r.h), (0, 0, 6000, 4000));
        assert!(!v.zoomed_in());
    }

    #[test]
    fn a_pane_without_size_does_not_crash() {
        // A tiny window leaves no room for the picture: zoom becomes 0, which used to panic.
        for pane in [vec2(0.0, 0.0), vec2(0.0, 300.0), vec2(-4.0, -4.0)] {
            let mut v = view();
            v.pane = pane;
            v.update_zoom();
            v.set_fill();
            v.update_zoom();
            assert!(v.center.x.is_finite() && v.center.y.is_finite());
        }
    }

    #[test]
    fn one_to_one_region_matches_the_pane() {
        let mut v = view();
        v.set_percent(100.0);
        v.center = vec2(3000.0, 2000.0);
        v.update_zoom();
        let r = v.visible_region();
        assert_eq!((r.w, r.h), (1200, 800));
        assert!(v.zoomed_in());
        // Panning stops at the image edge.
        v.center = vec2(-500.0, 99999.0);
        v.clamp_center();
        assert_eq!(v.center, vec2(600.0, 3600.0));
    }

    #[test]
    fn zoom_steps() {
        let mut v = view();
        v.set_percent(100.0);
        v.step(true);
        assert_eq!(v.percent(), 150.0);
        v.step(false);
        v.step(false);
        assert_eq!(v.percent(), 66.0);
    }
}
