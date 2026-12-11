//! B&W conversion with colour filter and film sensitivity (BUILD_PLAN §6.1, manual p.391, p.396).
//!
//! Per pixel, from linear RGB: HSV hue `H`, saturation `Sat`, `Y = luma709`.
//! * Colour filter: `g_cf = 1 + 0.8 · strength · Sat · cos(H − hue)` (same hue → brighter, complementary → darker).
//! * Sensitivity: six lobes centred on red 0°, yellow 60°, green 120°, cyan 180°, blue 240°, violet 285°,
//!   `w_i(H) = max(0, cos(1.5 · (H − c_i)))` (hue difference wrapped to ±180°), normalised so Σw = 1;
//!   `g_sens = 1 + 0.9 · Sat · Σ w_i · t_i`.
//! * `L = srgb(clamp01(Y · max(0.05, g_cf) · max(0.05, g_sens)))`.
//!
//! With strength 0 and all sensitivities 0 the result is exactly `srgb(luma709)`.

use crate::color::{linear_to_srgb, luma709, rgb_to_hue_sat};
use crate::image::{GrayF32, ImageF32};
use crate::local::field::Field;
use crate::math::{clamp01, cosf};
use crate::par;

/// Gain constant of the colour filter.
pub const K_CF: f32 = 0.8;
/// Gain constant of the sensitivity sliders.
pub const K_SENS: f32 = 0.9;
/// Centre hues of the sensitivity sliders (red, yellow, green, cyan, blue, violet), degrees.
pub const SENS_CENTRES: [f32; 6] = [0.0, 60.0, 120.0, 180.0, 240.0, 285.0];

/// Conversion parameters.
#[derive(Clone, Debug)]
pub struct BwParams {
    /// Colour-filter hue in degrees.
    pub hue_deg: f32,
    /// Colour-filter strength as a fraction (0..2).
    pub strength: Field,
    /// Sensitivity as fractions (−1..1), in [`SENS_CENTRES`] order.
    pub sensitivity: [f32; 6],
}

impl Default for BwParams {
    fn default() -> Self {
        Self {
            hue_deg: 0.0,
            strength: Field::constant(0.0),
            sensitivity: [0.0; 6],
        }
    }
}

/// Normalised sensitivity weights of hue `h` (degrees). They sum to 1.
pub fn sensitivity_weights(h: f32) -> [f32; 6] {
    let mut w = [0.0f32; 6];
    let mut sum = 0.0;
    for (wi, c) in w.iter_mut().zip(SENS_CENTRES) {
        let mut d = h - c;
        // Wrap to −180..180.
        d -= 360.0 * libm::roundf(d / 360.0);
        *wi = cosf((1.5 * d).to_radians()).max(0.0);
        sum += *wi;
    }
    if sum > 0.0 {
        for wi in &mut w {
            *wi /= sum;
        }
    }
    w
}

/// Converts linear RGB to gamma-encoded gray `L`.
pub fn apply(src: &ImageF32, p: &BwParams) -> GrayF32 {
    let mut out = GrayF32::new(src.w, src.h);
    let hue = p.hue_deg.to_radians();
    let (ch, sh) = (cosf(hue), libm::sinf(hue));
    let sens_on = p.sensitivity.iter().any(|&t| t != 0.0);
    par::for_each_chunk_mut(&mut out.data, |start, chunk| {
        for (j, l) in chunk.iter_mut().enumerate() {
            let i = start + j;
            let px = src.data[i];
            let y = luma709(px);
            let strength = p.strength.at(i);
            if strength == 0.0 && !sens_on {
                *l = linear_to_srgb(clamp01(y));
                continue;
            }
            let (h, sat) = rgb_to_hue_sat(px);
            let g_cf = if strength == 0.0 {
                1.0
            } else {
                // cos(H − hue) = cos H cos hue + sin H sin hue
                let hr = h.to_radians();
                let c = cosf(hr) * ch + libm::sinf(hr) * sh;
                1.0 + K_CF * strength * sat * c
            };
            let g_sens = if sens_on && sat > 0.0 {
                let w = sensitivity_weights(h);
                let s: f32 = w.iter().zip(&p.sensitivity).map(|(w, t)| w * t).sum();
                1.0 + K_SENS * sat * s
            } else {
                1.0
            };
            *l = linear_to_srgb(clamp01(y * g_cf.max(0.05) * g_sens.max(0.05)));
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::linear_to_srgb;
    use alloc::vec;

    fn img(px: [f32; 3]) -> ImageF32 {
        ImageF32 {
            w: 1,
            h: 1,
            data: vec![px],
        }
    }

    fn l(px: [f32; 3], hue: f32, strength: f32) -> f32 {
        apply(
            &img(px),
            &BwParams {
                hue_deg: hue,
                strength: Field::constant(strength),
                ..Default::default()
            },
        )
        .data[0]
    }

    fn l_sens(px: [f32; 3], sens: [f32; 6]) -> f32 {
        apply(
            &img(px),
            &BwParams {
                sensitivity: sens,
                ..Default::default()
            },
        )
        .data[0]
    }

    #[test]
    fn neutral_is_exact_luma() {
        for px in [
            [0.2, 0.5, 0.9],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ] {
            let expect = linear_to_srgb(luma709(px));
            assert!((l(px, 0.0, 0.0) - expect).abs() < 1e-6);
            assert!((l_sens(px, [0.0; 6]) - expect).abs() < 1e-6);
        }
    }

    #[test]
    fn red_filter_brightens_red_and_darkens_cyan() {
        let red = [0.8, 0.05, 0.05];
        let cyan = [0.05, 0.8, 0.8];
        let n_red = l(red, 0.0, 0.0);
        let n_cyan = l(cyan, 0.0, 0.0);
        assert!(l(red, 0.0, 1.0) > n_red);
        assert!(l(cyan, 0.0, 1.0) < n_cyan);
        assert!(l(red, 225.0, 1.0) < n_red);
        assert!(l(cyan, 225.0, 1.0) > n_cyan);
    }

    #[test]
    fn weights_sum_to_one_for_every_hue() {
        for h in 0..360 {
            let w = sensitivity_weights(h as f32);
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{h}");
        }
        // At a centre hue, that slider dominates.
        let w = sensitivity_weights(120.0);
        assert!(w[2] > 0.99);
        // Wrap-around: 330° belongs mostly to red (30° away), a little to violet (45° away).
        let w = sensitivity_weights(330.0);
        assert!(w[0] > w[5] && w[5] > 0.0);
    }

    #[test]
    fn sensitivity_acts_on_its_own_hue() {
        let green = [0.05, 0.6, 0.05];
        let red = [0.6, 0.05, 0.05];
        let base_g = l_sens(green, [0.0; 6]);
        let base_r = l_sens(red, [0.0; 6]);
        let up_green = [0.0, 0.0, 0.8, 0.0, 0.0, 0.0];
        assert!(l_sens(green, up_green) > base_g);
        assert!((l_sens(red, up_green) - base_r).abs() < 1e-6);
        // Greys are never affected.
        let grey = [0.3, 0.3, 0.3];
        assert_eq!(l_sens(grey, up_green), l_sens(grey, [0.0; 6]));
    }
}
