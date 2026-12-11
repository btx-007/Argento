//! Selective Tones (BUILD_PLAN §6.4, manual p.398). Sliders as fields, `t = v / 100`.
//!
//! * highlights: `L += 0.3 t · smooth(0.6, 1, L)` (negative recovers near-clipped highlights)
//! * midtones:   `L += 0.3 t · wM(L)`
//! * shadows:    `L += 0.3 t · smooth(0, 0.25, L) · (1 − smooth(0.25, 0.5, L))` (peak around 0.25)
//! * blacks: `bp = 0.12 t`; `t > 0`: `L = bp + L(1 − bp)` (raises the black point);
//!   `t < 0`: `L = clamp01((L + bp)/(1 + bp))` (denser blacks)
//!
//! All results are clamped to 0..1.

use super::{map_field, w_m};
use crate::image::GrayF32;
use crate::local::field::Field;
use crate::math::{clamp01, smooth};

/// The four sliders.
#[derive(Clone, Debug)]
pub struct SelectiveTonesParams {
    pub highlights: Field,
    pub midtones: Field,
    pub shadows: Field,
    pub blacks: Field,
}

pub fn apply(l: &mut GrayF32, p: &SelectiveTonesParams) {
    map_field(l, &p.highlights, |_, v, t| {
        clamp01(v + 0.3 * t * smooth(0.6, 1.0, v))
    });
    map_field(l, &p.midtones, |_, v, t| clamp01(v + 0.3 * t * w_m(v)));
    map_field(l, &p.shadows, |_, v, t| {
        clamp01(v + 0.3 * t * smooth(0.0, 0.25, v) * (1.0 - smooth(0.25, 0.5, v)))
    });
    map_field(l, &p.blacks, |_, v, t| {
        let bp = 0.12 * t;
        if t > 0.0 {
            clamp01(bp + v * (1.0 - bp))
        } else {
            clamp01((v + bp) / (1.0 + bp))
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn ramp() -> GrayF32 {
        let data: Vec<f32> = (0..=100).map(|i| i as f32 / 100.0).collect();
        GrayF32 {
            w: data.len() as u32,
            h: 1,
            data,
        }
    }

    fn params(h: f32, m: f32, s: f32, b: f32) -> SelectiveTonesParams {
        SelectiveTonesParams {
            highlights: Field::constant(h),
            midtones: Field::constant(m),
            shadows: Field::constant(s),
            blacks: Field::constant(b),
        }
    }

    #[test]
    fn zero_is_bit_identical() {
        let mut g = ramp();
        apply(&mut g, &params(0.0, 0.0, 0.0, 0.0));
        assert_eq!(g, ramp());
    }

    #[test]
    fn each_slider_acts_on_its_range() {
        let o = ramp();
        let mut g = ramp();
        apply(&mut g, &params(-1.0, 0.0, 0.0, 0.0));
        assert!(g.data[95] < o.data[95]);
        assert_eq!(g.data[50], o.data[50]);

        let mut g = ramp();
        apply(&mut g, &params(0.0, 0.0, 1.0, 0.0));
        assert!(g.data[25] > o.data[25]);
        assert_eq!(g.data[60], o.data[60]);
        assert_eq!(g.data[0], 0.0);

        let mut g = ramp();
        apply(&mut g, &params(0.0, 1.0, 0.0, 0.0));
        assert!(g.data[50] > o.data[50]);
        assert_eq!(g.data[100], 1.0);
    }

    #[test]
    fn blacks_move_the_black_point() {
        let mut up = ramp();
        apply(&mut up, &params(0.0, 0.0, 0.0, 1.0));
        assert!((up.data[0] - 0.12).abs() < 1e-6);
        assert_eq!(up.data[100], 1.0);
        let mut down = ramp();
        apply(&mut down, &params(0.0, 0.0, 0.0, -1.0));
        // (L − 0.12)/(0.88): everything below 0.12 becomes black.
        assert_eq!(down.data[10], 0.0);
        assert!((down.data[100] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn black_and_white_stay_finite() {
        for v in [0.0f32, 1.0] {
            for t in [-1.0, 1.0] {
                let mut g = GrayF32 {
                    w: 2,
                    h: 1,
                    data: alloc::vec![v; 2],
                };
                apply(&mut g, &params(t, t, t, t));
                assert!(g.data.iter().all(|x| x.is_finite()));
            }
        }
    }
}
