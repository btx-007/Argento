//! Film type tone step (BUILD_PLAN §5 step 5, §6.2): levels, then the RGB curve, on `L`.
//!
//! Selecting a film writes its characteristic curve into the Film Types curve (see
//! `settings::FilmTypes::select`), so "film type tone curve, then Levels & Curves" is one curve here and
//! the film's curve is never applied twice. The film's sensitivity is used by the B&W conversion
//! (`filters::bw`), its grain values by the grain filter (Phase 3).

use super::curves::{apply_curve, apply_levels};
use crate::image::GrayF32;
use crate::settings::FilmTypes;

/// Applies the Film Types levels and RGB curve to `L` in place (nothing when the section is disabled).
pub fn apply_tone(l: &mut GrayF32, film: &FilmTypes) {
    if !film.enabled {
        return;
    }
    apply_levels(l, &film.levels);
    apply_curve(l, &film.curves.rgb);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn film_curve_changes_tones_and_neutral_does_not() {
        let data: Vec<f32> = (0..=100).map(|i| i as f32 / 100.0).collect();
        let g = GrayF32 { w: 101, h: 1, data };
        let mut neutral = g.clone();
        apply_tone(&mut neutral, &FilmTypes::default());
        assert_eq!(neutral, g);

        let mut f = FilmTypes::default();
        f.select_id("pan3200");
        let mut strong = g.clone();
        apply_tone(&mut strong, &f);
        // Strong S: shadows darker, highlights brighter.
        assert!(strong.data[25] < g.data[25]);
        assert!(strong.data[75] > g.data[75]);

        f.enabled = false;
        let mut off = g.clone();
        apply_tone(&mut off, &f);
        assert_eq!(off, g);
    }
}
