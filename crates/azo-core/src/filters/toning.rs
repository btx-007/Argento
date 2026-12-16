//! Toning (BUILD_PLAN §6.9): gray `L` → tinted linear RGB with unchanged luminance.
//!
//! * `pivot = 0.5 + 0.35 b`; `w_silver = 1 − smooth(0, 2·pivot, L)`; `w_paper = smooth(2·pivot − 1, 1, L)`.
//! * Tints `C_s = hsl(hs, 1, 0.5)`, `C_p = hsl(hp, 1, 0.5)` converted to linear RGB.
//! * `chroma = k · (ts·w_silver·(C_s − luma(C_s)) + tp·w_paper·(C_p − luma(C_p)))`.
//! * `RGB = linear(L) + 0.35 · chroma`.
//!
//! `chroma` has zero luminance by construction, so `luma709(RGB) = linear(L)` before clamping. The
//! "re-normalise, clamp" step is done by shrinking the chroma (same hue) just enough that every channel
//! stays in 0..1, which keeps the luminance exact (see `docs/tuning.md`).

use crate::color::{luma709, srgb_to_linear};
use crate::image::{GrayF32, ImageF32};
use crate::math::{floorf, smooth};
use crate::par;
use crate::settings::Toning;

/// Toning parameters as fractions (`k`, `ts`, `tp` 0..1, `b` −1..1, hues in degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToningParams {
    pub strength: f32,
    pub silver_hue: f32,
    pub silver_toning: f32,
    pub paper_hue: f32,
    pub paper_toning: f32,
    pub balance: f32,
}

impl ToningParams {
    /// From the settings section (slider percentages).
    pub fn from_settings(t: &Toning) -> Self {
        Self {
            strength: t.strength / 100.0,
            silver_hue: t.silver_hue,
            silver_toning: t.silver_toning / 100.0,
            paper_hue: t.paper_hue,
            paper_toning: t.paper_toning / 100.0,
            balance: (t.balance / 100.0).clamp(-1.0, 1.0),
        }
    }

    /// True when toning leaves the image gray.
    pub fn is_neutral(&self) -> bool {
        self.strength == 0.0 || (self.silver_toning == 0.0 && self.paper_toning == 0.0)
    }
}

/// Fully saturated hue (HSL with S = 1, L = 0.5) as sRGB-encoded values.
pub fn hue_srgb(h_deg: f32) -> [f32; 3] {
    let h = (h_deg - 360.0 * floorf(h_deg / 360.0)) / 30.0;
    [0.0f32, 8.0, 4.0].map(|n| {
        let k = n + h;
        let k = k - 12.0 * floorf(k / 12.0);
        0.5 - 0.5 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

/// Zero-luminance chroma direction of a hue (linear RGB).
fn chroma_of(h_deg: f32) -> [f32; 3] {
    let c = hue_srgb(h_deg).map(srgb_to_linear);
    let y = luma709(c);
    c.map(|v| v - y)
}

/// Adds `0.35 · chroma` to gray `y`, shrinking it so all channels stay in 0..1 (luminance stays `y`).
#[inline]
pub fn tint(y: f32, chroma: [f32; 3]) -> [f32; 3] {
    let mut lambda = 1.0f32;
    for c in chroma {
        let d = 0.35 * c;
        if d > 0.0 {
            lambda = lambda.min((1.0 - y) / d);
        } else if d < 0.0 {
            lambda = lambda.min(y / -d);
        }
    }
    let lambda = lambda.max(0.0);
    // The final clamp only removes float rounding (≤ 1e-7), so luminance stays exact for practical purposes.
    chroma.map(|c| (y + lambda * 0.35 * c).clamp(0.0, 1.0))
}

/// Tones `l` into linear RGB.
pub fn apply(l: &GrayF32, p: &ToningParams) -> ImageF32 {
    let mut out = l.to_linear_rgb();
    if p.is_neutral() {
        return out;
    }
    let cs = chroma_of(p.silver_hue).map(|v| v * p.strength * p.silver_toning);
    let cp = chroma_of(p.paper_hue).map(|v| v * p.strength * p.paper_toning);
    let pivot = 0.5 + 0.35 * p.balance;
    par::for_each_chunk_mut(&mut out.data, |start, chunk| {
        for (j, px) in chunk.iter_mut().enumerate() {
            let lv = l.data[start + j].clamp(0.0, 1.0);
            let ws = 1.0 - smooth(0.0, 2.0 * pivot, lv);
            let wp = smooth(2.0 * pivot - 1.0, 1.0, lv);
            let chroma = [0, 1, 2].map(|c| ws * cs[c] + wp * cp[c]);
            *px = tint(px[0], chroma);
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::tonings::TONINGS;
    use crate::settings::Toning;
    use alloc::vec::Vec;

    fn ramp() -> GrayF32 {
        let data: Vec<f32> = (0..=200).map(|i| i as f32 / 200.0).collect();
        GrayF32 {
            w: data.len() as u32,
            h: 1,
            data,
        }
    }

    #[test]
    fn hues() {
        assert_eq!(hue_srgb(0.0), [1.0, 0.0, 0.0]);
        assert_eq!(hue_srgb(120.0), [0.0, 1.0, 0.0]);
        assert_eq!(hue_srgb(240.0), [0.0, 0.0, 1.0]);
        assert_eq!(hue_srgb(60.0), [1.0, 1.0, 0.0]);
    }

    #[test]
    fn every_toning_preset_preserves_luminance() {
        let l = ramp();
        for preset in TONINGS {
            let mut t = Toning::default();
            preset.apply_to(&mut t);
            t.strength = 100.0;
            let rgb = apply(&l, &ToningParams::from_settings(&t));
            for (px, &lv) in rgb.data.iter().zip(&l.data) {
                let d = (luma709(*px) - srgb_to_linear(lv)).abs();
                assert!(d < 1e-3, "{}: Δluma {d} at L {lv}", preset.name);
                assert!(px.iter().all(|v| (0.0..=1.0).contains(v)));
            }
        }
    }

    #[test]
    fn toning_tints_and_neutral_stays_gray() {
        let l = ramp();
        let mut t = Toning::default();
        assert_eq!(
            apply(&l, &ToningParams::from_settings(&t)),
            l.to_linear_rgb()
        );
        // Warm silver tone: mid-dark pixels get more red than blue.
        t.strength = 100.0;
        t.silver_hue = 30.0;
        t.silver_toning = 80.0;
        let rgb = apply(&l, &ToningParams::from_settings(&t));
        let px = rgb.data[60];
        assert!(px[0] > px[2], "{px:?}");
    }
}
