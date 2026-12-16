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
use crate::settings::{LocalAdj, LocalShape, LocalValueSet, MaskImage};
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
pub fn adjustment_mask<V: LocalValueSet>(
    adj: &LocalAdj<V>,
    ms: &mut MaskSource,
    refs: &mut Vec<RefColor>,
) -> GrayF32 {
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
