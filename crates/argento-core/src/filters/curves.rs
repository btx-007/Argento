//! Levels & Curves (BUILD_PLAN §6.5, manual p.129–130, p.391).
//!
//! * Levels: `x = clamp01((L − s)/(h − s))`, `gamma = 2^((m − 50)/25)` (m = 50 → 1), `L = x^(1/gamma)`.
//! * Curve: monotone cubic (Fritsch–Carlson) through the sorted points, flat outside the first/last point,
//!   evaluated through a 4096-entry lookup table with linear interpolation.
//! * The RGB curve acts on `L` (pipeline step 5); the R/G/B curves act on the final sRGB-encoded channels
//!   (step 11).

use crate::color::{linear_to_srgb, srgb_to_linear};
use crate::image::{GrayF32, ImageF32};
use crate::math::{clamp01, powf, sqrtf};
use crate::par;
use crate::settings::{curve_is_identity, Levels};
use alloc::vec::Vec;

/// Lookup-table size.
pub const LUT_SIZE: usize = 4096;

/// A tone curve as a lookup table over 0..1.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveLut {
    lut: Vec<f32>,
}

impl CurveLut {
    /// Builds the LUT for points `(x, y)` (any order; duplicates of x keep the first).
    pub fn new(points: &[[f32; 2]]) -> Self {
        let mut pts: Vec<[f32; 2]> = points
            .iter()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .map(|p| [clamp01(p[0]), clamp01(p[1])])
            .collect();
        pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        pts.dedup_by(|a, b| a[0] == b[0]);
        let lut = (0..LUT_SIZE)
            .map(|i| clamp01(eval_monotone(&pts, i as f32 / (LUT_SIZE - 1) as f32)))
            .collect();
        Self { lut }
    }

    /// Curve value at `x` (clamped to 0..1).
    #[inline]
    pub fn eval(&self, x: f32) -> f32 {
        let pos = clamp01(x) * (LUT_SIZE - 1) as f32;
        let i = (pos as usize).min(LUT_SIZE - 2);
        let f = pos - i as f32;
        self.lut[i] + (self.lut[i + 1] - self.lut[i]) * f
    }
}

/// Fritsch–Carlson monotone cubic interpolation through sorted, distinct-x points.
fn eval_monotone(p: &[[f32; 2]], x: f32) -> f32 {
    match p.len() {
        0 => return x,
        1 => return p[0][1],
        _ => {}
    }
    let n = p.len();
    if x <= p[0][0] {
        return p[0][1];
    }
    if x >= p[n - 1][0] {
        return p[n - 1][1];
    }
    // Secant slopes.
    let d: Vec<f32> = p
        .windows(2)
        .map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]))
        .collect();
    // Tangents.
    let mut m = Vec::with_capacity(n);
    m.push(d[0]);
    for k in 1..n - 1 {
        m.push(if d[k - 1] * d[k] <= 0.0 {
            0.0
        } else {
            (d[k - 1] + d[k]) / 2.0
        });
    }
    m.push(d[n - 2]);
    for k in 0..n - 1 {
        if d[k] == 0.0 {
            m[k] = 0.0;
            m[k + 1] = 0.0;
        } else {
            let a = m[k] / d[k];
            let b = m[k + 1] / d[k];
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / sqrtf(s);
                m[k] = t * a * d[k];
                m[k + 1] = t * b * d[k];
            }
        }
    }
    // Segment and cubic Hermite.
    let k = p.windows(2).position(|w| x < w[1][0]).unwrap_or(n - 2);
    let (x0, y0, x1, y1) = (p[k][0], p[k][1], p[k + 1][0], p[k + 1][1]);
    let h = x1 - x0;
    let t = (x - x0) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * y0
        + (t3 - 2.0 * t2 + t) * h * m[k]
        + (-2.0 * t3 + 3.0 * t2) * y1
        + (t3 - t2) * h * m[k + 1]
}

/// Applies levels to `L` in place. Default levels leave the image untouched.
pub fn apply_levels(l: &mut GrayF32, lv: &Levels) {
    if lv.is_identity() {
        return;
    }
    let s = lv.shadows / 100.0;
    let h = (lv.highlights / 100.0).max(s + 1e-4);
    let inv_gamma = 1.0 / powf(2.0, (lv.midtones - 50.0) / 25.0);
    // Tabulated power (relative error < 3e-6): a `powf` per pixel dominated this step in the wasm plug-in.
    let pow = crate::tables::PowFixed::new(inv_gamma);
    par::for_each_chunk_mut(&mut l.data, |_, chunk| {
        for v in chunk {
            let x = clamp01((*v - s) / (h - s));
            *v = pow.pow(x);
        }
    });
}

/// Applies a curve to `L` in place. The 45° line leaves the image untouched.
pub fn apply_curve(l: &mut GrayF32, points: &[[f32; 2]]) {
    if curve_is_identity(points) {
        return;
    }
    let lut = CurveLut::new(points);
    par::for_each_chunk_mut(&mut l.data, |_, chunk| {
        for v in chunk {
            *v = lut.eval(*v);
        }
    });
}

/// Applies per-channel curves to linear RGB (on the sRGB-encoded values). Identity curves are skipped.
pub fn apply_channel_curves(img: &mut ImageF32, r: &[[f32; 2]], g: &[[f32; 2]], b: &[[f32; 2]]) {
    let luts: [Option<CurveLut>; 3] =
        [r, g, b].map(|c| (!curve_is_identity(c)).then(|| CurveLut::new(c)));
    if luts.iter().all(Option::is_none) {
        return;
    }
    par::for_each_chunk_mut(&mut img.data, |_, chunk| {
        for px in chunk {
            for (c, lut) in px.iter_mut().zip(&luts) {
                if let Some(lut) = lut {
                    *c = srgb_to_linear(lut.eval(linear_to_srgb(clamp01(*c))));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn ramp() -> GrayF32 {
        let data: Vec<f32> = (0..=1000).map(|i| i as f32 / 1000.0).collect();
        GrayF32 {
            w: data.len() as u32,
            h: 1,
            data,
        }
    }

    #[test]
    fn identity_curve_is_identity() {
        let lut = CurveLut::new(&[[0.0, 0.0], [1.0, 1.0]]);
        for i in 0..=1000 {
            let x = i as f32 / 1000.0;
            assert!((lut.eval(x) - x).abs() < 1e-6, "{x}");
        }
        let mut g = ramp();
        let orig = g.clone();
        apply_curve(&mut g, &[[0.0, 0.0], [1.0, 1.0]]);
        assert_eq!(g, orig);
    }

    #[test]
    fn curve_passes_through_points_and_is_monotone() {
        let pts = [[0.0, 0.0], [0.25, 0.14], [0.75, 0.88], [1.0, 1.0]];
        let lut = CurveLut::new(&pts);
        for p in pts {
            assert!((lut.eval(p[0]) - p[1]).abs() < 1e-3, "{p:?}");
        }
        let mut prev = -1.0;
        for i in 0..=1000 {
            let y = lut.eval(i as f32 / 1000.0);
            assert!(y >= prev - 1e-6);
            prev = y;
        }
        // Flat outside the end points.
        let fade = CurveLut::new(&[[0.0, 0.1], [1.0, 0.95]]);
        assert!((fade.eval(0.0) - 0.1).abs() < 1e-6);
        let partial = CurveLut::new(&[[0.2, 0.3], [0.8, 0.6]]);
        assert!((partial.eval(0.0) - 0.3).abs() < 1e-6);
        assert!((partial.eval(1.0) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn monotone_data_gives_no_overshoot() {
        // Steep step that a natural spline would overshoot.
        let lut = CurveLut::new(&[[0.0, 0.0], [0.45, 0.0], [0.55, 1.0], [1.0, 1.0]]);
        for i in 0..=1000 {
            let y = lut.eval(i as f32 / 1000.0);
            assert!((0.0..=1.0).contains(&y));
        }
        assert_eq!(lut.eval(0.3), 0.0);
    }

    #[test]
    fn levels() {
        let mut g = ramp();
        let orig = g.clone();
        apply_levels(&mut g, &Levels::default());
        assert_eq!(g, orig);

        let mut g = ramp();
        apply_levels(
            &mut g,
            &Levels {
                shadows: 20.0,
                midtones: 50.0,
                highlights: 80.0,
            },
        );
        assert_eq!(g.data[100], 0.0);
        assert_eq!(g.data[900], 1.0);
        assert!((g.data[500] - 0.5).abs() < 1e-5);

        // Midtones above 50 brighten.
        let mut g = ramp();
        apply_levels(
            &mut g,
            &Levels {
                midtones: 75.0,
                ..Levels::default()
            },
        );
        assert!(g.data[500] > 0.5);
    }

    #[test]
    fn channel_curves_only_touch_their_channel() {
        let mut img = ImageF32 {
            w: 1,
            h: 1,
            data: vec![[0.2, 0.2, 0.2]],
        };
        let id = [[0.0, 0.0], [1.0, 1.0]];
        apply_channel_curves(&mut img, &[[0.0, 0.2], [1.0, 1.0]], &id, &id);
        assert!(img.data[0][0] > 0.2);
        assert_eq!(img.data[0][1], 0.2);
        assert_eq!(img.data[0][2], 0.2);
    }
}
