//! Vignette presets (BUILD_PLAN §6.10): (amount, shape, size).

use crate::settings::Vignette;
use alloc::string::ToString;

#[derive(Clone, Copy, Debug)]
pub struct VignettePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub amount: f32,
    pub shape: f32,
    pub size: f32,
}

const fn v(
    id: &'static str,
    name: &'static str,
    amount: f32,
    shape: f32,
    size: f32,
) -> VignettePreset {
    VignettePreset {
        id,
        name,
        amount,
        shape,
        size,
    }
}

pub const VIGNETTES: &[VignettePreset] = &[
    v("off", "Off", 0., 0., 50.),
    v("lens_darken_soft", "Lens Darken Soft", -30., 0., 60.),
    v("lens_darken_strong", "Lens Darken Strong", -60., 0., 45.),
    v("lens_lighten", "Lens Lighten", 40., 0., 55.),
    v("square_darken", "Square Darken", -40., 80., 55.),
    v("spotlight", "Spotlight", -80., 20., 25.),
    v("high_key_white", "High-Key White", 70., 50., 40.),
];

/// Vignette preset by id or UI name (case-insensitive).
pub fn vignette_by_name(s: &str) -> Option<&'static VignettePreset> {
    VIGNETTES
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(s) || p.name.eq_ignore_ascii_case(s))
}

impl VignettePreset {
    /// Writes this preset into `v` (flags and centre are kept).
    pub fn apply_to(&self, v: &mut Vignette) {
        v.vignette_id = self.id.to_string();
        v.amount = self.amount;
        v.shape = self.shape;
        v.size = self.size;
    }
}
