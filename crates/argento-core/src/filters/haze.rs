//! Haze removal (BUILD_PLAN §6.6, manual p.398): dark-channel dehazing on linear RGB, before the B&W
//! conversion. `t` = intensity / 100.
//!
//! 1. Dark channel `dc = min_filter(min(R, G, B), r = 0.7 % S)`, refined with a guided filter
//!    (r = 2 % S, guide = luminance, eps = 1e-3) so it follows edges.
//! 2. Atmospheric light `A` = mean of the brightest 0.1 % of `dc` (a single value). It is measured on the
//!    proxy and reused at full resolution so preview and export match.
//! 3. Transmission `T = max(0.25, 1 − 0.9 · t · dc / A)`.
//! 4. `J = (I − A)/T + A` per channel, then a mild local-contrast boost `J += 0.3 t (J − gaussian(J, 1 % S))`.
//! 5. Clamp to 0..1.

use crate::blur::{gaussian_blur, guided_filter, min_filter};
use crate::color::luma709;
use crate::image::{GrayF32, ImageF32};
use crate::math::{clamp01, roundf};
use crate::par;
use alloc::vec::Vec;

/// Atmospheric light `A` of an image (mean of the brightest 0.1 % of its refined dark channel).
pub fn atmospheric_light(src: &ImageF32) -> f32 {
    light_from_dark_channel(&dark_channel(src, None))
}

fn light_from_dark_channel(dc: &GrayF32) -> f32 {
    let mut v: Vec<f32> = dc.data.clone();
    if v.is_empty() {
        return 1.0;
    }
    let n = (v.len() / 1000).max(1);
    let k = v.len() - n;
    v.select_nth_unstable_by(k, f32::total_cmp);
    let top = &v[k..];
    (top.iter().map(|&x| x as f64).sum::<f64>() / top.len() as f64) as f32
}

/// `percent` % of the short side in pixels.
fn pct(percent: f32, src: &ImageF32, short: Option<f32>) -> f32 {
    percent * short.unwrap_or_else(|| src.w.min(src.h) as f32) / 100.0
}

/// Refined dark channel.
fn dark_channel(src: &ImageF32, short: Option<f32>) -> GrayF32 {
    let mut min_rgb = GrayF32::new(src.w, src.h);
    let mut lum = GrayF32::new(src.w, src.h);
    par::for_each_chunk_mut(&mut min_rgb.data, |start, chunk| {
        for (j, v) in chunk.iter_mut().enumerate() {
            let p = src.data[start + j];
            *v = p[0].min(p[1]).min(p[2]);
        }
    });
    par::for_each_chunk_mut(&mut lum.data, |start, chunk| {
        for (j, v) in chunk.iter_mut().enumerate() {
            *v = luma709(src.data[start + j]);
        }
    });
    let r_min = roundf(pct(0.7, src, short)).max(1.0) as usize;
    let r_gf = roundf(pct(2.0, src, short)).max(1.0) as usize;
    let dc = min_filter(&min_rgb, r_min);
    guided_filter(&lum, &dc, r_gf, 1e-3)
}

/// Removes haze with strength `t` (0..1). `light` = atmospheric light measured earlier (on the proxy);
/// `None` measures it on `src`. Returns the result and the light used. `t <= 0` returns `src` unchanged.
///
/// `short` = short side of the whole canvas in render pixels (for tiles); `None` = `src`'s own.
pub fn apply(src: &ImageF32, t: f32, light: Option<f32>, short: Option<f32>) -> (ImageF32, f32) {
    if t <= 0.0 {
        return (src.clone(), light.unwrap_or(1.0));
    }
    let dc = dark_channel(src, short);
    let light = light.unwrap_or_else(|| light_from_dark_channel(&dc));
    let a = light.max(1e-4);
    // Dehazed channels, one gray image each (so they can be blurred separately).
    let mut ch = [0, 1, 2].map(|_| GrayF32::new(src.w, src.h));
    for (c, g) in ch.iter_mut().enumerate() {
        par::for_each_chunk_mut(&mut g.data, |start, chunk| {
            for (j, v) in chunk.iter_mut().enumerate() {
                let i = start + j;
                let tr = (1.0 - 0.9 * t * dc.data[i] / a).max(0.25);
                *v = (src.data[i][c] - a) / tr + a;
            }
        });
    }
    // Local-contrast boost per channel, then clamp.
    let sigma = pct(1.0, src, short);
    let blurs = [0, 1, 2].map(|c| gaussian_blur(&ch[c], sigma));
    let mut out = ImageF32::new(src.w, src.h);
    par::for_each_chunk_mut(&mut out.data, |start, chunk| {
        for (j, px) in chunk.iter_mut().enumerate() {
            let i = start + j;
            *px = [0, 1, 2].map(|c| {
                let v = ch[c].data[i];
                clamp01(v + 0.3 * t * (v - blurs[c].data[i]))
            });
        }
    });
    (out, light)
}
#[cfg(test)]
mod tests {
    use super::*;

    /// A hazy scene: a dark-and-light pattern washed towards a grey-white veil.
    fn hazy() -> ImageF32 {
        let (w, h) = (80u32, 60u32);
        let mut img = ImageF32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let scene = if (x / 10 + y / 10) % 2 == 0 {
                    [0.05, 0.1, 0.04]
                } else {
                    [0.5, 0.45, 0.3]
                };
                let veil = 0.6;
                img.data[(y * w + x) as usize] = scene.map(|s| s * (1.0 - veil) + 0.8 * veil);
            }
        }
        img
    }

    fn contrast(img: &ImageF32) -> f32 {
        let l: Vec<f32> = img.data.iter().map(|p| luma709(*p)).collect();
        let max = l.iter().cloned().fold(f32::MIN, f32::max);
        let min = l.iter().cloned().fold(f32::MAX, f32::min);
        max - min
    }

    #[test]
    fn zero_is_identity() {
        let img = hazy();
        assert_eq!(apply(&img, 0.0, None, None).0, img);
    }

    #[test]
    fn haze_removal_raises_contrast() {
        let img = hazy();
        let out = apply(&img, 1.0, None, None).0;
        assert!(
            contrast(&out) > contrast(&img) * 1.3,
            "{} vs {}",
            contrast(&out),
            contrast(&img)
        );
        assert!(out
            .data
            .iter()
            .flatten()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
    }

    #[test]
    fn given_light_is_used() {
        let img = hazy();
        let a = atmospheric_light(&img);
        assert!(a > 0.3 && a <= 1.0);
        assert_eq!(
            apply(&img, 0.5, Some(a), None),
            apply(&img, 0.5, None, None)
        );
        assert_ne!(
            apply(&img, 0.5, Some(a * 0.5), None).0,
            apply(&img, 0.5, None, None).0
        );
    }

    #[test]
    fn black_and_white_images_stay_finite() {
        for v in [0.0f32, 1.0] {
            let img = ImageF32 {
                w: 4,
                h: 4,
                data: alloc::vec![[v; 3]; 16],
            };
            let out = apply(&img, 1.0, None, None).0;
            assert!(out.data.iter().flatten().all(|x| x.is_finite()));
        }
    }
}
