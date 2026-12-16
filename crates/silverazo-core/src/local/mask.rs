//! Silverazo's use of the shared local-adjustment masks (`azo_core::local::mask`): combining the masks of
//! the active adjustments into per-slider deltas (BUILD_PLAN §7.5).

pub use azo_core::local::mask::*;

use crate::image::GrayF32;
use crate::settings::{LocalShape, LocalSlider, Settings};
use alloc::vec;
use alloc::vec::Vec;

/// Masks of every active adjustment of `s`, with its index in `s.local.list`.
pub fn all_masks(
    s: &Settings,
    ms: &mut MaskSource,
    refs: &mut Vec<RefColor>,
) -> Vec<(usize, GrayF32)> {
    let on = s.local.present && s.local.enabled;
    s.local
        .list
        .iter()
        .enumerate()
        .filter(|(_, a)| on && a.enabled)
        .map(|(i, a)| (i, adjustment_mask(a, ms, refs)))
        .collect()
}

/// Per-slider deltas (as fractions, `v / 100`) from the local adjustments.
#[derive(Clone, Debug, Default)]
pub struct LocalFields {
    delta: [Option<GrayF32>; 11],
}

impl LocalFields {
    /// No local deltas.
    pub fn none() -> Self {
        Self::default()
    }

    /// Takes the delta of slider `k` out, as a field with the given global value.
    pub fn take(&mut self, k: LocalSlider, global: f32) -> crate::local::field::Field {
        crate::local::field::Field {
            global,
            delta: self.delta[k.index()].take(),
        }
    }

    /// True when slider `k` has a delta.
    pub fn has(&self, k: LocalSlider) -> bool {
        self.delta[k.index()].is_some()
    }
}

/// Combines the adjustments into deltas for the sliders `wanted` (§7.5):
/// `delta_k = Σ w_i · v_ik / max(1, Σ w_i)` over all active adjustments (neutral ones have `v = 0`, so
/// overlapping them dilutes the others). Sliders that no adjustment uses get no delta.
pub fn fields(
    s: &Settings,
    ms: &mut MaskSource,
    refs: &mut Vec<RefColor>,
    wanted: impl Fn(LocalSlider) -> bool,
) -> LocalFields {
    let used: Vec<LocalSlider> = LocalSlider::ALL
        .into_iter()
        .filter(|&k| wanted(k) && s.local_uses(k))
        .collect();
    let mut out = LocalFields::none();
    if used.is_empty() {
        return out;
    }
    let (w, h) = (ms.src.w, ms.src.h);
    let n = (w * h) as usize;
    let mut sum_w = vec![0.0f32; n];
    let mut num: Vec<(LocalSlider, Vec<f32>)> = used.iter().map(|&k| (k, vec![0.0; n])).collect();
    for (i, m) in all_masks(s, ms, refs) {
        let vals = s.local.list[i].values;
        for (a, b) in sum_w.iter_mut().zip(&m.data) {
            *a += b;
        }
        for (k, acc) in &mut num {
            let v = vals.get(*k) / 100.0;
            if v != 0.0 {
                for (a, b) in acc.iter_mut().zip(&m.data) {
                    *a += b * v;
                }
            }
        }
    }
    for (k, mut acc) in num {
        for (a, sw) in acc.iter_mut().zip(&sum_w) {
            *a /= sw.max(1.0);
        }
        out.delta[k.index()] = Some(GrayF32 { w, h, data: acc });
    }
    out
}

/// Sum of all active masks, clamped to 1 (the "B&W mask" overlay).
pub fn combined_mask(s: &Settings, ms: &mut MaskSource, refs: &mut Vec<RefColor>) -> GrayF32 {
    let mut out = GrayF32::new(ms.src.w, ms.src.h);
    for (_, m) in all_masks(s, ms, refs) {
        for (a, b) in out.data.iter_mut().zip(&m.data) {
            *a = (*a + b).min(1.0);
        }
    }
    out
}

/// How far (in % of the short side) the masks themselves reach beyond their pixel (polygon feather, 2σ).
pub fn mask_reach_pct(s: &Settings) -> f32 {
    s.active_locals()
        .map(|a| match &a.shape {
            LocalShape::Polygon { feather, .. } | LocalShape::Ai { feather, .. } => {
                2.0 * feather / 100.0 * 5.0
            }
            _ => 0.0,
        })
        .fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filters::Canvas;
    use crate::image::ImageF32;
    use crate::settings::{LocalAdj, LocalShape, LocalValues, MaskImage};
    use alloc::string::ToString;

    fn flat(w: u32, h: u32, c: [f32; 3]) -> ImageF32 {
        ImageF32 {
            w,
            h,
            data: vec![c; (w * h) as usize],
        }
    }

    fn settings(list: Vec<LocalAdj>) -> Settings {
        let mut s = Settings::neutral();
        s.local.present = true;
        s.local.list = list;
        s
    }

    fn point(c: [f32; 2], br: f32) -> LocalAdj {
        let mut a = LocalAdj::new("p".to_string(), LocalShape::point(c));
        a.values.brightness = br;
        a
    }

    fn mask_of(a: &LocalAdj, img: &ImageF32) -> GrayF32 {
        let mut ms = MaskSource::new(img, Canvas::whole(img.w, img.h));
        adjustment_mask(a, &mut ms, &mut Vec::new())
    }

    #[test]
    fn point_is_full_at_centre_and_zero_outside() {
        let img = flat(100, 100, [0.3, 0.3, 0.3]);
        let m = mask_of(&point([0.5, 0.5], 50.0), &img);
        assert!(m.data[50 * 100 + 50] > 0.95);
        assert_eq!(m.data[0], 0.0);
    }

    #[test]
    fn neutral_point_fully_overlapping_halves_the_effect() {
        // Phase 6 acceptance: the normalisation test.
        let img = flat(64, 64, [0.4, 0.2, 0.1]);
        let mut big = point([0.5, 0.5], 60.0);
        if let LocalShape::Point {
            size, diffusion, ..
        } = &mut big.shape
        {
            *size = 100.0;
            *diffusion = 0.0;
        }
        let mut neutral = big.clone();
        neutral.values = LocalValues::default();
        neutral.neutral = true;

        let one = fields(
            &settings(vec![big.clone()]),
            &mut MaskSource::new(&img, Canvas::whole(64, 64)),
            &mut Vec::new(),
            |_| true,
        );
        let two = fields(
            &settings(vec![big, neutral]),
            &mut MaskSource::new(&img, Canvas::whole(64, 64)),
            &mut Vec::new(),
            |_| true,
        );
        let i = 32 * 64 + 32;
        let a = one.delta[0].as_ref().unwrap().data[i];
        let b = two.delta[0].as_ref().unwrap().data[i];
        assert!((a - 0.6).abs() < 1e-4, "{a}");
        assert!((b - a / 2.0).abs() < 1e-4, "{b}");
    }

    #[test]
    fn inverted_mask_is_one_minus_mask() {
        let mut img = flat(40, 30, [0.0; 3]);
        for (i, p) in img.data.iter_mut().enumerate() {
            let x = (i % 40) as f32 / 40.0;
            *p = [x, 0.5 - x / 2.0, 0.2];
        }
        let shapes = [
            LocalShape::point([0.3, 0.6]),
            LocalShape::line([0.5, 0.2]),
            LocalShape::Polygon {
                points: vec![[0.1, 0.1], [0.8, 0.2], [0.5, 0.9]],
                feather: 30.0,
            },
            LocalShape::luminosity(0.4),
            LocalShape::color(20.0),
        ];
        for shape in shapes {
            let a = LocalAdj::new("x".to_string(), shape);
            let mut b = a.clone();
            b.invert = true;
            let (ma, mb) = (mask_of(&a, &img), mask_of(&b, &img));
            for (x, y) in ma.data.iter().zip(&mb.data) {
                assert!((x + y - 1.0).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn colour_similarity_selects_like_colours() {
        // Left half red, right half blue; a big point on the red half affects red only.
        let mut img = flat(40, 20, [0.0; 3]);
        for (i, p) in img.data.iter_mut().enumerate() {
            *p = if i % 40 < 20 {
                [0.6, 0.05, 0.05]
            } else {
                [0.05, 0.05, 0.6]
            };
        }
        let mut a = point([0.25, 0.5], 50.0);
        if let LocalShape::Point { size, .. } = &mut a.shape {
            *size = 100.0;
        }
        let m = mask_of(&a, &img);
        assert!(m.data[10 * 40 + 18] > 0.5);
        assert!(m.data[10 * 40 + 22] < 0.05);
    }

    #[test]
    fn line_fades_from_centre_to_handle() {
        let img = flat(10, 100, [0.3; 3]);
        let a = LocalAdj::new(
            "l".to_string(),
            LocalShape::Line {
                center: [0.5, 0.2],
                handle: [0.5, 0.6],
            },
        );
        let m = mask_of(&a, &img);
        let at = |y: usize| m.data[y * 10 + 5];
        assert!((at(5) - 1.0).abs() < 1e-6);
        assert!(at(30) > at(50) && at(50) > 0.0);
        assert_eq!(at(80), 0.0);
    }

    #[test]
    fn range_masks_follow_their_trapezoid() {
        let mut img = flat(3, 1, [0.0; 3]);
        img.data = vec![[0.0; 3], [0.21, 0.21, 0.21], [1.0; 3]];
        let m = mask_of(
            &LocalAdj::new("l".into(), LocalShape::luminosity(0.5)),
            &img,
        );
        assert_eq!(m.data, vec![0.0, 1.0, 0.0]);
        assert!((hue_trapezoid(&[-30.0, -10.0, 10.0, 30.0], 350.0) - 1.0).abs() < 1e-6);
        assert_eq!(hue_trapezoid(&[-30.0, -10.0, 10.0, 30.0], 180.0), 0.0);
        // Grey pixels are left out of colour masks.
        let g = mask_of(
            &LocalAdj::new("c".into(), LocalShape::color(0.0)),
            &flat(2, 1, [0.5; 3]),
        );
        assert_eq!(g.data, vec![0.0, 0.0]);
    }

    fn mask_image(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> MaskImage {
        let data = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect();
        MaskImage {
            w,
            h,
            data: alloc::sync::Arc::new(data),
        }
    }

    #[test]
    fn ai_mask_is_used_and_feathered() {
        let img = flat(40, 40, [0.3; 3]);
        let mut a = LocalAdj::new("o".into(), LocalShape::ai(false, [0.25, 0.5], true));
        // No mask yet: no effect.
        assert!(mask_of(&a, &img).data.iter().all(|&v| v == 0.0));
        if let LocalShape::Ai { mask, .. } = &mut a.shape {
            *mask = mask_image(20, 20, |x, _| if x < 10 { 255 } else { 0 });
        }
        let hard = mask_of(&a, &img);
        assert!(hard.data[20 * 40 + 5] > 0.99 && hard.data[20 * 40 + 35] < 0.01);
        if let LocalShape::Ai { feather, .. } = &mut a.shape {
            *feather = 100.0;
        }
        let soft = mask_of(&a, &img);
        // Feathering spreads the edge: just outside it now gets some effect.
        assert!(soft.data[20 * 40 + 22] > hard.data[20 * 40 + 22] + 0.05);
    }

    #[test]
    fn depth_mask_follows_its_trapezoid() {
        let img = flat(10, 1, [0.3; 3]);
        let mut a = LocalAdj::new("d".into(), LocalShape::depth());
        // No depth map yet: no effect.
        assert!(mask_of(&a, &img).data.iter().all(|&v| v == 0.0));
        if let LocalShape::Depth { depth, trap, .. } = &mut a.shape {
            // Nearness grows to the right.
            *depth = mask_image(10, 1, |x, _| (x * 255 / 9) as u8);
            *trap = [0.5, 0.7, 1.0, 1.0];
        }
        let m = mask_of(&a, &img);
        assert_eq!(m.data[0], 0.0);
        assert!(m.data[9] > 0.99);
        assert!(m.data[5] > 0.0 && m.data[5] < 1.0);
    }

    #[test]
    fn ai_shapes_survive_json() {
        let mut s = settings(vec![
            LocalAdj::new("o".into(), LocalShape::ai(true, [0.2, 0.3], true)),
            LocalAdj::new("d".into(), LocalShape::depth()),
        ]);
        if let LocalShape::Ai { mask, .. } = &mut s.local.list[0].shape {
            *mask = mask_image(3, 2, |x, y| (x * 40 + y) as u8);
        }
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.local.list, s.local.list);
    }

    #[test]
    fn tiles_see_the_same_mask() {
        let mut img = flat(60, 40, [0.0; 3]);
        for (i, p) in img.data.iter_mut().enumerate() {
            *p = [(i % 60) as f32 / 60.0, 0.3, (i / 60) as f32 / 40.0];
        }
        let a = point([0.4, 0.5], 30.0);
        let mut refs = Vec::new();
        let whole = adjustment_mask(
            &a,
            &mut MaskSource::new(&img, Canvas::whole(60, 40)),
            &mut refs,
        );
        let tile = crate::pipeline::crop_rgb(
            &img,
            crate::pipeline::Region {
                x: 30,
                y: 10,
                w: 30,
                h: 30,
            },
        );
        let canvas = Canvas {
            w: 60.0,
            h: 40.0,
            ox: 30,
            oy: 10,
        };
        let part = adjustment_mask(&a, &mut MaskSource::new(&tile, canvas), &mut refs);
        for y in 0..30 {
            for x in 0..30 {
                assert_eq!(part.data[y * 30 + x], whole.data[(y + 10) * 60 + x + 30]);
            }
        }
    }
}
