//! Masks of local adjustments (BUILD_PLAN §7.2–7.4) and their combination into parameter-field deltas
//! (§7.5).
//!
//! A mask is `w = opacity · m` with `m = ws · wc` (or `1 − ws · wc` when inverted):
//! * `ws`, the spatial part: control point (elliptical falloff with diffusion), control line (gradient),
//!   polygon (anti-aliased inside test, feathered with a gaussian), imported mask (bilinear), or 1 for the
//!   range masks;
//! * `wc`, the colour part: similarity to a reference colour in Lab for points / lines / polygons
//!   (`exp(−(ΔL/σL)²) · exp(−(Δab/σC)²)`), the luminosity / hue trapezoid for the range masks.
//!
//! Positions are fractions of the image; they are turned into canvas pixels so a tile, the proxy and the
//! full image all see the same mask. The reference colour is measured once (on the proxy) and passed on
//! in [`RenderCtx::local_refs`](crate::pipeline::RenderCtx), so tiles use the same colour as the preview.

use crate::blur::gaussian_blur;
use crate::color::{linear_to_srgb, luma709, rgb_to_hue_sat, rgb_to_lab};
use crate::filters::Canvas;
use crate::image::{GrayF32, ImageF32};
use crate::math::{clamp01, cosf, expf, floorf, smooth, sqrtf};
use crate::par;
use crate::settings::{LocalAdj, LocalShape, LocalSlider, MaskImage, Settings};
use alloc::vec;
use alloc::vec::Vec;

/// A measured reference colour: picker position (fractions) and its Lab value.
#[derive(Clone, Debug, PartialEq)]
pub struct RefColor {
    pub pos: [f32; 2],
    pub lab: [f32; 3],
}

/// The image the masks are computed for, with its place on the canvas.
pub struct MaskSource<'a> {
    pub src: &'a ImageF32,
    pub canvas: Canvas,
    lab: Option<Vec<[f32; 3]>>,
}

impl<'a> MaskSource<'a> {
    pub fn new(src: &'a ImageF32, canvas: Canvas) -> Self {
        Self {
            src,
            canvas,
            lab: None,
        }
    }

    /// Lab of every pixel (computed on first use).
    fn lab(&mut self) -> &[[f32; 3]] {
        if self.lab.is_none() {
            let mut lab = vec![[0.0f32; 3]; self.src.data.len()];
            let src = &self.src.data;
            par::for_each_chunk_mut(&mut lab, |start, chunk| {
                for (j, v) in chunk.iter_mut().enumerate() {
                    *v = rgb_to_lab(src[start + j]);
                }
            });
            self.lab = Some(lab);
        }
        self.lab.as_deref().unwrap_or(&[])
    }

    /// Local pixel (clamped into this image) of an image position.
    fn local_px(&self, pos: [f32; 2]) -> (usize, usize) {
        let x = floorf(pos[0] * self.canvas.w) - self.canvas.ox as f32;
        let y = floorf(pos[1] * self.canvas.h) - self.canvas.oy as f32;
        (
            x.clamp(0.0, self.src.w.saturating_sub(1) as f32) as usize,
            y.clamp(0.0, self.src.h.saturating_sub(1) as f32) as usize,
        )
    }

    /// Lab of the 3×3 mean around `pos` (§7.2 `ref = Lab(blur3x3(src at pk))`).
    pub fn measure(&self, pos: [f32; 2]) -> [f32; 3] {
        let (w, h) = (self.src.w as usize, self.src.h as usize);
        if w == 0 || h == 0 {
            return [0.0; 3];
        }
        let (cx, cy) = self.local_px(pos);
        let mut sum = [0.0f32; 3];
        let mut n = 0.0;
        for y in cy.saturating_sub(1)..=(cy + 1).min(h - 1) {
            for x in cx.saturating_sub(1)..=(cx + 1).min(w - 1) {
                let p = self.src.data[y * w + x];
                for k in 0..3 {
                    sum[k] += p[k];
                }
                n += 1.0;
            }
        }
        rgb_to_lab(sum.map(|v| v / n))
    }
}

/// The reference colour for `pos`: from `refs` when measured before, otherwise measured now and added.
pub fn reference(ms: &MaskSource, refs: &mut Vec<RefColor>, pos: [f32; 2]) -> [f32; 3] {
    if let Some(r) = refs.iter().find(|r| r.pos == pos) {
        return r.lab;
    }
    let lab = ms.measure(pos);
    refs.push(RefColor { pos, lab });
    lab
}

/// Trapezoid weight: 0 outside `a..d`, 1 on `b..c`, linear ramps between.
pub fn trapezoid(t: &[f32; 4], x: f32) -> f32 {
    let [a, b, c, d] = *t;
    if x < a || x > d {
        0.0
    } else if x < b {
        if b > a {
            (x - a) / (b - a)
        } else {
            1.0
        }
    } else if x <= c {
        1.0
    } else if d > c {
        (d - x) / (d - c)
    } else {
        1.0
    }
}

/// Hue trapezoid with wrap-around: the hue is moved by ±360° to lie within 180° of the plateau centre.
pub fn hue_trapezoid(t: &[f32; 4], hue: f32) -> f32 {
    let m = (t[1] + t[2]) / 2.0;
    let mut h = hue;
    while h - m > 180.0 {
        h -= 360.0;
    }
    while m - h > 180.0 {
        h += 360.0;
    }
    trapezoid(t, h)
}

/// The mask `w` (0..1) of one adjustment, opacity and invert included.
pub fn adjustment_mask(adj: &LocalAdj, ms: &mut MaskSource, refs: &mut Vec<RefColor>) -> GrayF32 {
    let (w, h) = (ms.src.w, ms.src.h);
    let canvas = ms.canvas;
    let short = canvas.short();
    let mut m = GrayF32::new(w, h);
    let wi = w as usize;

    // Spatial part.
    let cpx = |p: [f32; 2]| (p[0] * canvas.w, p[1] * canvas.h);
    match &adj.shape {
        LocalShape::Point {
            center,
            size,
            scale,
            angle,
            diffusion,
        } => {
            let (cx, cy) = cpx(*center);
            let r = (size / 100.0 * short).max(0.5);
            let inner = r * (1.0 - 0.9 * diffusion / 100.0);
            let a = angle.to_radians();
            let (ca, sa) = (cosf(a), cosf(a - core::f32::consts::FRAC_PI_2));
            let (sx, sy) = (scale[0].max(0.01), scale[1].max(0.01));
            par::for_each_row_mut(&mut m.data, wi, |y, row| {
                let dy = canvas.y(y) - cy;
                for (x, v) in row.iter_mut().enumerate() {
                    let dx = canvas.x(x) - cx;
                    let u = (dx * ca + dy * sa) / sx;
                    let t = (-dx * sa + dy * ca) / sy;
                    let d = sqrtf(u * u + t * t);
                    *v = 1.0 - smooth(inner, r, d);
                }
            });
        }
        LocalShape::Line { center, handle } => {
            let (cx, cy) = cpx(*center);
            let (hx, hy) = cpx(*handle);
            let (vx, vy) = (hx - cx, hy - cy);
            let len2 = (vx * vx + vy * vy).max(1e-6);
            par::for_each_row_mut(&mut m.data, wi, |y, row| {
                let dy = canvas.y(y) - cy;
                for (x, v) in row.iter_mut().enumerate() {
                    let s = ((canvas.x(x) - cx) * vx + dy * vy) / len2;
                    *v = if s <= 0.0 {
                        1.0
                    } else {
                        1.0 - smooth(0.0, 1.0, s)
                    };
                }
            });
        }
        LocalShape::Polygon { points, feather } => {
            let pts: Vec<(f32, f32)> = points.iter().map(|p| cpx(*p)).collect();
            polygon_coverage(&mut m, &pts, &canvas);
            let sigma = feather / 100.0 * 0.05 * short;
            if sigma > 0.3 {
                m = gaussian_blur(&m, sigma);
            }
        }
        LocalShape::Luminosity { .. } | LocalShape::Color { .. } => m.data.fill(1.0),
        LocalShape::Imported { mask, .. } => sample_imported(&mut m, mask, &canvas),
        LocalShape::Ai { mask, feather, .. } => {
            sample_imported(&mut m, mask, &canvas);
            let sigma = feather / 100.0 * 0.05 * short;
            if sigma > 0.3 {
                m = gaussian_blur(&m, sigma);
            }
        }
        // Nearness for now; the trapezoid below turns it into the mask.
        LocalShape::Depth { depth, .. } => sample_imported(&mut m, depth, &canvas),
    }

    // Colour part.
    match &adj.shape {
        LocalShape::Luminosity { trap, .. } => {
            let src = &ms.src.data;
            par::for_each_chunk_mut(&mut m.data, |start, chunk| {
                for (j, v) in chunk.iter_mut().enumerate() {
                    let l = linear_to_srgb(luma709(src[start + j]).clamp(0.0, 1.0));
                    *v *= trapezoid(trap, l);
                }
            });
        }
        LocalShape::Depth { trap, depth, .. } => {
            if depth.w == 0 {
                // No depth map yet: no effect.
                m.data.fill(0.0);
            } else {
                par::for_each_chunk_mut(&mut m.data, |_, chunk| {
                    for v in chunk {
                        *v = trapezoid(trap, *v);
                    }
                });
            }
        }
        LocalShape::Color { trap, .. } => {
            let src = &ms.src.data;
            par::for_each_chunk_mut(&mut m.data, |start, chunk| {
                for (j, v) in chunk.iter_mut().enumerate() {
                    let p = src[start + j].map(|c| linear_to_srgb(c.clamp(0.0, 1.0)));
                    let (hue, sat) = rgb_to_hue_sat(p);
                    *v *= hue_trapezoid(trap, hue) * smooth(0.05, 0.2, sat);
                }
            });
        }
        _ => {
            if let Some(pos) = adj.pick_pos() {
                let r = reference(ms, refs, pos);
                let inv_l = 1.0 / (4.0 + 56.0 * adj.luminance / 100.0);
                let inv_c = 1.0 / (4.0 + 56.0 * adj.chroma / 100.0);
                let lab = ms.lab();
                par::for_each_chunk_mut(&mut m.data, |start, chunk| {
                    for (j, v) in chunk.iter_mut().enumerate() {
                        if *v == 0.0 && !adj.invert {
                            continue;
                        }
                        let p = lab[start + j];
                        let dl = (p[0] - r[0]) * inv_l;
                        let da = p[1] - r[1];
                        let db = p[2] - r[2];
                        let dc2 = (da * da + db * db) * inv_c * inv_c;
                        *v *= expf(-(dl * dl) - dc2);
                    }
                });
            }
        }
    }

    let op = clamp01(adj.opacity / 100.0);
    let inv = adj.invert;
    par::for_each_chunk_mut(&mut m.data, |_, chunk| {
        for v in chunk {
            let x = clamp01(*v);
            *v = op * if inv { 1.0 - x } else { x };
        }
    });
    m
}

/// Anti-aliased polygon coverage: 1 inside, 0 outside, a one-pixel ramp across the edge.
fn polygon_coverage(m: &mut GrayF32, pts: &[(f32, f32)], canvas: &Canvas) {
    if pts.len() < 3 {
        return;
    }
    let wi = m.w as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in pts {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    par::for_each_row_mut(&mut m.data, wi, |y, row| {
        let py = canvas.y(y);
        if py < y0 - 1.0 || py > y1 + 1.0 {
            return;
        }
        for (x, v) in row.iter_mut().enumerate() {
            let px = canvas.x(x);
            if px < x0 - 1.0 || px > x1 + 1.0 {
                continue;
            }
            let mut inside = false;
            let mut d2 = f32::MAX;
            let n = pts.len();
            for i in 0..n {
                let (ax, ay) = pts[i];
                let (bx, by) = pts[(i + 1) % n];
                if (ay > py) != (by > py) && px < ax + (py - ay) * (bx - ax) / (by - ay) {
                    inside = !inside;
                }
                let (ex, ey) = (bx - ax, by - ay);
                let l2 = ex * ex + ey * ey;
                let t = if l2 > 0.0 {
                    clamp01(((px - ax) * ex + (py - ay) * ey) / l2)
                } else {
                    0.0
                };
                let (qx, qy) = (ax + t * ex - px, ay + t * ey - py);
                d2 = d2.min(qx * qx + qy * qy);
            }
            let d = sqrtf(d2);
            *v = clamp01(0.5 + if inside { d } else { -d });
        }
    });
}

/// Bilinear sample of an imported mask stretched over the canvas.
fn sample_imported(m: &mut GrayF32, mask: &MaskImage, canvas: &Canvas) {
    let (mw, mh) = (mask.w as usize, mask.h as usize);
    if mw == 0 || mh == 0 {
        return;
    }
    let data = &mask.data;
    let px = |x: usize, y: usize| data[y * mw + x] as f32 / 255.0;
    let wi = m.w as usize;
    par::for_each_row_mut(&mut m.data, wi, |y, row| {
        let fy = (canvas.y(y) / canvas.h * mh as f32 - 0.5).clamp(0.0, (mh - 1) as f32);
        let y0 = fy as usize;
        let y1 = (y0 + 1).min(mh - 1);
        let ty = fy - y0 as f32;
        for (x, v) in row.iter_mut().enumerate() {
            let fx = (canvas.x(x) / canvas.w * mw as f32 - 0.5).clamp(0.0, (mw - 1) as f32);
            let x0 = fx as usize;
            let x1 = (x0 + 1).min(mw - 1);
            let tx = fx - x0 as f32;
            let top = px(x0, y0) * (1.0 - tx) + px(x1, y0) * tx;
            let bot = px(x0, y1) * (1.0 - tx) + px(x1, y1) * tx;
            *v = top * (1.0 - ty) + bot * ty;
        }
    });
}

/// Masks of every active adjustment of `s`, with its index in `s.local.list`.
pub fn all_masks(
    s: &Settings,
    ms: &mut MaskSource,
    refs: &mut Vec<RefColor>,
) -> Vec<(usize, GrayF32)> {
    let on = s.local.present && s.local.enabled;
    s.local
        .list
        .iter()
        .enumerate()
        .filter(|(_, a)| on && a.enabled)
        .map(|(i, a)| (i, adjustment_mask(a, ms, refs)))
        .collect()
}

/// Per-slider deltas (as fractions, `v / 100`) from the local adjustments.
#[derive(Clone, Debug, Default)]
pub struct LocalFields {
    delta: [Option<GrayF32>; 11],
}

impl LocalFields {
    /// No local deltas.
    pub fn none() -> Self {
        Self::default()
    }

    /// Takes the delta of slider `k` out, as a field with the given global value.
    pub fn take(&mut self, k: LocalSlider, global: f32) -> crate::local::field::Field {
        crate::local::field::Field {
            global,
            delta: self.delta[k.index()].take(),
        }
    }

    /// True when slider `k` has a delta.
    pub fn has(&self, k: LocalSlider) -> bool {
        self.delta[k.index()].is_some()
    }
}

/// Combines the adjustments into deltas for the sliders `wanted` (§7.5):
/// `delta_k = Σ w_i · v_ik / max(1, Σ w_i)` over all active adjustments (neutral ones have `v = 0`, so
/// overlapping them dilutes the others). Sliders that no adjustment uses get no delta.
pub fn fields(
    s: &Settings,
    ms: &mut MaskSource,
    refs: &mut Vec<RefColor>,
    wanted: impl Fn(LocalSlider) -> bool,
) -> LocalFields {
    let used: Vec<LocalSlider> = LocalSlider::ALL
        .into_iter()
        .filter(|&k| wanted(k) && s.local_uses(k))
        .collect();
    let mut out = LocalFields::none();
    if used.is_empty() {
        return out;
    }
    let (w, h) = (ms.src.w, ms.src.h);
    let n = (w * h) as usize;
    let mut sum_w = vec![0.0f32; n];
    let mut num: Vec<(LocalSlider, Vec<f32>)> = used.iter().map(|&k| (k, vec![0.0; n])).collect();
    for (i, m) in all_masks(s, ms, refs) {
        let vals = s.local.list[i].values;
        for (a, b) in sum_w.iter_mut().zip(&m.data) {
            *a += b;
        }
        for (k, acc) in &mut num {
            let v = vals.get(*k) / 100.0;
            if v != 0.0 {
                for (a, b) in acc.iter_mut().zip(&m.data) {
                    *a += b * v;
                }
            }
        }
    }
    for (k, mut acc) in num {
        for (a, sw) in acc.iter_mut().zip(&sum_w) {
            *a /= sw.max(1.0);
        }
        out.delta[k.index()] = Some(GrayF32 { w, h, data: acc });
    }
    out
}

/// Sum of all active masks, clamped to 1 (the "B&W mask" overlay).
pub fn combined_mask(s: &Settings, ms: &mut MaskSource, refs: &mut Vec<RefColor>) -> GrayF32 {
    let mut out = GrayF32::new(ms.src.w, ms.src.h);
    for (_, m) in all_masks(s, ms, refs) {
        for (a, b) in out.data.iter_mut().zip(&m.data) {
            *a = (*a + b).min(1.0);
        }
    }
    out
}

/// An imported grayscale mask: the image's sRGB-encoded luminance, downscaled to
/// [`IMPORTED_MASK_LONG_EDGE`](crate::settings::IMPORTED_MASK_LONG_EDGE) (white = full effect).
pub fn mask_from_image(img: &ImageF32) -> MaskImage {
    let small = img.downscale_to(crate::settings::IMPORTED_MASK_LONG_EDGE);
    let data = small
        .data
        .iter()
        .map(|p| crate::math::roundf(linear_to_srgb(luma709(*p).clamp(0.0, 1.0)) * 255.0) as u8)
        .collect();
    MaskImage {
        w: small.w,
        h: small.h,
        data: alloc::sync::Arc::new(data),
    }
}

/// How far (in % of the short side) the masks themselves reach beyond their pixel (polygon feather, 2σ).
pub fn mask_reach_pct(s: &Settings) -> f32 {
    s.active_locals()
        .map(|a| match &a.shape {
            LocalShape::Polygon { feather, .. } | LocalShape::Ai { feather, .. } => {
                2.0 * feather / 100.0 * 5.0
            }
            _ => 0.0,
        })
        .fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{LocalAdj, LocalShape, LocalValues};
    use alloc::string::ToString;

    fn flat(w: u32, h: u32, c: [f32; 3]) -> ImageF32 {
        ImageF32 {
            w,
            h,
            data: vec![c; (w * h) as usize],
        }
    }

    fn settings(list: Vec<LocalAdj>) -> Settings {
        let mut s = Settings::neutral();
        s.local.present = true;
        s.local.list = list;
        s
    }

    fn point(c: [f32; 2], br: f32) -> LocalAdj {
        let mut a = LocalAdj::new("p".to_string(), LocalShape::point(c));
        a.values.brightness = br;
        a
    }

    fn mask_of(a: &LocalAdj, img: &ImageF32) -> GrayF32 {
        let mut ms = MaskSource::new(img, Canvas::whole(img.w, img.h));
        adjustment_mask(a, &mut ms, &mut Vec::new())
    }

    #[test]
    fn point_is_full_at_centre_and_zero_outside() {
        let img = flat(100, 100, [0.3, 0.3, 0.3]);
        let m = mask_of(&point([0.5, 0.5], 50.0), &img);
        assert!(m.data[50 * 100 + 50] > 0.95);
        assert_eq!(m.data[0], 0.0);
    }

    #[test]
    fn neutral_point_fully_overlapping_halves_the_effect() {
        // Phase 6 acceptance: the normalisation test.
        let img = flat(64, 64, [0.4, 0.2, 0.1]);
        let mut big = point([0.5, 0.5], 60.0);
        if let LocalShape::Point {
            size, diffusion, ..
        } = &mut big.shape
        {
            *size = 100.0;
            *diffusion = 0.0;
        }
        let mut neutral = big.clone();
        neutral.values = LocalValues::default();
        neutral.neutral = true;

        let one = fields(
            &settings(vec![big.clone()]),
            &mut MaskSource::new(&img, Canvas::whole(64, 64)),
            &mut Vec::new(),
            |_| true,
        );
        let two = fields(
            &settings(vec![big, neutral]),
            &mut MaskSource::new(&img, Canvas::whole(64, 64)),
            &mut Vec::new(),
            |_| true,
        );
        let i = 32 * 64 + 32;
        let a = one.delta[0].as_ref().unwrap().data[i];
        let b = two.delta[0].as_ref().unwrap().data[i];
        assert!((a - 0.6).abs() < 1e-4, "{a}");
        assert!((b - a / 2.0).abs() < 1e-4, "{b}");
    }

    #[test]
    fn inverted_mask_is_one_minus_mask() {
        let mut img = flat(40, 30, [0.0; 3]);
        for (i, p) in img.data.iter_mut().enumerate() {
            let x = (i % 40) as f32 / 40.0;
            *p = [x, 0.5 - x / 2.0, 0.2];
        }
        let shapes = [
            LocalShape::point([0.3, 0.6]),
            LocalShape::line([0.5, 0.2]),
            LocalShape::Polygon {
                points: vec![[0.1, 0.1], [0.8, 0.2], [0.5, 0.9]],
                feather: 30.0,
            },
            LocalShape::luminosity(0.4),
            LocalShape::color(20.0),
        ];
        for shape in shapes {
            let a = LocalAdj::new("x".to_string(), shape);
            let mut b = a.clone();
            b.invert = true;
            let (ma, mb) = (mask_of(&a, &img), mask_of(&b, &img));
            for (x, y) in ma.data.iter().zip(&mb.data) {
                assert!((x + y - 1.0).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn colour_similarity_selects_like_colours() {
        // Left half red, right half blue; a big point on the red half affects red only.
        let mut img = flat(40, 20, [0.0; 3]);
        for (i, p) in img.data.iter_mut().enumerate() {
            *p = if i % 40 < 20 {
                [0.6, 0.05, 0.05]
            } else {
                [0.05, 0.05, 0.6]
            };
        }
        let mut a = point([0.25, 0.5], 50.0);
        if let LocalShape::Point { size, .. } = &mut a.shape {
            *size = 100.0;
        }
        let m = mask_of(&a, &img);
        assert!(m.data[10 * 40 + 18] > 0.5);
        assert!(m.data[10 * 40 + 22] < 0.05);
    }

    #[test]
    fn line_fades_from_centre_to_handle() {
        let img = flat(10, 100, [0.3; 3]);
        let a = LocalAdj::new(
            "l".to_string(),
            LocalShape::Line {
                center: [0.5, 0.2],
                handle: [0.5, 0.6],
            },
        );
        let m = mask_of(&a, &img);
        let at = |y: usize| m.data[y * 10 + 5];
        assert!((at(5) - 1.0).abs() < 1e-6);
        assert!(at(30) > at(50) && at(50) > 0.0);
        assert_eq!(at(80), 0.0);
    }

    #[test]
    fn range_masks_follow_their_trapezoid() {
        let mut img = flat(3, 1, [0.0; 3]);
        img.data = vec![[0.0; 3], [0.21, 0.21, 0.21], [1.0; 3]];
        let m = mask_of(
            &LocalAdj::new("l".into(), LocalShape::luminosity(0.5)),
            &img,
        );
        assert_eq!(m.data, vec![0.0, 1.0, 0.0]);
        assert!((hue_trapezoid(&[-30.0, -10.0, 10.0, 30.0], 350.0) - 1.0).abs() < 1e-6);
        assert_eq!(hue_trapezoid(&[-30.0, -10.0, 10.0, 30.0], 180.0), 0.0);
        // Grey pixels are left out of colour masks.
        let g = mask_of(
            &LocalAdj::new("c".into(), LocalShape::color(0.0)),
            &flat(2, 1, [0.5; 3]),
        );
        assert_eq!(g.data, vec![0.0, 0.0]);
    }

    fn mask_image(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> MaskImage {
        let data = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect();
        MaskImage {
            w,
            h,
            data: alloc::sync::Arc::new(data),
        }
    }

    #[test]
    fn ai_mask_is_used_and_feathered() {
        let img = flat(40, 40, [0.3; 3]);
        let mut a = LocalAdj::new("o".into(), LocalShape::ai(false, [0.25, 0.5], true));
        // No mask yet: no effect.
        assert!(mask_of(&a, &img).data.iter().all(|&v| v == 0.0));
        if let LocalShape::Ai { mask, .. } = &mut a.shape {
            *mask = mask_image(20, 20, |x, _| if x < 10 { 255 } else { 0 });
        }
        let hard = mask_of(&a, &img);
        assert!(hard.data[20 * 40 + 5] > 0.99 && hard.data[20 * 40 + 35] < 0.01);
        if let LocalShape::Ai { feather, .. } = &mut a.shape {
            *feather = 100.0;
        }
        let soft = mask_of(&a, &img);
        // Feathering spreads the edge: just outside it now gets some effect.
        assert!(soft.data[20 * 40 + 22] > hard.data[20 * 40 + 22] + 0.05);
    }

    #[test]
    fn depth_mask_follows_its_trapezoid() {
        let img = flat(10, 1, [0.3; 3]);
        let mut a = LocalAdj::new("d".into(), LocalShape::depth());
        // No depth map yet: no effect.
        assert!(mask_of(&a, &img).data.iter().all(|&v| v == 0.0));
        if let LocalShape::Depth { depth, trap, .. } = &mut a.shape {
            // Nearness grows to the right.
            *depth = mask_image(10, 1, |x, _| (x * 255 / 9) as u8);
            *trap = [0.5, 0.7, 1.0, 1.0];
        }
        let m = mask_of(&a, &img);
        assert_eq!(m.data[0], 0.0);
        assert!(m.data[9] > 0.99);
        assert!(m.data[5] > 0.0 && m.data[5] < 1.0);
    }

    #[test]
    fn ai_shapes_survive_json() {
        let mut s = settings(vec![
            LocalAdj::new("o".into(), LocalShape::ai(true, [0.2, 0.3], true)),
            LocalAdj::new("d".into(), LocalShape::depth()),
        ]);
        if let LocalShape::Ai { mask, .. } = &mut s.local.list[0].shape {
            *mask = mask_image(3, 2, |x, y| (x * 40 + y) as u8);
        }
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.local.list, s.local.list);
    }

    #[test]
    fn tiles_see_the_same_mask() {
        let mut img = flat(60, 40, [0.0; 3]);
        for (i, p) in img.data.iter_mut().enumerate() {
            *p = [(i % 60) as f32 / 60.0, 0.3, (i / 60) as f32 / 40.0];
        }
        let a = point([0.4, 0.5], 30.0);
        let mut refs = Vec::new();
        let whole = adjustment_mask(
            &a,
            &mut MaskSource::new(&img, Canvas::whole(60, 40)),
            &mut refs,
        );
        let tile = crate::pipeline::crop_rgb(
            &img,
            crate::pipeline::Region {
                x: 30,
                y: 10,
                w: 30,
                h: 30,
            },
        );
        let canvas = Canvas {
            w: 60.0,
            h: 40.0,
            ox: 30,
            oy: 10,
        };
        let part = adjustment_mask(&a, &mut MaskSource::new(&tile, canvas), &mut refs);
        for y in 0..30 {
            for x in 0..30 {
                assert_eq!(part.data[y * 30 + x], whole.data[(y + 10) * 60 + x + 30]);
            }
        }
    }
}
