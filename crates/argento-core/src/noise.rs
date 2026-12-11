//! Deterministic noise (BUILD_PLAN §3, §6.7).
//!
//! Every value is a pure function of **absolute pixel coordinates + seed**, so a tiled render, a banded
//! render (wasm plug-in) and a full render produce the same grain, and the proxy can sample the
//! full-resolution noise at its own pixel positions.

use crate::math::{cosf, floorf, lerp, sqrtf};

/// 32-bit integer hash of (x, y, seed) (a "lowbias32"-style mixer on a combined key).
#[inline]
pub fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = seed
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add((x as u32).wrapping_mul(0x85EB_CA6B))
        .wrapping_add((y as u32).wrapping_mul(0xC2B2_AE35));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    h
}

/// Uniform value in [0, 1) at (x, y).
#[inline]
pub fn uniform(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// Standard-normal white noise at (x, y) (Box–Muller from two independent hashes).
#[inline]
pub fn gaussian(x: i32, y: i32, seed: u32) -> f32 {
    let u1 = uniform(x, y, seed).max(1e-7);
    let u2 = uniform(x, y, seed ^ 0x5851_F42D);
    sqrtf(-2.0 * libm::logf(u1)) * cosf(core::f32::consts::TAU * u2)
}

/// Approximately standard-normal white noise at (x, y), cheaper than [`gaussian`]: the sum of four
/// 16-bit uniforms from two hashes (Irwin–Hall), centred and scaled to unit variance (range ±3.46).
/// Used for film grain, where the exact tails do not matter.
#[inline]
pub fn gaussian_fast(x: i32, y: i32, seed: u32) -> f32 {
    let a = hash(x, y, seed);
    let b = hash(x, y, seed ^ 0x5851_F42D);
    let s = (a & 0xFFFF) + (a >> 16) + (b & 0xFFFF) + (b >> 16);
    // Mean 4 · 32767.5, variance 4 · (65536² − 1)/12.
    (s as f32 - 131_070.0) * (1.0 / 37_837.23)
}

/// Smooth value noise in [0, 1) at a continuous position (lattice spacing 1).
pub fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (x0, y0) = (floorf(x), floorf(y));
    let (fx, fy) = (x - x0, y - y0);
    let (ix, iy) = (x0 as i32, y0 as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(fx), s(fy));
    let a = lerp(uniform(ix, iy, seed), uniform(ix + 1, iy, seed), sx);
    let b = lerp(uniform(ix, iy + 1, seed), uniform(ix + 1, iy + 1, seed), sx);
    lerp(a, b, sy)
}

/// Fractal (fBm) value noise, roughly in [0, 1): `octaves` layers, each double the frequency and half
/// the amplitude.
pub fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..octaves.max(1) {
        sum += amp * value_noise(x * freq, y * freq, seed.wrapping_add(o * 1013));
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_seed_dependent() {
        assert_eq!(hash(10, -3, 7), hash(10, -3, 7));
        assert_ne!(hash(10, -3, 7), hash(10, -3, 8));
        assert_ne!(hash(10, -3, 7), hash(-3, 10, 7));
        assert_eq!(gaussian(5, 6, 1), gaussian(5, 6, 1));
    }

    #[test]
    fn statistics() {
        let n = 200_000;
        let (mut su, mut sg, mut sg2) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..n {
            let (x, y) = (i % 500, i / 500);
            let u = uniform(x, y, 3) as f64;
            assert!((0.0..1.0).contains(&u));
            su += u;
            let g = gaussian(x, y, 3) as f64;
            sg += g;
            sg2 += g * g;
        }
        let n = n as f64;
        assert!((su / n - 0.5).abs() < 0.005);
        assert!((sg / n).abs() < 0.01);
        assert!((sg2 / n - 1.0).abs() < 0.02);
        let (mut sf, mut sf2) = (0.0f64, 0.0f64);
        for i in 0..n as i32 {
            let g = gaussian_fast(i % 500, i / 500, 3) as f64;
            sf += g;
            sf2 += g * g;
        }
        assert!((sf / n).abs() < 0.01);
        assert!((sf2 / n - 1.0).abs() < 0.02);
    }

    #[test]
    fn value_noise_is_continuous_and_matches_lattice() {
        assert_eq!(value_noise(3.0, 4.0, 9), uniform(3, 4, 9));
        let a = value_noise(3.5, 4.25, 9);
        let b = value_noise(3.5001, 4.25, 9);
        assert!((a - b).abs() < 1e-3);
        let f = fbm(1.3, 2.7, 4, 1);
        assert!((0.0..1.0).contains(&f));
    }
}
