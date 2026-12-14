//! Selective colorization (BUILD_PLAN §7.6): blends the original colour back into the B&W result where
//! the local "StC" field is positive. There is no global slider; the field comes from local adjustments
//! (Phase 6). Until then the pipeline calls this with a zero field, which is a no-op.
//!
//! `out = lerp(bw, colour_scaled, clamp01(delta))`, `colour_scaled = colour · luma(bw)/luma(colour)`
//! (so the current luminance is kept; a black original pixel gives the gray value).

use crate::color::luma709;
use crate::image::ImageF32;
use crate::local::field::Field;
use crate::math::{clamp01, lerp};
use crate::par;

pub fn apply(bw: &mut ImageF32, original: &ImageF32, amount: &Field) {
    if amount.is_zero() {
        return;
    }
    assert_eq!((bw.w, bw.h), (original.w, original.h));
    par::for_each_chunk_mut(&mut bw.data, |start, chunk| {
        for (j, px) in chunk.iter_mut().enumerate() {
            let i = start + j;
            let t = clamp01(amount.at(i));
            if t == 0.0 {
                continue;
            }
            let c = original.data[i];
            let (yb, yc) = (luma709(*px), luma709(c));
            let scaled = if yc > 1e-6 {
                c.map(|v| v * yb / yc)
            } else {
                [yb; 3]
            };
            *px = [0, 1, 2].map(|k| clamp01(lerp(px[k], scaled[k], t)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_identity_and_full_restores_hue() {
        let orig = ImageF32 {
            w: 1,
            h: 1,
            data: alloc::vec![[0.4, 0.1, 0.05]],
        };
        let gray = ImageF32 {
            w: 1,
            h: 1,
            data: alloc::vec![[0.2; 3]],
        };
        let mut a = gray.clone();
        apply(&mut a, &orig, &Field::constant(0.0));
        assert_eq!(a, gray);
        apply(&mut a, &orig, &Field::constant(1.0));
        let p = a.data[0];
        assert!(p[0] > p[1] && p[1] > p[2]);
        assert!((luma709(p) - 0.2).abs() < 1e-4);
    }
}
