//! Basic Adjustments (BUILD_PLAN §6.3, manual p.397–398): four groups applied in this order.
//!
//! 1. Brightness group: [`brightness`], [`tone_band`] (highlights / midtones / shadows), [`dynamic_brightness`].
//! 2. Contrast group (pivot `p` = mean `L`, measured on the proxy): [`contrast`], [`amplify`] (whites, blacks),
//!    [`soft_contrast`].
//! 3. Structure group: [`structure`].
//! 4. Tonality protection: [`protect`].
//!
//! Every slider is a [`Field`] (global value + local delta, `t = v / 100`). A field that is 0 everywhere
//! leaves the image bit-identical. Results are clamped to 0..1 after every step. Radii are given as a
//! percentage of the short image side `S`, so the proxy and the full-resolution render agree.

use super::{map_field, sigmoid_clip, w_h, w_m, w_s};
use crate::blur::{gaussian_blur, guided_filter};
use crate::image::GrayF32;
use crate::local::field::Field;
use crate::math::{clamp01, lerp, powf, roundf, smooth};
use crate::par;

/// `L^(2^(−0.9·t))`: the brightness curve, also used by dynamic brightness.
#[inline]
fn bright_curve(v: f32, t: f32) -> f32 {
    powf(clamp01(v), powf(2.0, -0.9 * t))
}

/// Brightness: `L = L^(2^(−0.9·t))`. `t` > 0 brightens, < 0 darkens; black and white stay fixed.
pub fn brightness(l: &mut GrayF32, t: &Field) {
    if let Some(tc) = t.as_constant() {
        if tc == 0.0 {
            return;
        }
        // One exponent for the whole image: tabulated power (relative error < 3e-6), much cheaper
        // than a `powf` per pixel in the wasm plug-in.
        let pow = crate::tables::PowFixed::new(powf(2.0, -0.9 * tc));
        par::for_each_chunk_mut(&mut l.data, |_, chunk| {
            for v in chunk {
                *v = clamp01(pow.pow(clamp01(*v)));
            }
        });
        return;
    }
    map_field(l, t, |_, v, t| bright_curve(v, t));
}

/// Which tone band [`tone_band`] works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    Highlights,
    Midtones,
    Shadows,
}

/// Highlights / midtones / shadows: `L += 0.25 · t · w(L) · (t > 0 ? 1 − L : L)` with the band's weight
/// `wH` / `wM` / `wS`. Moving towards white is limited by `1 − L`, towards black by `L`, so it never clips.
pub fn tone_band(l: &mut GrayF32, band: Band, t: &Field) {
    let w = match band {
        Band::Highlights => w_h,
        Band::Midtones => w_m,
        Band::Shadows => w_s,
    };
    map_field(l, t, |_, v, t| {
        let room = if t > 0.0 { 1.0 - v } else { v };
        clamp01(v + 0.25 * t * w(v) * room)
    });
}

/// Dynamic brightness: brightness curve on an edge-aware base layer, detail kept.
/// `B = guided_filter(L, L, r = 2 % S, eps = 0.01)`, `D = L − B`, `L = B^(2^(−0.9 t)) + D`.
pub fn dynamic_brightness(l: &mut GrayF32, t: &Field, radii: Radii) {
    if t.is_zero() {
        return;
    }
    let r = roundf(radii.px(2.0, l)).max(1.0) as usize;
    let base = guided_filter(l, l, r, 0.01);
    map_field(l, t, |i, v, t| {
        let b = base.data[i];
        clamp01(bright_curve(b, t) + (v - b))
    });
}

/// Contrast around pivot `p`: `L = p + (L − p)·(1 + t)`, then a soft clip.
///
/// The soft clip `sigmoid_clip` is blended in only outside 0.05..0.95 (weight rises from 0 at 0.05 to 1 at 0,
/// and from 0 at 0.95 to 1 at 1) so midtones are not flattened (§6.3). Result is clamped to 0..1.
pub fn contrast(l: &mut GrayF32, t: &Field, pivot: f32) {
    map_field(l, t, |_, v, t| {
        clamp01(soft_clip_ends(pivot + (v - pivot) * (1.0 + t)))
    });
}

/// Blends `sigmoid_clip` in near and beyond the ends of the range.
#[inline]
fn soft_clip_ends(y: f32) -> f32 {
    let b = (1.0 - smooth(0.0, 0.05, y)).max(smooth(0.95, 1.0, y));
    if b == 0.0 {
        y
    } else {
        lerp(y, sigmoid_clip(y), b)
    }
}

/// Amplify whites and blacks, adaptive per area. Local mean `μ = gaussian(L, σ = 3 % S)` (computed once,
/// shared by both):
/// * whites: `L += 1.2 · t · max(0, L − μ) · wH(L)`
/// * blacks: `L −= 1.2 · t · max(0, μ − L) · wS(L)`
pub fn amplify(l: &mut GrayF32, whites: &Field, blacks: &Field, radii: Radii) {
    if whites.is_zero() && blacks.is_zero() {
        return;
    }
    let mu = gaussian_blur(l, radii.px(3.0, l));
    map_field(l, whites, |i, v, t| {
        clamp01(v + 1.2 * t * (v - mu.data[i]).max(0.0) * w_h(v))
    });
    map_field(l, blacks, |i, v, t| {
        clamp01(v - 1.2 * t * (mu.data[i] - v).max(0.0) * w_s(v))
    });
}

/// Soft contrast: contrast on a blurred base, added as a difference (diffuse, gentle).
/// `B = gaussian(L, σ = 4 % S)`, `B' = p + (B − p)(1 + 0.8 t)`, `L += B' − B`.
pub fn soft_contrast(l: &mut GrayF32, t: &Field, pivot: f32, radii: Radii) {
    if t.is_zero() {
        return;
    }
    let base = gaussian_blur(l, radii.px(4.0, l));
    // B' − B = (B − p) · 0.8 t
    map_field(l, t, |i, v, t| {
        clamp01(v + (base.data[i] - pivot) * 0.8 * t)
    });
}

/// Structure sliders (fractions, `t = v / 100`).
#[derive(Clone, Debug)]
pub struct StructureParams {
    pub structure: Field,
    pub highlights: f32,
    pub midtones: f32,
    pub shadows: f32,
    pub fine: Field,
    /// Proxy scale (proxy pixels per full-resolution pixel), for the fixed 1.2 px fine-detail radius.
    pub scale: f32,
    /// How the 0.6 % structure radius becomes pixels.
    pub radii: Radii,
}

/// How blur radii given as a percentage of the short side `S` become pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radii {
    /// Short side `S` of the whole canvas in render pixels; `None` = this image's short side.
    /// A tile passes the canvas size so its blur radii match a whole-image render.
    pub short: Option<f32>,
    /// Largest blur size in pixels (σ of a gaussian, radius of a box); `None` = no limit. Only the
    /// filter plug-in sets it, because a blur must not reach past the tile border PhotoCraft provides.
    pub max_px: Option<f32>,
}

impl Radii {
    /// `percent` % of `S` in pixels (`S` = `short`, or the image's own short side), at most `max_px`.
    #[inline]
    pub fn px(&self, percent: f32, l: &GrayF32) -> f32 {
        let v = percent * self.short.unwrap_or_else(|| l.w.min(l.h) as f32) / 100.0;
        self.max_px.map_or(v, |m| v.min(m))
    }
}

/// Structure: detail layers added back with tone-dependent strength.
/// `D_mid = L − gaussian(L, 0.6 % S)`, `D_fine = L − gaussian(L, 1.2 px · scale)`,
/// `s(L) = t_structure + t_hi·wH + t_mid·wM + t_sh·wS`, `L += 1.5 · s · D_mid`, `L += 2 · t_fine · D_fine`;
/// each addition is clamped to ±0.25 (halo guard). Negative values soften.
pub fn structure(l: &mut GrayF32, p: &StructureParams) {
    let band_on = p.highlights != 0.0 || p.midtones != 0.0 || p.shadows != 0.0;
    if !p.structure.is_zero() || band_on {
        let blur = gaussian_blur(l, p.radii.px(0.6, l));
        let (th, tm, ts) = (p.highlights, p.midtones, p.shadows);
        let field = &p.structure;
        par::for_each_chunk_mut(&mut l.data, |start, chunk| {
            for (j, v) in chunk.iter_mut().enumerate() {
                let i = start + j;
                let s = field.at(i) + th * w_h(*v) + tm * w_m(*v) + ts * w_s(*v);
                if s != 0.0 {
                    *v = clamp01(*v + (1.5 * s * (*v - blur.data[i])).clamp(-0.25, 0.25));
                }
            }
        });
    }
    if !p.fine.is_zero() {
        let blur = gaussian_blur(l, 1.2 * p.scale);
        map_field(l, &p.fine, |i, v, t| {
            clamp01(v + (2.0 * t * (v - blur.data[i])).clamp(-0.25, 0.25))
        });
    }
}

/// Structure with a free blur radius: `L += clamp(1.5 · t · (L − gaussian(L, σ)), ±0.25)`, σ = `sigma_pct` % of
/// the short side. The same formula as the structure slider of [`structure`] (which has σ = 0.6 %); Colorazo's
/// local-contrast filters use other radii. A field that is 0 everywhere leaves `l` untouched.
pub fn structure_at(l: &mut GrayF32, t: &Field, sigma_pct: f32, radii: Radii) {
    if t.is_zero() {
        return;
    }
    let blur = gaussian_blur(l, radii.px(sigma_pct, l));
    map_field(l, t, |i, v, t| {
        clamp01(v + (1.5 * t * (v - blur.data[i])).clamp(-0.25, 0.25))
    });
}

/// Tonality protection, `ps`, `ph` as fractions 0..1:
/// * shadows, for `L < 0.2`: `L += ps · (0.2·(L/0.2)^0.6 − L)` (lifts and opens dense blacks)
/// * highlights, for `L > 0.8`: `L −= ph · (L − (1 − 0.2·((1−L)/0.2)^0.6))`
pub fn protect(l: &mut GrayF32, shadows: f32, highlights: f32) {
    // x^0.6, tabulated (relative error < 3e-6).
    let pow = crate::tables::PowFixed::new(0.6);
    let powf = |x: f32, _: f32| pow.pow(x);
    map_field(l, &Field::constant(shadows), |_, v, ps| {
        if v < 0.2 {
            v + ps * (0.2 * powf(v / 0.2, 0.6) - v)
        } else {
            v
        }
    });
    map_field(l, &Field::constant(highlights), |_, v, ph| {
        if v > 0.8 {
            v - ph * (v - (1.0 - 0.2 * powf((1.0 - v) / 0.2, 0.6)))
        } else {
            v
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// A 256×256 test image with gradients and texture (big enough for the 0.6 % structure radius).
    fn photo() -> GrayF32 {
        let (w, h) = (256u32, 256u32);
        let mut g = GrayF32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let tex = if (x / 3 + y / 3) % 2 == 0 {
                    0.06
                } else {
                    -0.06
                };
                g.data[(y * w + x) as usize] = clamp01(x as f32 / 255.0 * 0.9 + 0.05 + tex);
            }
        }
        g
    }

    fn std_dev(g: &GrayF32) -> f32 {
        let m = g.mean();
        libm::sqrtf(g.data.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / g.data.len() as f32)
    }

    fn percentile(g: &GrayF32, p: f32) -> f32 {
        let mut v: Vec<f32> = g.data.clone();
        v.sort_by(f32::total_cmp);
        v[((v.len() - 1) as f32 * p) as usize]
    }

    fn c(v: f32) -> Field {
        Field::constant(v)
    }

    #[test]
    fn zero_is_bit_identical() {
        let orig = photo();
        let mut g = orig.clone();
        brightness(&mut g, &c(0.0));
        for b in [Band::Highlights, Band::Midtones, Band::Shadows] {
            tone_band(&mut g, b, &c(0.0));
        }
        dynamic_brightness(&mut g, &c(0.0), Radii::default());
        contrast(&mut g, &c(0.0), 0.5);
        amplify(&mut g, &c(0.0), &c(0.0), Radii::default());
        soft_contrast(&mut g, &c(0.0), 0.5, Radii::default());
        structure(
            &mut g,
            &StructureParams {
                structure: c(0.0),
                highlights: 0.0,
                midtones: 0.0,
                shadows: 0.0,
                fine: c(0.0),
                scale: 1.0,
                radii: Radii::default(),
            },
        );
        protect(&mut g, 0.0, 0.0);
        assert_eq!(g, orig);
    }

    #[test]
    fn brightness_raises_mean() {
        let mut g = photo();
        let before = g.mean();
        brightness(&mut g, &c(0.5));
        assert!(g.mean() > before);
    }

    #[test]
    fn contrast_raises_std_dev() {
        let mut g = photo();
        let before = std_dev(&g);
        let p = g.mean();
        contrast(&mut g, &c(0.5), p);
        assert!(std_dev(&g) > before);
    }

    #[test]
    fn tone_bands_move_their_own_tones() {
        let orig = photo();
        for (band, dark, bright) in [
            (Band::Shadows, true, false),
            (Band::Highlights, false, true),
        ] {
            let mut g = orig.clone();
            tone_band(&mut g, band, &c(1.0));
            let changed = |lo: f32, hi: f32| {
                orig.data
                    .iter()
                    .zip(&g.data)
                    .filter(|(o, _)| (lo..hi).contains(*o))
                    .any(|(o, n)| n > o)
            };
            assert_eq!(changed(0.0, 0.3), dark, "{band:?} shadows");
            assert_eq!(changed(0.75, 1.0), bright, "{band:?} highlights");
        }
        let mut g = orig.clone();
        tone_band(&mut g, Band::Midtones, &c(-1.0));
        assert!(g.mean() < orig.mean());
    }

    #[test]
    fn dynamic_brightness_lifts_and_keeps_detail() {
        let orig = photo();
        let mut g = orig.clone();
        dynamic_brightness(&mut g, &c(0.6), Radii::default());
        assert!(g.mean() > orig.mean());
        // Local detail (checker texture) survives: neighbouring pixels still differ.
        let i = (128 * 256 + 80) as usize;
        assert!((g.data[i] - g.data[i + 3]).abs() > 0.05);
    }

    #[test]
    fn amplify_whites_raises_only_the_top() {
        let orig = photo();
        let mut g = orig.clone();
        amplify(&mut g, &c(1.0), &c(0.0), Radii::default());
        assert!(percentile(&g, 0.95) > percentile(&orig, 0.95));
        assert_eq!(percentile(&g, 0.05), percentile(&orig, 0.05));
        assert_eq!(percentile(&g, 0.25), percentile(&orig, 0.25));

        let mut g = orig.clone();
        amplify(&mut g, &c(0.0), &c(1.0), Radii::default());
        assert!(percentile(&g, 0.05) < percentile(&orig, 0.05));
        assert_eq!(percentile(&g, 0.95), percentile(&orig, 0.95));
    }

    #[test]
    fn soft_contrast_and_structure_signs() {
        let orig = photo();
        let p = orig.mean();
        let mut g = orig.clone();
        soft_contrast(&mut g, &c(1.0), p, Radii::default());
        assert!(std_dev(&g) > std_dev(&orig));

        let sp = |t: f32| StructureParams {
            structure: c(t),
            highlights: 0.0,
            midtones: 0.0,
            shadows: 0.0,
            fine: c(0.0),
            scale: 1.0,
            radii: Radii::default(),
        };
        // Texture contrast = mean |difference| between horizontal neighbours.
        let tex = |g: &GrayF32| g.data.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>();
        let mut more = orig.clone();
        structure(&mut more, &sp(1.0));
        let mut less = orig.clone();
        structure(&mut less, &sp(-1.0));
        assert!(tex(&more) > tex(&orig));
        assert!(tex(&less) < tex(&orig));

        // A band slider alone works too.
        let mut hi = orig.clone();
        structure(
            &mut hi,
            &StructureParams {
                highlights: 1.0,
                ..sp(0.0)
            },
        );
        assert_ne!(hi, orig);
        let mut fine = orig.clone();
        structure(
            &mut fine,
            &StructureParams {
                fine: c(1.0),
                ..sp(0.0)
            },
        );
        assert!(tex(&fine) > tex(&orig));

        // structure_at with σ = 0.6 % is exactly the structure slider.
        let mut a = orig.clone();
        structure(&mut a, &sp(0.7));
        let mut b = orig.clone();
        structure_at(&mut b, &c(0.7), 0.6, Radii::default());
        assert_eq!(a, b);
        // A wider radius changes the result; 0 changes nothing.
        let mut wide = orig.clone();
        structure_at(&mut wide, &c(0.7), 3.0, Radii::default());
        assert_ne!(wide, a);
        let mut none = orig.clone();
        structure_at(&mut none, &c(0.0), 3.0, Radii::default());
        assert_eq!(none, orig);
    }

    #[test]
    fn protection_opens_blacks_and_whites() {
        let mut g = GrayF32 {
            w: 4,
            h: 1,
            data: alloc::vec![0.02, 0.5, 0.98, 0.1],
        };
        protect(&mut g, 1.0, 1.0);
        assert!(g.data[0] > 0.02);
        assert_eq!(g.data[1], 0.5);
        assert!(g.data[2] < 0.98);
    }

    #[test]
    fn black_and_white_images_stay_finite() {
        for v in [0.0f32, 1.0] {
            for t in [-1.0f32, -0.5, 0.5, 1.0] {
                let mut g = GrayF32 {
                    w: 8,
                    h: 8,
                    data: alloc::vec![v; 64],
                };
                let p = g.mean();
                brightness(&mut g, &c(t));
                tone_band(&mut g, Band::Shadows, &c(t));
                dynamic_brightness(&mut g, &c(t), Radii::default());
                contrast(&mut g, &c(t), p);
                amplify(&mut g, &c(t.abs()), &c(t.abs()), Radii::default());
                soft_contrast(&mut g, &c(t), p, Radii::default());
                structure(
                    &mut g,
                    &StructureParams {
                        structure: c(t),
                        highlights: t,
                        midtones: t,
                        shadows: t,
                        fine: c(t),
                        scale: 1.0,
                        radii: Radii::default(),
                    },
                );
                protect(&mut g, t.abs(), t.abs());
                assert!(g
                    .data
                    .iter()
                    .all(|x| x.is_finite() && (0.0..=1.0).contains(x)));
            }
        }
    }
}
