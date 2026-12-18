//! Dodge & Burn (shared by Silverazo and Colorazo; the user's idea, 2026-12-17).
//!
//! Finds small areas that are darker or brighter than their surroundings and pushes them further: the
//! darker ones get darker (burn), the brighter ones brighter (dodge), like a printer dodging and burning by
//! hand. Works on the sRGB-encoded tone `L` (0..1). With `σ` = size % of the short side in pixels:
//!
//! 1. Surroundings `B = gaussian(L, σ)`; difference `d = L − B`. Areas much larger than `σ` become part of
//!    `B`, so only spots of about the chosen size (and smaller) have a large `d`.
//! 2. Threshold `θ = 0.15 · threshold/100`; gate `g = smooth(θ, θ + 0.03, |d|)` keeps only spots that differ
//!    clearly from their surroundings (noise and flat areas stay as they are).
//! 3. Soft selection, sharp detail: `e = d · gaussian(g, σ/4)`. The selection fades out softly around a
//!    spot, while the spot itself keeps its own sharp outline (blurring `d · g` instead made spots smudgy).
//! 4. `k = 2.5 · burn/100` where `e < 0`, `2.5 · dodge/100` where `e > 0` (per pixel, local adjustments
//!    included). Burn: `L' = L · exp(k·e / max(B, 0.05))`; dodge: `1 − L' = (1 − L) · exp(−k·e / max(1 − B, 0.05))`.
//!    For small changes both are `L' ≈ L + k·e`: the spot's difference to its surroundings grows by up to
//!    3.5 × at 100 %. The exponential form never clips to pure black or white.
//!
//! The blurs reach `2σ + 2·σ/4` = [`reach`] pixels, which tiles add as margin.

use crate::blur::gaussian_blur;
use crate::image::GrayF32;
use crate::local::field::Field;
use crate::math::{expf, smooth};
use crate::par;
use crate::settings::DodgeBurnValues;

/// Largest threshold, as a difference in `L` (threshold 100 %).
const MAX_THRESHOLD: f32 = 0.15;
/// Width of the soft step above the threshold.
const GATE_WIDTH: f32 = 0.03;
/// Strength at 100 %: the spot's difference to its surroundings grows by this factor (plus the original).
const GAIN: f32 = 2.5;
/// Lower limit of the surroundings in the burn and dodge divisors (keeps deep shadows and highlights calm).
const FLOOR: f32 = 0.05;

/// The blur size `σ` in pixels for a canvas with short side `short` (at least half a pixel).
pub fn sigma_px(size_pct: f32, short: f32) -> f32 {
    (size_pct * short / 100.0).max(0.5)
}

/// How far the filter's blurs reach, in pixels (2σ of both blurs).
pub fn reach(size_pct: f32, short: f32) -> f32 {
    2.5 * sigma_px(size_pct, short)
}

/// True when the filter changes nothing (both strengths 0 everywhere).
pub fn is_identity(burn: &Field, dodge: &Field) -> bool {
    burn.is_zero() && dodge.is_zero()
}

/// The emphasis `e` of every pixel (steps 1–3), plus the surroundings `B`. `sigma` in pixels.
pub fn emphasis(l: &GrayF32, v: &DodgeBurnValues, sigma: f32) -> (GrayF32, GrayF32) {
    let sigma = sigma.max(0.5);
    let base = gaussian_blur(l, sigma);
    let theta = MAX_THRESHOLD * (v.threshold / 100.0).clamp(0.0, 1.0);
    let mut gate = GrayF32::new(l.w, l.h);
    par::for_each_chunk_mut(&mut gate.data, |start, chunk| {
        for (j, out) in chunk.iter_mut().enumerate() {
            let d = l.data[start + j] - base.data[start + j];
            *out = smooth(theta, theta + GATE_WIDTH, d.abs());
        }
    });
    let mut e = gaussian_blur(&gate, sigma * 0.25);
    par::for_each_chunk_mut(&mut e.data, |start, chunk| {
        for (j, out) in chunk.iter_mut().enumerate() {
            *out *= l.data[start + j] - base.data[start + j];
        }
    });
    (e, base)
}

/// New tone of one pixel (step 4). `k_burn`, `k_dodge` = strengths as fractions (0..1).
#[inline]
pub fn tone(l: f32, base: f32, e: f32, k_burn: f32, k_dodge: f32) -> f32 {
    if e < 0.0 {
        let k = GAIN * k_burn.max(0.0);
        l * expf(k * e / base.max(FLOOR))
    } else if e > 0.0 {
        let k = GAIN * k_dodge.max(0.0);
        1.0 - (1.0 - l) * expf(-k * e / (1.0 - base).max(FLOOR))
    } else {
        l
    }
}

/// Applies Dodge & Burn to `l` in place. `burn` and `dodge` are fractions (slider / 100) with local
/// deltas; `sigma` = the size in render pixels ([`sigma_px`] of the whole canvas's short side, so tiles
/// match a whole render; the plug-in may cap it).
pub fn apply(l: &mut GrayF32, v: &DodgeBurnValues, burn: &Field, dodge: &Field, sigma: f32) {
    if is_identity(burn, dodge) {
        return;
    }
    let (e, base) = emphasis(l, v, sigma);
    par::for_each_chunk_mut(&mut l.data, |start, chunk| {
        for (j, px) in chunk.iter_mut().enumerate() {
            let i = start + j;
            *px = tone(*px, base.data[i], e.data[i], burn.at(i), dodge.at(i)).clamp(0.0, 1.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// 64 × 64 gray 0.5 with a 4 × 4 dark spot (0.35) and a 4 × 4 bright spot (0.65).
    fn spots() -> GrayF32 {
        let mut g = GrayF32 {
            w: 64,
            h: 64,
            data: vec![0.5; 64 * 64],
        };
        for y in 14..18 {
            for x in 14..18 {
                g.data[y * 64 + x] = 0.35;
                g.data[(y + 32) * 64 + x + 32] = 0.65;
            }
        }
        g
    }

    fn values() -> DodgeBurnValues {
        DodgeBurnValues {
            burn: 50.0,
            dodge: 50.0,
            size: 6.0,
            threshold: 20.0,
        }
    }

    #[test]
    fn darker_spot_gets_darker_brighter_spot_brighter() {
        let mut g = spots();
        apply(
            &mut g,
            &values(),
            &Field::constant(0.5),
            &Field::constant(0.5),
            3.84,
        );
        let dark = g.data[15 * 64 + 15];
        let bright = g.data[47 * 64 + 47];
        assert!(dark < 0.30, "dark spot {dark}");
        assert!(bright > 0.70, "bright spot {bright}");
        // Far from the spots the flat gray stays put.
        assert!((g.data[2 * 64 + 60] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn burn_only_and_dodge_only() {
        let mut g = spots();
        apply(
            &mut g,
            &values(),
            &Field::constant(0.5),
            &Field::constant(0.0),
            3.84,
        );
        assert!(g.data[15 * 64 + 15] < 0.30);
        assert!(
            (g.data[47 * 64 + 47] - 0.65).abs() < 0.02,
            "dodge 0 leaves the bright spot"
        );
        let mut g = spots();
        apply(
            &mut g,
            &values(),
            &Field::constant(0.0),
            &Field::constant(0.5),
            3.84,
        );
        assert!(
            (g.data[15 * 64 + 15] - 0.35).abs() < 0.02,
            "burn 0 leaves the dark spot"
        );
        assert!(g.data[47 * 64 + 47] > 0.70);
    }

    #[test]
    fn zero_strength_is_identity() {
        let mut g = spots();
        let before = g.clone();
        apply(
            &mut g,
            &values(),
            &Field::constant(0.0),
            &Field::constant(0.0),
            3.84,
        );
        assert_eq!(g, before);
    }

    #[test]
    fn small_differences_below_the_threshold_stay() {
        // A spot only 0.01 darker than its surroundings is below the 20 % threshold (θ = 0.03).
        let mut g = GrayF32 {
            w: 64,
            h: 64,
            data: vec![0.5; 64 * 64],
        };
        for y in 30..34 {
            for x in 30..34 {
                g.data[y * 64 + x] = 0.49;
            }
        }
        let before = g.clone();
        apply(
            &mut g,
            &values(),
            &Field::constant(1.0),
            &Field::constant(1.0),
            3.84,
        );
        let diff = g
            .data
            .iter()
            .zip(&before.data)
            .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(diff < 1e-4, "changed by {diff}");
    }

    #[test]
    fn never_clips_and_stays_monotonic_at_full_strength() {
        for &(l, b) in &[(0.02, 0.4), (0.3, 0.6), (0.98, 0.5), (0.7, 0.4)] {
            let e = l - b;
            let out = tone(l, b, e, 1.0, 1.0);
            assert!(out > 0.0 && out < 1.0, "{l} {b} → {out}");
            if e < 0.0 {
                assert!(out < l);
            } else {
                assert!(out > l);
            }
        }
    }

    #[test]
    fn local_strength_field_limits_the_effect() {
        // Burn only in the left half (delta −0.5 on the right cancels the global 0.5).
        let mut g = spots();
        let mut delta = GrayF32::new(64, 64);
        for y in 0..64 {
            for x in 32..64 {
                delta.data[y * 64 + x] = -0.5;
            }
        }
        let burn = Field {
            global: 0.5,
            delta: Some(delta),
        };
        // Move the dark spot copy to the right half too.
        for y in 14..18 {
            for x in 46..50 {
                g.data[y * 64 + x] = 0.35;
            }
        }
        apply(&mut g, &values(), &burn, &Field::constant(0.0), 3.84);
        assert!(g.data[15 * 64 + 15] < 0.30);
        assert!((g.data[15 * 64 + 47] - 0.35).abs() < 1e-6);
    }
}
