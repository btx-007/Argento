//! Vignette (BUILD_PLAN §6.10).
//!
//! `u = (x/W − cx)·2`, `v = (y/H − cy)·2·(H/W)`; superellipse exponent `n = 2 + 0.1·shape`;
//! `d = (|u|ⁿ + |v|ⁿ)^(1/n)`; `r0 = 0.2 + 0.8·size/100`; mask `m = smooth(r0, r0 + 0.6, d)`.
//! Amount `a` (−1..1): `a < 0`: `L·(1 + a·m)`; `a > 0`: `L + (1 − L)·a·m`. On RGB the luminance is changed
//! and hue kept ([`Target::map_tone`]).

use super::{Canvas, Target};
use crate::math::{powf, smooth};
use crate::settings::Vignette;
use crate::tables::PowFixed;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VignetteParams {
    /// −1..1.
    pub amount: f32,
    /// 0..100.
    pub shape: f32,
    /// 0..100.
    pub size: f32,
    /// Centre as fractions of width / height.
    pub center: [f32; 2],
}

impl VignetteParams {
    pub fn from_settings(v: &Vignette) -> Self {
        Self {
            amount: (v.amount / 100.0).clamp(-1.0, 1.0),
            shape: v.shape,
            size: v.size,
            center: v.center,
        }
    }
}

/// Precomputed vignette for one image region: per-column `|u|ⁿ` and per-row `|v|ⁿ`.
pub struct VignetteMap {
    un: Vec<f32>,
    vn: Vec<f32>,
    /// `s^(1/n)`, tabulated: one `powf` per pixel was the vignette's main cost.
    root: PowFixed,
    r0: f32,
    amount: f32,
}

impl VignetteMap {
    /// `None` when the amount is 0 (identity).
    pub fn new(p: &VignetteParams, canvas: &Canvas, width: usize, height: usize) -> Option<Self> {
        if p.amount == 0.0 {
            return None;
        }
        let n = 2.0 + 0.1 * p.shape;
        let (w, h) = (canvas.w, canvas.h);
        Some(Self {
            un: (0..width)
                .map(|x| powf(((canvas.x(x) / w - p.center[0]) * 2.0).abs(), n))
                .collect(),
            vn: (0..height)
                .map(|y| powf(((canvas.y(y) / h - p.center[1]) * 2.0 * (h / w)).abs(), n))
                .collect(),
            root: PowFixed::new(1.0 / n),
            r0: 0.2 + 0.8 * p.size / 100.0,
            amount: p.amount,
        })
    }

    /// New `L` at local pixel (x, y).
    #[inline]
    pub fn tone(&self, x: usize, y: usize, l: f32) -> f32 {
        let d = self.root.pow(self.un[x] + self.vn[y]);
        let m = smooth(self.r0, self.r0 + 0.6, d);
        if self.amount < 0.0 {
            l * (1.0 + self.amount * m)
        } else {
            l + (1.0 - l) * self.amount * m
        }
    }
}

pub fn apply(target: &mut Target, p: &VignetteParams, canvas: &Canvas) {
    if let Some(map) = VignetteMap::new(p, canvas, target.width(), target.height()) {
        target.map_tone(|x, y, l| map.tone(x, y, l));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::GrayF32;

    fn flat(v: f32) -> GrayF32 {
        GrayF32 {
            w: 60,
            h: 40,
            data: alloc::vec![v; 2400],
        }
    }

    fn params(amount: f32) -> VignetteParams {
        VignetteParams {
            amount,
            shape: 0.0,
            size: 30.0,
            center: [0.5, 0.5],
        }
    }

    #[test]
    fn amount_zero_is_identity() {
        let mut g = flat(0.5);
        apply(
            &mut Target::Gray(&mut g),
            &params(0.0),
            &Canvas::whole(60, 40),
        );
        assert_eq!(g, flat(0.5));
    }

    #[test]
    fn darkens_corners_not_centre() {
        let mut g = flat(0.5);
        apply(
            &mut Target::Gray(&mut g),
            &params(-0.8),
            &Canvas::whole(60, 40),
        );
        assert_eq!(g.data[20 * 60 + 30], 0.5);
        assert!(g.data[0] < 0.2);
        let mut g = flat(0.5);
        apply(
            &mut Target::Gray(&mut g),
            &params(0.8),
            &Canvas::whole(60, 40),
        );
        assert!(g.data[0] > 0.8);
    }

    #[test]
    fn centre_moves_with_the_setting() {
        let mut g = flat(0.5);
        let p = VignetteParams {
            center: [0.0, 0.0],
            ..params(-0.8)
        };
        apply(&mut Target::Gray(&mut g), &p, &Canvas::whole(60, 40));
        assert_eq!(g.data[0], 0.5);
        assert!(g.data[2399] < 0.2);
    }
}
