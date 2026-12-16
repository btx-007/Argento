//! Image types (BUILD_PLAN §3).
//!
//! * [`ImageF32`]: linear-light RGB (sRGB / Rec.709 primaries), 0..1.
//! * [`GrayF32`]: perceptual luminance `L`, gamma-encoded with the sRGB transfer, 0..1. All tone tools work on `L`.

use crate::color::{linear_to_srgb, srgb_to_linear};
use crate::math::{clamp01, roundf};
use crate::par;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq)]
pub struct ImageF32 {
    pub w: u32,
    pub h: u32,
    pub data: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GrayF32 {
    pub w: u32,
    pub h: u32,
    pub data: Vec<f32>,
}

impl ImageF32 {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            data: vec![[0.0; 3]; w as usize * h as usize],
        }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// From interleaved sRGB-encoded 16-bit RGB samples (3 per pixel), using a lookup table
    /// (see [`crate::color::srgb16_to_linear_lut`]) so 24 MP decodes quickly.
    pub fn from_srgb16(w: u32, h: u32, rgb: &[u16], lut: &[f32]) -> Self {
        assert_eq!(rgb.len(), w as usize * h as usize * 3);
        let mut img = Self::new(w, h);
        par::for_each_chunk_mut(&mut img.data, |start, chunk| {
            for (i, px) in chunk.iter_mut().enumerate() {
                let s = &rgb[(start + i) * 3..(start + i) * 3 + 3];
                *px = [lut[s[0] as usize], lut[s[1] as usize], lut[s[2] as usize]];
            }
        });
        img
    }

    /// From interleaved sRGB-encoded 8-bit RGB samples.
    pub fn from_srgb8(w: u32, h: u32, rgb: &[u8]) -> Self {
        assert_eq!(rgb.len(), w as usize * h as usize * 3);
        let lut: Vec<f32> = (0..256).map(|i| srgb_to_linear(i as f32 / 255.0)).collect();
        let mut img = Self::new(w, h);
        par::for_each_chunk_mut(&mut img.data, |start, chunk| {
            for (i, px) in chunk.iter_mut().enumerate() {
                let s = &rgb[(start + i) * 3..(start + i) * 3 + 3];
                *px = [lut[s[0] as usize], lut[s[1] as usize], lut[s[2] as usize]];
            }
        });
        img
    }

    /// To interleaved sRGB-encoded 16-bit samples.
    pub fn to_srgb16(&self) -> Vec<u16> {
        let mut out = vec![0u16; self.len() * 3];
        par::for_each_chunk_mut(&mut out, |start, chunk| {
            for (j, v) in chunk.iter_mut().enumerate() {
                let k = start + j;
                let lin = self.data[k / 3][k % 3];
                *v = roundf(clamp01(linear_to_srgb(clamp01(lin))) * 65535.0) as u16;
            }
        });
        out
    }

    /// To interleaved sRGB-encoded 8-bit samples.
    pub fn to_srgb8(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.len() * 3];
        par::for_each_chunk_mut(&mut out, |start, chunk| {
            for (j, v) in chunk.iter_mut().enumerate() {
                let k = start + j;
                let lin = self.data[k / 3][k % 3];
                *v = roundf(clamp01(linear_to_srgb(clamp01(lin))) * 255.0) as u8;
            }
        });
        out
    }

    /// Area-average downscale (in linear light) so the long edge is at most `long_edge`.
    /// Returns a copy when the image is already small enough. Used for the live-preview proxy.
    pub fn downscale_to(&self, long_edge: u32) -> ImageF32 {
        let long = self.w.max(self.h);
        if long <= long_edge || long == 0 {
            return self.clone();
        }
        let scale = long_edge as f64 / long as f64;
        let nw = (libm::round(self.w as f64 * scale) as u32).max(1);
        let nh = (libm::round(self.h as f64 * scale) as u32).max(1);
        let (sw, sh) = (self.w as usize, self.h as usize);
        let mut out = ImageF32::new(nw, nh);
        let nw_us = nw as usize;
        par::for_each_chunk_mut(&mut out.data, |start, chunk| {
            for (i, px) in chunk.iter_mut().enumerate() {
                let k = start + i;
                let (ox, oy) = (k % nw_us, k / nw_us);
                // Source box [x0, x1) × [y0, y1).
                let x0 = ox * sw / nw as usize;
                let x1 = ((ox + 1) * sw / nw as usize).max(x0 + 1).min(sw);
                let y0 = oy * sh / nh as usize;
                let y1 = ((oy + 1) * sh / nh as usize).max(y0 + 1).min(sh);
                let mut acc = [0.0f32; 3];
                for y in y0..y1 {
                    for p in &self.data[y * sw + x0..y * sw + x1] {
                        acc[0] += p[0];
                        acc[1] += p[1];
                        acc[2] += p[2];
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)) as f32;
                *px = [acc[0] / n, acc[1] / n, acc[2] / n];
            }
        });
        out
    }
}

impl GrayF32 {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            data: vec![0.0; w as usize * h as usize],
        }
    }

    /// Mean of all values (0 for an empty image).
    pub fn mean(&self) -> f32 {
        if self.data.is_empty() {
            return 0.0;
        }
        (par::sum_by(&self.data, |&v| v as f64) / self.data.len() as f64) as f32
    }

    /// Gray `L` (sRGB-encoded) → linear RGB with R = G = B.
    pub fn to_linear_rgb(&self) -> ImageF32 {
        let mut img = ImageF32::new(self.w, self.h);
        par::for_each_chunk_mut(&mut img.data, |start, chunk| {
            for (i, px) in chunk.iter_mut().enumerate() {
                let v = srgb_to_linear(clamp01(self.data[start + i]));
                *px = [v, v, v];
            }
        });
        img
    }

    /// `L` → 8-bit display values (L is already sRGB-encoded, so no transfer function is needed).
    pub fn to_u8(&self) -> Vec<u8> {
        self.data
            .iter()
            .map(|&v| roundf(clamp01(v) * 255.0) as u8)
            .collect()
    }
}

/// A rectangle of the full-resolution image, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Region {
    /// The region clipped to a `w × h` image.
    pub fn clip(self, w: u32, h: u32) -> Region {
        let x = self.x.min(w);
        let y = self.y.min(h);
        Region {
            x,
            y,
            w: self.w.min(w - x),
            h: self.h.min(h - y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::srgb16_to_linear_lut;

    #[test]
    fn srgb16_round_trip_is_lossless() {
        let lut = srgb16_to_linear_lut();
        let raw: Vec<u16> = (0..=65535u32).step_by(7).map(|v| v as u16).collect();
        let n = raw.len() / 3;
        let raw = &raw[..n * 3];
        let img = ImageF32::from_srgb16(n as u32, 1, raw, &lut);
        let back = img.to_srgb16();
        for (a, b) in raw.iter().zip(&back) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "{a} vs {b}");
        }
    }

    #[test]
    fn downscale_keeps_mean_and_size() {
        let mut img = ImageF32::new(400, 300);
        for (i, p) in img.data.iter_mut().enumerate() {
            let v = (i % 7) as f32 / 7.0;
            *p = [v, v * 0.5, 1.0 - v];
        }
        let small = img.downscale_to(100);
        assert_eq!((small.w, small.h), (100, 75));
        let mean = |im: &ImageF32| im.data.iter().map(|p| p[0]).sum::<f32>() / im.len() as f32;
        assert!((mean(&img) - mean(&small)).abs() < 0.01);
    }
}
