//! Light Shaping (shared by Silverazo and Colorazo; the user's idea, 2026-12-18): dodging and burning of
//! broad areas, as a landscape photographer does by hand with many feathered radial filters. Areas that
//! are already lighter than their wide surroundings get brighter, darker ones get darker, as soft pools of
//! light and shade; texture and edge contrast inside them stay as they are (that is what sets it apart
//! from [`super::dodge_burn`], which works on small spots).
//!
//! On the sRGB-encoded tone `L` (0..1), with `σ` = size % of the short side in pixels:
//!
//! 1. Light map `M = gaussian(L, σ)` (broad light and shade, fine detail averaged away) and its own wide
//!    surroundings `B = gaussian(M, 3σ)`.
//! 2. Difference `D = M − B`, softly limited: `D ← 0.2 · tanh(D / 0.2)` (keeps busy areas calm).
//! 3. Follow edges: `Dg = guided_filter_exact(guide = L, D, r = σ/2, eps = 0.01)`, `D ← D + f·(Dg − D)` with
//!    `f = follow_edges/100`. The change then stops at object outlines (a dark tree against a bright sky)
//!    instead of spilling over them.
//! 4. Highlight protection for brightening: `wp = 1 − protect/100 · smooth(0.7, 1.0, L)`.
//! 5. `k = 3 · strength/100`. The shift is worked out on the light map and added to every pixel of the
//!    area, so texture keeps its contrast: darken (`D < 0`): `Δ = M · (exp(k·D / max(B, 0.05)) − 1)`;
//!    brighten (`D > 0`): `Δ = (1 − M) · (1 − exp(−k·wp·D / max(1 − B, 0.05)))`; `L' = clamp(L + Δ)`.
//!    `M + Δ` stays inside 0..1, as in Dodge & Burn.
//!
//! The blurs reach `2σ + 6σ` and the guided filter `σ` more: [`reach`] pixels, which tiles add as margin.

use crate::blur::{gaussian_blur_exact, guided_filter_exact};
use crate::image::GrayF32;
use crate::local::field::Field;
use crate::math::{expf, smooth, tanhf};
use crate::par;
use crate::settings::LightShapingValues;

/// Strength at 100 %.
const GAIN: f32 = 3.0;
/// The wide surroundings are this many times the area size.
const WIDE: f32 = 3.0;
/// Soft limit of the difference `D`.
const LIMIT: f32 = 0.2;
/// Regularisation of the edge-following guided filter (larger = less texture taken from `L`).
const EDGE_EPS: f32 = 0.01;
/// Lower limit of the surroundings in the divisors (keeps deep shadows and highlights calm).
const FLOOR: f32 = 0.05;

/// The area size `σ` in pixels for a canvas with short side `short` (at least one pixel).
pub fn sigma_px(size_pct: f32, short: f32) -> f32 {
    (size_pct * short / 100.0).max(1.0)
}

/// How far the filter reaches, in % of the short side: 2σ + 2·3σ of the blurs plus the guided filter's
/// window (2 · σ/2).
pub fn reach_pct(size_pct: f32) -> f32 {
    (2.0 + 2.0 * WIDE + 1.0) * size_pct
}

/// True when the filter changes nothing (both strengths 0 everywhere).
pub fn is_identity(brighten: &Field, darken: &Field) -> bool {
    brighten.is_zero() && darken.is_zero()
}

/// The light difference `D` of every pixel (steps 1–3), the light map `M` and the wide surroundings `B`.
pub fn light_difference(
    l: &GrayF32,
    v: &LightShapingValues,
    sigma: f32,
) -> (GrayF32, GrayF32, GrayF32) {
    let sigma = sigma.max(1.0);
    // The exact (full-size) blurs and guided filter: the fast versions downsample on a grid that starts
    // at the image corner, so a tile would not match the whole render.
    let m = gaussian_blur_exact(l, sigma);
    let b = gaussian_blur_exact(&m, WIDE * sigma);
    let mut d = GrayF32::new(l.w, l.h);
    par::for_each_chunk_mut(&mut d.data, |start, chunk| {
        for (j, out) in chunk.iter_mut().enumerate() {
            let i = start + j;
            *out = LIMIT * tanhf((m.data[i] - b.data[i]) / LIMIT);
        }
    });
    let f = (v.follow_edges / 100.0).clamp(0.0, 1.0);
    if f > 0.0 {
        let r = ((sigma * 0.5) as usize).max(1);
        let dg = guided_filter_exact(l, &d, r, EDGE_EPS);
        par::for_each_chunk_mut(&mut d.data, |start, chunk| {
            for (j, out) in chunk.iter_mut().enumerate() {
                *out += f * (dg.data[start + j] - *out);
            }
        });
    }
    (d, m, b)
}

/// Tone shift `Δ` of one pixel (steps 4–5) from its light-map value `m`. `k_bright`, `k_dark` =
/// strengths as fractions (0..1), `protect` = 0..1.
#[inline]
pub fn shift(m: f32, base: f32, d: f32, k_bright: f32, k_dark: f32, protect: f32) -> f32 {
    if d < 0.0 {
        let k = GAIN * k_dark.max(0.0);
        m * (expf(k * d / base.max(FLOOR)) - 1.0)
    } else if d > 0.0 {
        let wp = 1.0 - protect * smooth(0.7, 1.0, m);
        let k = GAIN * k_bright.max(0.0) * wp;
        (1.0 - m) * (1.0 - expf(-k * d / (1.0 - base).max(FLOOR)))
    } else {
        0.0
    }
}

/// Applies Light Shaping to `l` in place. `brighten` and `darken` are fractions (slider / 100) with local
/// deltas; `sigma` = the area size in render pixels ([`sigma_px`] of the whole canvas's short side).
pub fn apply(
    l: &mut GrayF32,
    v: &LightShapingValues,
    brighten: &Field,
    darken: &Field,
    sigma: f32,
) {
    if is_identity(brighten, darken) {
        return;
    }
    let (d, m, b) = light_difference(l, v, sigma);
    let protect = (v.protect_highlights / 100.0).clamp(0.0, 1.0);
    par::for_each_chunk_mut(&mut l.data, |start, chunk| {
        for (j, px) in chunk.iter_mut().enumerate() {
            let i = start + j;
            let delta = shift(
                m.data[i],
                b.data[i],
                d.data[i],
                brighten.at(i),
                darken.at(i),
                protect,
            );
            *px = (*px + delta).clamp(0.0, 1.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// 128 × 128: a broad light pool (0.6) on the left half of a 0.45 field, with fine stripes everywhere.
    fn scene() -> GrayF32 {
        let mut g = GrayF32::new(128, 128);
        for y in 0..128 {
            for x in 0..128 {
                let base = if (24..64).contains(&x) && (24..104).contains(&y) {
                    0.6
                } else {
                    0.45
                };
                let stripe = if x % 4 < 2 { 0.03 } else { -0.03 };
                g.data[y * 128 + x] = base + stripe;
            }
        }
        g
    }

    fn values() -> LightShapingValues {
        LightShapingValues {
            brighten: 60.0,
            darken: 60.0,
            size: 8.0,
            follow_edges: 50.0,
            protect_highlights: 0.0,
        }
    }

    fn mean(g: &GrayF32, xs: core::ops::Range<usize>, ys: core::ops::Range<usize>) -> f32 {
        let mut s = 0.0;
        let mut n = 0.0;
        for y in ys {
            for x in xs.clone() {
                s += g.data[y * g.w as usize + x];
                n += 1.0;
            }
        }
        s / n
    }

    #[test]
    fn light_area_gets_lighter_and_its_surroundings_darker() {
        let src = scene();
        let mut g = src.clone();
        let sigma = sigma_px(8.0, 128.0);
        apply(
            &mut g,
            &values(),
            &Field::constant(0.6),
            &Field::constant(0.6),
            sigma,
        );
        assert!(mean(&g, 36..52, 50..80) > mean(&src, 36..52, 50..80) + 0.01);
        let (inside, outside) = (mean(&g, 66..80, 50..80), mean(&src, 66..80, 50..80));
        assert!(inside < outside - 0.002, "{outside} → {inside}");
    }

    #[test]
    fn fine_texture_keeps_its_contrast() {
        // The stripes inside the light pool keep about their amplitude (no clarity effect).
        let src = scene();
        let mut g = src.clone();
        let sigma = sigma_px(8.0, 128.0);
        apply(
            &mut g,
            &values(),
            &Field::constant(0.6),
            &Field::constant(0.6),
            sigma,
        );
        let amp = |im: &GrayF32| (im.data[64 * 128 + 40] - im.data[64 * 128 + 42]).abs();
        let (a0, a1) = (amp(&src), amp(&g));
        assert!((a1 - a0).abs() < 0.25 * a0, "stripe contrast {a0} → {a1}");
    }

    #[test]
    fn zero_strength_is_identity() {
        let mut g = scene();
        let before = g.clone();
        apply(
            &mut g,
            &values(),
            &Field::constant(0.0),
            &Field::constant(0.0),
            10.0,
        );
        assert_eq!(g, before);
    }

    #[test]
    fn flat_image_stays_flat() {
        let mut g = GrayF32 {
            w: 64,
            h: 64,
            data: vec![0.4; 64 * 64],
        };
        apply(
            &mut g,
            &values(),
            &Field::constant(1.0),
            &Field::constant(1.0),
            5.0,
        );
        assert!(g.data.iter().all(|&v| (v - 0.4).abs() < 1e-5));
    }

    #[test]
    fn protection_holds_highlights_back() {
        let a = shift(0.95, 0.8, 0.1, 1.0, 1.0, 0.0);
        let b = shift(0.95, 0.8, 0.1, 1.0, 1.0, 1.0);
        assert!(a > 0.0 && b < 0.25 * a, "{a} {b}");
        assert_eq!(shift(1.0, 0.8, 0.1, 1.0, 1.0, 1.0), 0.0);
        // The light map never leaves 0..1.
        assert!(0.02 + shift(0.02, 0.4, -0.2, 1.0, 1.0, 0.0) > 0.0);
        assert!(0.99 + shift(0.99, 0.6, 0.2, 1.0, 1.0, 0.0) < 1.0);
    }
}
