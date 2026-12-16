//! Colour helpers (BUILD_PLAN §3): sRGB transfer functions, HSV, Rec.709 luma.
//!
//! The sRGB curves use interpolated tables on 0..1 (`tables.rs`, error < 1e-6) and the exact formula
//! outside that range.

use crate::math::powf;
use alloc::vec::Vec;

/// sRGB-encoded value (0..1) → linear light (sRGB EOTF).
#[inline]
pub fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else if v < 1.0 {
        crate::tables::srgb_decode(v)
    } else {
        powf((v + 0.055) / 1.055, 2.4)
    }
}

/// Linear light (0..1) → sRGB-encoded value (inverse of [`srgb_to_linear`]).
#[inline]
pub fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else if v < 1.0 {
        crate::tables::srgb_encode(v)
    } else {
        1.055 * powf(v, 1.0 / 2.4) - 0.055
    }
}

/// Rec.709 / sRGB luminance of a linear RGB pixel.
#[inline]
pub fn luma709(p: [f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// HSV hue in degrees (0..360) and saturation (0..1). Hue is 0 for greys.
#[inline]
pub fn rgb_to_hue_sat(p: [f32; 3]) -> (f32, f32) {
    let [r, g, b] = p;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let c = max - min;
    if max <= 0.0 || c <= 0.0 {
        return (0.0, 0.0);
    }
    let sat = c / max;
    let h = if max == r {
        let h = (g - b) / c;
        if h < 0.0 {
            h + 6.0
        } else {
            h
        }
    } else if max == g {
        (b - r) / c + 2.0
    } else {
        (r - g) / c + 4.0
    };
    (h * 60.0, sat)
}

/// HSV of an RGB pixel: hue in degrees (0..360, 0 for greys), saturation and value (0..1).
#[inline]
pub fn rgb_to_hsv(p: [f32; 3]) -> (f32, f32, f32) {
    let (h, s) = rgb_to_hue_sat(p);
    (h, s, p[0].max(p[1]).max(p[2]))
}

/// CIE L\*a\*b\* (D65 white) of a linear sRGB pixel. L\* is 0..100.
pub fn rgb_to_lab(p: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = p;
    // Linear sRGB → XYZ (D65), normalised by the white point.
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / 1.088_83;
    fn f(t: f32) -> f32 {
        const E: f32 = 216.0 / 24389.0;
        const K: f32 = 24389.0 / 27.0;
        if t > E {
            libm::cbrtf(t)
        } else {
            (K * t + 16.0) / 116.0
        }
    }
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Oklab `[L, a, b]` of a linear sRGB pixel (Björn Ottosson's matrices). L is 0..1 (white = 1);
/// a and b are about −0.4..0.4. Chroma `C = √(a² + b²)`, hue `h = atan2(b, a)`.
pub fn linear_to_oklab(p: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = p;
    let l = 0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let (l, m, s) = (libm::cbrtf(l), libm::cbrtf(m), libm::cbrtf(s));
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// Linear sRGB of an Oklab colour (inverse of [`linear_to_oklab`]). Not clamped: colours outside the
/// sRGB gamut give channels below 0 or above 1.
pub fn oklab_to_linear(lab: [f32; 3]) -> [f32; 3] {
    let [ll, a, b] = lab;
    let l = ll + 0.396_337_78 * a + 0.215_803_76 * b;
    let m = ll - 0.105_561_346 * a - 0.063_854_17 * b;
    let s = ll - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// Lookup table: 16-bit sRGB code value → linear f32. Index an 8-bit value `v` with `v * 257`.
pub fn srgb16_to_linear_lut() -> Vec<f32> {
    (0..=u16::MAX as u32)
        .map(|i| srgb_to_linear(i as f32 / 65535.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_round_trip() {
        for i in 0..=1000 {
            let v = i as f32 / 1000.0;
            assert!((linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-5);
        }
    }

    #[test]
    fn hue_of_primaries() {
        assert_eq!(rgb_to_hue_sat([1.0, 0.0, 0.0]), (0.0, 1.0));
        assert_eq!(rgb_to_hue_sat([0.0, 1.0, 0.0]).0, 120.0);
        assert_eq!(rgb_to_hue_sat([0.0, 0.0, 1.0]).0, 240.0);
        assert_eq!(rgb_to_hue_sat([0.0, 1.0, 1.0]).0, 180.0);
        assert_eq!(rgb_to_hue_sat([0.5, 0.5, 0.5]), (0.0, 0.0));
        assert_eq!(rgb_to_hsv([0.2, 0.4, 0.4]), (180.0, 0.5, 0.4));
    }

    #[test]
    fn lab_of_white_black_and_red() {
        let w = rgb_to_lab([1.0, 1.0, 1.0]);
        assert!((w[0] - 100.0).abs() < 0.01 && w[1].abs() < 0.01 && w[2].abs() < 0.01);
        let k = rgb_to_lab([0.0, 0.0, 0.0]);
        assert!(k[0].abs() < 1e-4);
        // sRGB red: L* ≈ 53.24, a* ≈ 80.09, b* ≈ 67.20.
        let r = rgb_to_lab([1.0, 0.0, 0.0]);
        assert!((r[0] - 53.24).abs() < 0.05, "{r:?}");
        assert!((r[1] - 80.09).abs() < 0.1, "{r:?}");
        assert!((r[2] - 67.20).abs() < 0.1, "{r:?}");
    }

    #[test]
    fn oklab_reference_values_and_round_trip() {
        let w = linear_to_oklab([1.0, 1.0, 1.0]);
        assert!(
            (w[0] - 1.0).abs() < 1e-4 && w[1].abs() < 1e-4 && w[2].abs() < 1e-4,
            "{w:?}"
        );
        // sRGB red in Oklab: L ≈ 0.6280, a ≈ 0.2249, b ≈ 0.1258 (Ottosson).
        let r = linear_to_oklab([1.0, 0.0, 0.0]);
        assert!(
            (r[0] - 0.628).abs() < 1e-3 && (r[1] - 0.2249).abs() < 1e-3,
            "{r:?}"
        );
        assert!((r[2] - 0.1258).abs() < 1e-3, "{r:?}");
        for p in [[0.2, 0.5, 0.9], [0.0, 0.0, 0.0], [0.7, 0.1, 0.3]] {
            let q = oklab_to_linear(linear_to_oklab(p));
            for c in 0..3 {
                assert!((p[c] - q[c]).abs() < 1e-4, "{p:?} -> {q:?}");
            }
        }
    }
}
