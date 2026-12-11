//! Parameter fields (BUILD_PLAN §5, §7.5).
//!
//! Every tone filter takes a `Field` instead of a scalar: the per-pixel value is
//! `global + delta(x, y)`. Without local adjustments `delta` is `None` and the field is a constant,
//! so filters can take a fast path.

use crate::image::GrayF32;

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// The slider value as a fraction (`t = v / 100`).
    pub global: f32,
    /// Per-pixel additions from local adjustments, same size as the image being filtered.
    pub delta: Option<GrayF32>,
}

impl Field {
    /// A constant field (no local adjustments).
    pub fn constant(global: f32) -> Self {
        Self {
            global,
            delta: None,
        }
    }

    /// Value at pixel index `i`.
    #[inline]
    pub fn at(&self, i: usize) -> f32 {
        match &self.delta {
            Some(d) => self.global + d.data[i],
            None => self.global,
        }
    }

    /// True when the value is 0 everywhere, so the filter can be skipped entirely.
    pub fn is_zero(&self) -> bool {
        self.global == 0.0
            && self
                .delta
                .as_ref()
                .is_none_or(|d| d.data.iter().all(|&v| v == 0.0))
    }

    /// `Some(value)` when the field is the same at every pixel.
    pub fn as_constant(&self) -> Option<f32> {
        match self.delta {
            None => Some(self.global),
            Some(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn field_adds_delta() {
        let f = Field {
            global: 0.2,
            delta: Some(GrayF32 {
                w: 2,
                h: 1,
                data: vec![0.0, 0.3],
            }),
        };
        assert_eq!(f.at(0), 0.2);
        assert!((f.at(1) - 0.5).abs() < 1e-6);
        assert!(!f.is_zero());
        assert!(Field::constant(0.0).is_zero());
    }
}
