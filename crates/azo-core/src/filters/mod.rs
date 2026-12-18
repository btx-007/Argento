//! Shared filters, one module each, and the shared tone helpers (Silverazo BUILD_PLAN §6, §6.8).

pub mod basic;
pub mod borders;
pub mod burn;
pub mod bw;

pub mod curves;
pub mod dodge_burn;

pub mod grain;
pub mod haze;
pub mod light_shaping;

pub mod selective_tones;
pub mod toning;
pub mod vignette;

use crate::color::{linear_to_srgb, luma709, srgb_to_linear};
use crate::image::{GrayF32, ImageF32};
use crate::local::field::Field;
use crate::math::{clamp01, smooth, tanhf};
use crate::par;

/// Where the image being rendered sits on the full canvas, in render pixels. A whole-image render has
/// `ox = oy = 0` and `w × h` = its own size; a tile has its offset and the full canvas size. Position-based
/// effects (grain, vignette, burn edges, borders) use canvas coordinates, so tiles match a whole render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub w: f32,
    pub h: f32,
    pub ox: u32,
    pub oy: u32,
}

impl Canvas {
    /// The whole image is the canvas.
    pub fn whole(w: u32, h: u32) -> Self {
        Self {
            w: w as f32,
            h: h as f32,
            ox: 0,
            oy: 0,
        }
    }
    /// Canvas x of the centre of local column `x`.
    #[inline]
    pub fn x(&self, x: usize) -> f32 {
        (self.ox as usize + x) as f32 + 0.5
    }
    /// Canvas y of the centre of local row `y`.
    #[inline]
    pub fn y(&self, y: usize) -> f32 {
        (self.oy as usize + y) as f32 + 0.5
    }
    /// Short side `S`.
    pub fn short(&self) -> f32 {
        self.w.min(self.h)
    }
}

/// The image a finishing filter works on: gray `L` (sRGB-encoded) or linear RGB (after toning).
pub enum Target<'a> {
    Gray(&'a mut GrayF32),
    Rgb(&'a mut ImageF32),
}

impl Target<'_> {
    pub fn width(&self) -> usize {
        match self {
            Target::Gray(g) => g.w as usize,
            Target::Rgb(i) => i.w as usize,
        }
    }

    pub fn height(&self) -> usize {
        match self {
            Target::Gray(g) => g.h as usize,
            Target::Rgb(i) => i.h as usize,
        }
    }

    /// Replaces the tone of every pixel: `f(x, y, L) → L'` on the sRGB-encoded luminance. On RGB the
    /// pixel is scaled by the luminance ratio (hue and saturation kept); a black RGB pixel becomes gray.
    pub fn map_tone(&mut self, f: impl Fn(usize, usize, f32) -> f32 + Sync + Send) {
        let w = self.width();
        match self {
            Target::Gray(g) => par::for_each_row_mut(&mut g.data, w, |y, row| {
                for (x, v) in row.iter_mut().enumerate() {
                    *v = clamp01(f(x, y, *v));
                }
            }),
            Target::Rgb(img) => par::for_each_row_mut(&mut img.data, w, |y, row| {
                for (x, px) in row.iter_mut().enumerate() {
                    let yl = luma709(*px);
                    let l = linear_to_srgb(clamp01(yl));
                    let l2 = f(x, y, l);
                    if l2 == l {
                        continue;
                    }
                    let y2 = srgb_to_linear(clamp01(l2));
                    *px = if yl > 1e-6 {
                        px.map(|c| clamp01(c * y2 / yl))
                    } else {
                        [y2; 3]
                    };
                }
            }),
        }
    }

    /// Blends towards a flat value: `f(x, y) → (alpha, value)` with value 0 (black) or 1 (white).
    pub fn blend(&mut self, f: impl Fn(usize, usize) -> (f32, f32) + Sync + Send) {
        let w = self.width();
        match self {
            Target::Gray(g) => par::for_each_row_mut(&mut g.data, w, |y, row| {
                for (x, v) in row.iter_mut().enumerate() {
                    let (a, c) = f(x, y);
                    if a > 0.0 {
                        *v += (c - *v) * a;
                    }
                }
            }),
            Target::Rgb(img) => par::for_each_row_mut(&mut img.data, w, |y, row| {
                for (x, px) in row.iter_mut().enumerate() {
                    let (a, c) = f(x, y);
                    if a > 0.0 {
                        *px = px.map(|v| v + (c - v) * a);
                    }
                }
            }),
        }
    }
}

/// Smoothstep that is a hard step when `a == b` (no division by zero).
#[inline]
pub fn smooth_safe(a: f32, b: f32, x: f32) -> f32 {
    if b > a {
        smooth(a, b, x)
    } else if x >= b {
        1.0
    } else {
        0.0
    }
}

/// Applies `f(index, value, t)` to every pixel where the field `t` is non-zero (in parallel).
/// A field that is 0 everywhere leaves `l` untouched (bit-identical), which every filter relies on.
pub fn map_field<F>(l: &mut GrayF32, t: &Field, f: F)
where
    F: Fn(usize, f32, f32) -> f32 + Sync + Send,
{
    if t.is_zero() {
        return;
    }
    par::for_each_chunk_mut(&mut l.data, |start, chunk| {
        for (j, v) in chunk.iter_mut().enumerate() {
            let i = start + j;
            let t = t.at(i);
            if t != 0.0 {
                *v = f(i, *v, t);
            }
        }
    });
}

/// Shadow weight: 1 in deep shadows, 0 from mid-grey up.
#[inline]
pub fn w_s(l: f32) -> f32 {
    1.0 - smooth(0.0, 0.5, l)
}

/// Highlight weight: 0 up to mid-grey, 1 at white.
#[inline]
pub fn w_h(l: f32) -> f32 {
    smooth(0.5, 1.0, l)
}

/// Midtone weight: 1 at mid-grey, 0 at black and white.
#[inline]
pub fn w_m(l: f32) -> f32 {
    let d = 2.0 * l - 1.0;
    1.0 - d * d
}

/// `0.5 + tanh(2(x − 0.5)) / (2·tanh(1))`: maps 0→0, 0.5→0.5, 1→1 with soft ends.
#[inline]
pub fn sigmoid_clip(x: f32) -> f32 {
    const TANH1: f32 = 0.761_594_2;
    0.5 + tanhf(2.0 * (x - 0.5)) / (2.0 * TANH1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_at_key_points() {
        assert_eq!(w_s(0.0), 1.0);
        assert_eq!(w_s(0.5), 0.0);
        assert_eq!(w_h(0.5), 0.0);
        assert_eq!(w_h(1.0), 1.0);
        assert_eq!(w_m(0.5), 1.0);
        assert_eq!(w_m(0.0), 0.0);
    }

    #[test]
    fn sigmoid_clip_fixed_points() {
        assert!((sigmoid_clip(0.0)).abs() < 1e-6);
        assert!((sigmoid_clip(0.5) - 0.5).abs() < 1e-6);
        assert!((sigmoid_clip(1.0) - 1.0).abs() < 1e-6);
    }
}
