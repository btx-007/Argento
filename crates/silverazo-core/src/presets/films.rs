//! Generic film types (BUILD_PLAN §6.2). Selecting a film writes these values into the Film Types
//! section (see `settings::FilmTypes::select`).
//!
//! Curves are the plan's starting points. The plan names some curve characters without numbers
//! ("inverted-ish toe", "lifted greens glow", "crushed blacks"); the points chosen for them are noted in
//! `docs/tuning.md`.

/// A film type.
#[derive(Clone, Copy, Debug)]
pub struct Film {
    pub id: &'static str,
    /// UI name.
    pub name: &'static str,
    /// Sensitivity in % for red, yellow, green, cyan, blue, violet.
    pub sensitivity: [f32; 6],
    /// Tone curve points (x, y), including both end points.
    pub curve: &'static [[f32; 2]],
    pub grain_per_pixel: f32,
    pub hardness: f32,
}

const LINEAR: &[[f32; 2]] = &[[0.0, 0.0], [1.0, 1.0]];
const MILD_S: &[[f32; 2]] = &[[0.0, 0.0], [0.25, 0.22], [0.75, 0.79], [1.0, 1.0]];
const MEDIUM_S: &[[f32; 2]] = &[[0.0, 0.0], [0.25, 0.19], [0.75, 0.82], [1.0, 1.0]];
const CRISP_S: &[[f32; 2]] = &[[0.0, 0.0], [0.2, 0.15], [0.8, 0.86], [1.0, 1.0]];
const STRONG_S: &[[f32; 2]] = &[[0.0, 0.0], [0.25, 0.14], [0.75, 0.88], [1.0, 1.0]];
const STRONG_S_CRUSHED: &[[f32; 2]] = &[
    [0.0, 0.0],
    [0.1, 0.02],
    [0.25, 0.13],
    [0.75, 0.88],
    [1.0, 1.0],
];
const VERY_STRONG_S: &[[f32; 2]] = &[[0.0, 0.0], [0.3, 0.08], [0.7, 0.93], [1.0, 1.0]];
const SOFT_SHOULDER: &[[f32; 2]] = &[
    [0.0, 0.0],
    [0.25, 0.22],
    [0.75, 0.78],
    [0.9, 0.88],
    [1.0, 1.0],
];
const MEDIUM_S_SOFT_SHOULDER: &[[f32; 2]] = &[
    [0.0, 0.0],
    [0.25, 0.19],
    [0.75, 0.80],
    [0.9, 0.89],
    [1.0, 1.0],
];
const FLAT: &[[f32; 2]] = &[[0.0, 0.08], [1.0, 0.92]];
/// Infrared "lifted greens glow": the glow comes from the green sensitivity; the curve lifts the
/// upper midtones a little.
const GLOW: &[[f32; 2]] = &[[0.0, 0.0], [0.25, 0.2], [0.6, 0.7], [1.0, 1.0]];
/// Medical film "inverted-ish toe": lifted, long toe and compressed top.
const XRAY_TOE: &[[f32; 2]] = &[[0.0, 0.06], [0.3, 0.16], [0.7, 0.78], [1.0, 0.96]];

/// All films, in UI order. The first one is the default.
pub const FILMS: &[Film] = &[
    film(
        "neutral",
        "Neutral",
        [0., 0., 0., 0., 0., 0.],
        LINEAR,
        500.,
        0.,
    ),
    film(
        "pan50",
        "Fine Pan 50",
        [10., 5., 0., -5., -10., -10.],
        MILD_S,
        450.,
        10.,
    ),
    film(
        "pan100",
        "Classic Pan 100",
        [5., 5., 5., 0., -5., -5.],
        MILD_S,
        400.,
        15.,
    ),
    film(
        "pan125",
        "Portrait Pan 125",
        [15., 10., -5., -5., 0., 0.],
        SOFT_SHOULDER,
        380.,
        10.,
    ),
    film(
        "pan400",
        "Classic Pan 400",
        [0., 10., 10., 0., -10., -15.],
        MEDIUM_S,
        260.,
        30.,
    ),
    film(
        "tgrain400",
        "Modern T-Grain 400",
        [5., 5., 5., 0., -5., -5.],
        CRISP_S,
        320.,
        20.,
    ),
    film(
        "pan1600",
        "Push 1600",
        [0., 5., 5., 0., -5., -10.],
        STRONG_S_CRUSHED,
        120.,
        55.,
    ),
    film(
        "pan3200",
        "Push 3200",
        [0., 0., 0., 0., 0., 0.],
        STRONG_S,
        80.,
        70.,
    ),
    film(
        "ortho",
        "Ortho",
        [-60., -10., 20., 30., 40., 30.],
        MEDIUM_S,
        350.,
        25.,
    ),
    film(
        "infrared",
        "Infrared",
        [40., 30., 80., -20., -60., -40.],
        GLOW,
        300.,
        40.,
    ),
    film(
        "redsens",
        "Red Sensitive",
        [60., 30., -20., -30., -40., -30.],
        MEDIUM_S,
        300.,
        30.,
    ),
    film(
        "lowcon",
        "Low Contrast",
        [0., 0., 0., 0., 0., 0.],
        FLAT,
        400.,
        10.,
    ),
    film(
        "highcon",
        "High Contrast Lith",
        [10., 10., 0., 0., -10., -10.],
        VERY_STRONG_S,
        200.,
        60.,
    ),
    film(
        "paper",
        "Paper Negative",
        [-40., 0., 20., 30., 20., 10.],
        STRONG_S,
        150.,
        50.,
    ),
    film(
        "xray",
        "Medical Film",
        [0., 0., 0., 0., 0., 0.],
        XRAY_TOE,
        220.,
        40.,
    ),
    film(
        "cinema",
        "Cinema Pan",
        [5., 10., 5., -5., -5., -5.],
        MEDIUM_S_SOFT_SHOULDER,
        280.,
        25.,
    ),
];

const fn film(
    id: &'static str,
    name: &'static str,
    sensitivity: [f32; 6],
    curve: &'static [[f32; 2]],
    grain_per_pixel: f32,
    hardness: f32,
) -> Film {
    Film {
        id,
        name,
        sensitivity,
        curve,
        grain_per_pixel,
        hardness,
    }
}

/// Film by id (case-insensitive).
pub fn film_by_id(id: &str) -> Option<&'static Film> {
    FILMS.iter().find(|f| f.id.eq_ignore_ascii_case(id))
}

/// Film by id or UI name (case-insensitive), for the CLI.
pub fn film_by_name(s: &str) -> Option<&'static Film> {
    film_by_id(s).or_else(|| FILMS.iter().find(|f| f.name.eq_ignore_ascii_case(s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn films_are_valid() {
        assert_eq!(FILMS.len(), 16);
        assert_eq!(FILMS[0].id, "neutral");
        for f in FILMS {
            assert!(f.curve.len() >= 2, "{}", f.id);
            assert!(f.curve.windows(2).all(|w| w[0][0] < w[1][0]), "{}", f.id);
            assert!(f.curve.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
            assert!(f.sensitivity.iter().all(|v| (-100.0..=100.0).contains(v)));
            assert!((0.0..=500.0).contains(&f.grain_per_pixel));
        }
        assert_eq!(film_by_name("classic pan 400").unwrap().id, "pan400");
    }
}
