//! Grain (BUILD_PLAN §6.7): original (film) grain and profile-based film grain, added to `L`.
//!
//! `L += a · amp(L) · N`, with `amp(L) = 0.25 + 0.75 · 4L(1 − L)` (strongest in the midtones) and `N` a
//! unit-std noise field: white noise blurred with a Gaussian of σ px, optionally "hardened"
//! (`N = lerp(N, tanh(2.5N)/tanh(2.5), h)`) and, for film grain, mixed with a coarser octave (clumping).
//!
//! **Determinism and tiles.** White noise is a pure function of the *absolute* full-resolution pixel
//! coordinate and the seed. The blur is a direct separable convolution over a margin of `⌈3σ⌉` pixels
//! around the region, summed in a fixed order, so a tile gives bit-identical values to the same pixels
//! of a whole-image render. On the proxy (`scale < 1`) each pixel samples the noise at its full-resolution
//! position and σ is multiplied by the scale.

use super::Canvas;
use crate::image::GrayF32;
use crate::math::{ceilf, clamp01, expf, floorf, lerp, sqrtf, tanhf};
use crate::noise;
use crate::par;
use crate::tables::tanh;
use alloc::vec;
use alloc::vec::Vec;

/// Seeds of the two grain layers (combined with the render seed).
pub const ORIGINAL_SEED: u32 = 0x0A11_6A1E;
pub const FILM_SEED: u32 = 0x0F11_3A1A;

/// One grain layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrainLayer {
    /// Grain size σ in full-resolution pixels.
    pub sigma: f32,
    /// Amplitude `a` (in L units).
    pub amplitude: f32,
    /// Hardness 0..1.
    pub hardness: f32,
    /// Share of the second, 2.2× coarser octave (0..1).
    pub clumping: f32,
    pub seed: u32,
}

impl GrainLayer {
    /// Original grain from the film's grain-per-pixel (0..500) and hardness (0..100). `None` at 500 (off).
    pub fn original(grain_per_pixel: f32, hardness: f32, seed: u32) -> Option<Self> {
        if grain_per_pixel >= 500.0 || grain_per_pixel.is_nan() {
            return None;
        }
        let gpp = grain_per_pixel.max(0.0);
        let sigma = if gpp <= 0.0 {
            4.0
        } else {
            (500.0 / gpp * 0.35).clamp(0.35, 4.0)
        };
        Some(Self {
            sigma,
            amplitude: 0.06 * sqrtf(1.0 - gpp / 500.0),
            hardness: clamp01(hardness / 100.0),
            clumping: 0.0,
            seed,
        })
    }
}

/// Midtone-weighted amplitude.
#[inline]
fn amp(l: f32) -> f32 {
    0.25 + 0.75 * (4.0 * l * (1.0 - l))
}

/// Adds one grain layer to `l`. `canvas` places `l` in the full image; `scale` = render px per full px.
pub fn add(l: &mut GrayF32, layer: &GrainLayer, canvas: &Canvas, scale: f32) {
    if layer.amplitude <= 0.0 || l.data.is_empty() {
        return;
    }
    let sigma = layer.sigma * scale;
    let mut n = noise_field(l.w, l.h, canvas, scale, sigma, layer.seed);
    let c = clamp01(layer.clumping);
    if c > 0.0 {
        let coarse = noise_field(l.w, l.h, canvas, scale, 2.2 * sigma, layer.seed ^ 0xC1u32);
        let norm = 1.0 / sqrtf((1.0 - c) * (1.0 - c) + c * c);
        for (a, b) in n.data.iter_mut().zip(&coarse.data) {
            *a = ((1.0 - c) * *a + c * b) * norm;
        }
    }
    let h = clamp01(layer.hardness);
    let k = 1.0 / tanhf(2.5);
    let a = layer.amplitude;
    par::for_each_chunk_mut(&mut l.data, |start, chunk| {
        for (j, v) in chunk.iter_mut().enumerate() {
            let mut g = n.data[start + j];
            if h > 0.0 {
                g = lerp(g, tanh(2.5 * g) * k, h);
            }
            *v = clamp01(*v + a * amp(*v) * g);
        }
    });
}

/// Normalised 1-D Gaussian taps for σ (render px), radius `⌈3σ⌉`. σ < 0.3 → a single tap (no blur).
fn kernel(sigma: f32) -> Vec<f32> {
    if sigma.is_nan() || sigma < 0.3 {
        return vec![1.0];
    }
    let r = ceilf(3.0 * sigma) as i32;
    let mut k: Vec<f32> = (-r..=r)
        .map(|i| expf(-(i * i) as f32 / (2.0 * sigma * sigma)))
        .collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    k
}

/// Unit-std blurred noise for a `w × h` region placed by `canvas`.
pub fn noise_field(w: u32, h: u32, canvas: &Canvas, scale: f32, sigma: f32, seed: u32) -> GrayF32 {
    let k = kernel(sigma);
    let m = k.len() / 2;
    let (w, h) = (w as usize, h as usize);
    let (pw, ph) = (w + 2 * m, h + 2 * m);
    // Full-resolution noise index of render coordinate `c` (may be negative in the margin).
    let inv = if scale > 0.0 { 1.0 / scale } else { 1.0 };
    let idx = |c: i64| floorf((c as f32 + 0.5) * inv) as i32;
    let x_idx: Vec<i32> = (0..pw)
        .map(|x| idx(canvas.ox as i64 + x as i64 - m as i64))
        .collect();
    // Unit-std normalisation of the 2-D blur: Σk² per axis.
    let norm = 1.0 / k.iter().map(|v| v * v).sum::<f32>();

    // Horizontal pass: padded rows → w columns.
    let mut horiz = vec![0.0f32; ph * w];
    par::for_each_row_mut(&mut horiz, w, |py, row| {
        let iy = idx(canvas.oy as i64 + py as i64 - m as i64);
        let white: Vec<f32> = x_idx
            .iter()
            .map(|&ix| noise::gaussian_fast(ix, iy, seed))
            .collect();
        // Windows instead of indexing: no bounds checks (much cheaper in the wasm plug-in); same sums
        // in the same order.
        for (v, win) in row.iter_mut().zip(white.windows(k.len())) {
            let mut acc = 0.0f32;
            for (kj, s) in k.iter().zip(win) {
                acc += kj * s;
            }
            *v = acc;
        }
    });
    // Vertical pass.
    let mut out = GrayF32::new(w as u32, h as u32);
    par::for_each_row_mut(&mut out.data, w, |y, row| {
        for (j, kj) in k.iter().enumerate() {
            let src = &horiz[(y + j) * w..(y + j + 1) * w];
            for (v, s) in row.iter_mut().zip(src) {
                *v += kj * s;
            }
        }
        row.iter_mut().for_each(|v| *v *= norm);
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> Canvas {
        Canvas::whole(w, h)
    }

    #[test]
    fn noise_has_unit_std() {
        for sigma in [0.0f32, 0.8, 2.5] {
            let n = noise_field(300, 200, &canvas(300, 200), 1.0, sigma, 7);
            let len = n.data.len() as f32;
            let mean = n.data.iter().sum::<f32>() / len;
            let var = n.data.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / len;
            // A blurred field has ~ w·h/(4πσ²) independent samples, so its mean wanders by ~1/√that.
            let tol = 4.0 / (len / (4.0 * core::f32::consts::PI * sigma.max(0.3).powi(2))).sqrt();
            assert!(mean.abs() < tol, "σ {sigma}: mean {mean} (tolerance {tol})");
            assert!(
                (var.sqrt() - 1.0).abs() < 0.1,
                "σ {sigma}: std {}",
                var.sqrt()
            );
        }
    }

    #[test]
    fn tiles_match_the_whole_image_exactly() {
        let (w, h) = (64u32, 48u32);
        let whole = noise_field(w, h, &canvas(w, h), 1.0, 1.7, 3);
        let tile = noise_field(
            20,
            10,
            &Canvas {
                w: w as f32,
                h: h as f32,
                ox: 30,
                oy: 25,
            },
            1.0,
            1.7,
            3,
        );
        for y in 0..10 {
            for x in 0..20 {
                assert_eq!(
                    tile.data[y * 20 + x],
                    whole.data[(y + 25) * w as usize + x + 30]
                );
            }
        }
    }

    #[test]
    fn original_grain_settings() {
        assert!(GrainLayer::original(500.0, 0.0, 1).is_none());
        let g = GrainLayer::original(250.0, 50.0, 1).unwrap();
        assert!((g.sigma - 0.7).abs() < 1e-6);
        assert!((g.amplitude - 0.06 * 0.5f32.sqrt()).abs() < 1e-6);
        assert_eq!(GrainLayer::original(0.0, 0.0, 1).unwrap().sigma, 4.0);
    }

    #[test]
    fn grain_is_deterministic_and_seeded() {
        let base = GrayF32 {
            w: 40,
            h: 30,
            data: vec![0.5; 1200],
        };
        let layer = GrainLayer {
            sigma: 1.0,
            amplitude: 0.05,
            hardness: 0.5,
            clumping: 0.3,
            seed: 11,
        };
        let run = |layer: &GrainLayer| {
            let mut l = base.clone();
            add(&mut l, layer, &canvas(40, 30), 1.0);
            l
        };
        assert_eq!(run(&layer), run(&layer));
        assert_ne!(run(&layer), run(&GrainLayer { seed: 12, ..layer }));
        assert_ne!(run(&layer), base);
        // Black and white stay in range and finite.
        for v in [0.0f32, 1.0] {
            let mut l = GrayF32 {
                w: 8,
                h: 8,
                data: vec![v; 64],
            };
            add(&mut l, &layer, &canvas(8, 8), 1.0);
            assert!(l
                .data
                .iter()
                .all(|x| x.is_finite() && (0.0..=1.0).contains(x)));
        }
    }
}
