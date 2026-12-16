//! Shared built-in looks: toning, vignette, burn-edge and border
//! presets and film-grain profiles.
//!
//! These are data tables. Parameter ranges and defaults stay in `settings.rs`.

pub mod borders;

pub mod burns;

pub mod tonings;
pub mod vignettes;

/// A film-grain profile (BUILD_PLAN §6.7). Intensity scales `amplitude` (100 % = profile), the Size slider
/// multiplies `size_px`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrainProfile {
    pub id: &'static str,
    pub name: &'static str,
    /// Grain σ in full-resolution pixels.
    pub size_px: f32,
    /// Amplitude in L units.
    pub amplitude: f32,
    /// Hardness 0..1.
    pub hardness: f32,
    /// Share of the coarser second octave 0..1.
    pub clumping: f32,
}

const fn g(
    id: &'static str,
    name: &'static str,
    size_px: f32,
    amplitude: f32,
    hardness: f32,
    clumping: f32,
) -> GrainProfile {
    GrainProfile {
        id,
        name,
        size_px,
        amplitude,
        hardness,
        clumping,
    }
}

/// The 12 generic film-grain profiles. Values are starting points (see `docs/tuning.md`).
pub const FILM_GRAIN_PROFILES: &[GrainProfile] = &[
    g("fine_50", "Fine 50", 0.45, 0.025, 0.10, 0.10),
    g("fine_100", "Fine 100", 0.55, 0.030, 0.15, 0.15),
    g("classic_125", "Classic 125", 0.70, 0.035, 0.20, 0.25),
    g("classic_400", "Classic 400", 0.95, 0.050, 0.30, 0.35),
    g("tgrain_100", "T-Grain 100", 0.50, 0.025, 0.10, 0.05),
    g("tgrain_400", "T-Grain 400", 0.80, 0.040, 0.20, 0.15),
    g("push_800", "Push 800", 1.10, 0.060, 0.40, 0.40),
    g("push_1600", "Push 1600", 1.40, 0.075, 0.50, 0.50),
    g("push_3200", "Push 3200", 1.80, 0.090, 0.60, 0.60),
    g("ortho_25", "Ortho 25", 0.40, 0.020, 0.30, 0.05),
    g("infrared_400", "Infrared 400", 1.20, 0.060, 0.25, 0.45),
    g("cinema_250", "Cinema 250", 0.85, 0.045, 0.20, 0.30),
];

/// Number of image-border types (`type_1` … `type_15`, BUILD_PLAN §6.12).
pub const BORDER_TYPES: u8 = 15;

/// Film-grain profile by id.
pub fn grain_profile(id: &str) -> Option<&'static GrainProfile> {
    FILM_GRAIN_PROFILES.iter().find(|p| p.id == id)
}

/// Film-grain profile id by id or UI name (case-insensitive).
pub fn grain_profile_by_name(s: &str) -> Option<&'static str> {
    FILM_GRAIN_PROFILES
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(s) || p.name.eq_ignore_ascii_case(s))
        .map(|p| p.id)
}

/// The 8 colour film-grain profiles (Colorazo BUILD_PLAN §6.25). Same model as the B&W list; the app adds
/// chroma grain at 30 % for these. Values are starting points (see `docs/tuning.md`).
pub const COLOR_GRAIN_PROFILES: &[GrainProfile] = &[
    g("color_neg_100", "Color Neg 100", 0.55, 0.028, 0.15, 0.15),
    g("color_neg_200", "Color Neg 200", 0.65, 0.033, 0.18, 0.20),
    g("color_neg_400", "Color Neg 400", 0.85, 0.045, 0.22, 0.30),
    g("color_neg_800", "Color Neg 800", 1.05, 0.058, 0.30, 0.40),
    g("color_neg_1600", "Color Neg 1600", 1.35, 0.072, 0.40, 0.50),
    g("slide_50", "Slide 50", 0.42, 0.020, 0.12, 0.08),
    g("slide_100", "Slide 100", 0.50, 0.025, 0.15, 0.10),
    g("slide_400", "Slide 400", 0.80, 0.042, 0.25, 0.25),
];

/// A profile of either list by id, and whether it is a colour profile.
pub fn any_grain_profile(id: &str) -> Option<(&'static GrainProfile, bool)> {
    grain_profile(id).map(|p| (p, false)).or_else(|| {
        COLOR_GRAIN_PROFILES
            .iter()
            .find(|p| p.id == id)
            .map(|p| (p, true))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grain_profile_ids_are_unique_across_lists() {
        let all: alloc::vec::Vec<_> = FILM_GRAIN_PROFILES
            .iter()
            .chain(COLOR_GRAIN_PROFILES)
            .map(|p| p.id)
            .collect();
        for (i, a) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(a), "{a}");
        }
        assert_eq!(COLOR_GRAIN_PROFILES.len(), 8);
        assert_eq!(any_grain_profile("slide_100").map(|p| p.1), Some(true));
        assert_eq!(any_grain_profile("fine_50").map(|p| p.1), Some(false));
    }
}
