//! The numbered built-in presets (BUILD_PLAN §8.1), compiled from a compact recipe table.
//!
//! A recipe lists only what differs from 000 Neutral; [`BuiltinPreset::settings`] turns it into full
//! [`Settings`] and marks every section it touches as present.
//!
//! Categories are balanced to the manual's counts (Classic 16, Landscape 5, Modern 16, Portrait 11,
//! Street 7, Tinted 10, Trending 6, Vintage 18); the six trending looks are numbered 048–053
//! (BUILD_PLAN §8.1, recorded in docs/tuning.md). 000 Neutral belongs to no category ("All Built-in" only).

use super::burns::burn_by_name;
use super::films::film_by_name;
use super::grain_profile_by_name;
use super::tonings::toning_by_name;
use super::vignettes::vignette_by_name;
use crate::settings::{ColorFilter, ColorFilterPreset, Settings};
use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Classic,
    Landscape,
    Modern,
    Portrait,
    Street,
    Tinted,
    Trending,
    Vintage,
}

impl Category {
    pub const ALL: [Category; 8] = [
        Category::Classic,
        Category::Landscape,
        Category::Modern,
        Category::Portrait,
        Category::Street,
        Category::Tinted,
        Category::Trending,
        Category::Vintage,
    ];

    /// Stable lower-case id (for saved workspace settings and translation keys).
    pub fn id(self) -> &'static str {
        match self {
            Category::Classic => "classic",
            Category::Landscape => "landscape",
            Category::Modern => "modern",
            Category::Portrait => "portrait",
            Category::Street => "street",
            Category::Tinted => "tinted",
            Category::Trending => "trending",
            Category::Vintage => "vintage",
        }
    }
}

/// One recipe item (abbreviations as in BUILD_PLAN §8.1). Values are slider values in %.
#[derive(Clone, Copy, Debug)]
pub enum R {
    Br(f32),
    Ct(f32),
    Sc(f32),
    Db(f32),
    Aw(f32),
    Ab(f32),
    St(f32),
    Fs(f32),
    Hi(f32),
    Mi(f32),
    Sh(f32),
    /// Colour filter preset at strength.
    Cf(ColorFilterPreset, f32),
    /// Film id.
    Film(&'static str),
    /// Film-grain profile name at intensity.
    Fg(&'static str, f32),
    /// Toning preset name at strength.
    Tone(&'static str, f32),
    /// Vignette preset name.
    Vig(&'static str),
    /// Burn-edges preset name.
    Burn(&'static str),
    /// Border type number at size.
    Bd(u8, f32),
    /// Haze removal.
    Cv(f32),
    /// Selective tones: blacks.
    Stb(f32),
    /// RGB curve points.
    Curve(&'static [[f32; 2]]),
}

#[derive(Clone, Copy, Debug)]
pub struct BuiltinPreset {
    /// "000" … "063".
    pub number: &'static str,
    pub name: &'static str,
    pub categories: &'static [Category],
    pub recipe: &'static [R],
}

impl BuiltinPreset {
    /// "021 Dark Sky".
    pub fn full_name(&self) -> alloc::string::String {
        format!("{} {}", self.number, self.name)
    }

    /// Full settings for this preset.
    ///
    /// # Panics
    /// If a recipe names an unknown film, toning, vignette, burn or grain profile (a test guards this).
    pub fn settings(&self) -> Settings {
        let mut s = Settings::default();
        for item in self.recipe {
            let b = &mut s.basic;
            match *item {
                R::Br(v) => b.brightness = v,
                R::Ct(v) => b.contrast = v,
                R::Sc(v) => b.soft_contrast = v,
                R::Db(v) => b.dynamic_brightness = v,
                R::Aw(v) => b.amplify_whites = v,
                R::Ab(v) => b.amplify_blacks = v,
                R::St(v) => b.structure = v,
                R::Fs(v) => b.fine_structure = v,
                R::Hi(v) => b.highlights = v,
                R::Mi(v) => b.midtones = v,
                R::Sh(v) => b.shadows = v,
                R::Cf(p, v) => s.color_filter = ColorFilter::with(p, v),
                R::Film(id) => {
                    let f = film_by_name(id).unwrap_or_else(|| panic!("unknown film {id}"));
                    s.film.select(f);
                }
                R::Fg(name, v) => {
                    let id = grain_profile_by_name(name)
                        .unwrap_or_else(|| panic!("unknown grain profile {name}"));
                    s.film_grain.present = true;
                    s.film_grain.profile_id = id.to_string();
                    s.film_grain.intensity = v;
                }
                R::Tone(name, v) => {
                    let p = toning_by_name(name).unwrap_or_else(|| panic!("unknown toning {name}"));
                    p.apply_to(&mut s.toning);
                    s.toning.present = true;
                    s.toning.strength = v;
                }
                R::Vig(name) => {
                    let p =
                        vignette_by_name(name).unwrap_or_else(|| panic!("unknown vignette {name}"));
                    p.apply_to(&mut s.vignette);
                    s.vignette.present = true;
                }
                R::Burn(name) => {
                    let p = burn_by_name(name).unwrap_or_else(|| panic!("unknown burn {name}"));
                    p.apply_to(&mut s.burn_edges);
                    s.burn_edges.present = true;
                }
                R::Bd(n, size) => {
                    s.borders.present = true;
                    s.borders.border_id = format!("type_{n}");
                    s.borders.size = size;
                }
                R::Cv(v) => {
                    s.haze.present = true;
                    s.haze.intensity = v;
                }
                R::Stb(v) => {
                    s.selective_tones.present = true;
                    s.selective_tones.blacks = v;
                }
                R::Curve(pts) => s.film.curves.rgb = pts.to_vec(),
            }
            if matches!(
                item,
                R::Br(_)
                    | R::Ct(_)
                    | R::Sc(_)
                    | R::Db(_)
                    | R::Aw(_)
                    | R::Ab(_)
                    | R::St(_)
                    | R::Fs(_)
                    | R::Hi(_)
                    | R::Mi(_)
                    | R::Sh(_)
            ) {
                s.basic.present = true;
            }
        }
        s.clamp();
        s
    }
}

/// Finds a preset by number ("021"), name ("Dark Sky") or both ("021 Dark Sky"), case-insensitive.
pub fn find(query: &str) -> Option<&'static BuiltinPreset> {
    let q = query.trim();
    BUILTIN.iter().find(|p| {
        p.number.eq_ignore_ascii_case(q)
            || p.name.eq_ignore_ascii_case(q)
            || p.full_name().eq_ignore_ascii_case(q)
    })
}

/// Presets in a category.
pub fn in_category(c: Category) -> Vec<&'static BuiltinPreset> {
    BUILTIN
        .iter()
        .filter(|p| p.categories.contains(&c))
        .collect()
}

use Category::*;
use ColorFilterPreset as F;
use R::*;

const fn p(
    number: &'static str,
    name: &'static str,
    categories: &'static [Category],
    recipe: &'static [R],
) -> BuiltinPreset {
    BuiltinPreset {
        number,
        name,
        categories,
        recipe,
    }
}

pub const BUILTIN: &[BuiltinPreset] = &[
    p("000", "Neutral", &[], &[]),
    p(
        "001",
        "High Contrast Smooth",
        &[Classic, Modern],
        &[Ct(40.), Sc(20.), St(-10.)],
    ),
    p(
        "002",
        "High Contrast Harsh",
        &[Classic, Street],
        &[Ct(60.), St(40.), Aw(30.), Ab(30.)],
    ),
    p(
        "003",
        "High Structure Smooth",
        &[Modern],
        &[St(50.), Fs(20.), Sc(10.)],
    ),
    p(
        "004",
        "High Structure Harsh",
        &[Modern],
        &[St(80.), Fs(50.), Ct(20.)],
    ),
    p("005", "Low Contrast", &[Classic], &[Ct(-30.), Stb(20.)]),
    p(
        "006",
        "Low Key 1",
        &[Modern],
        &[Br(-40.), Ab(40.), Vig("Lens Darken Soft")],
    ),
    p(
        "007",
        "Low Key 2",
        &[Modern],
        &[Br(-55.), Ct(30.), Ab(60.), Burn("Burn 1")],
    ),
    p(
        "008",
        "High Key 1",
        &[Portrait],
        &[Br(40.), Aw(30.), Sh(20.), St(-20.)],
    ),
    p(
        "009",
        "High Key 2",
        &[Modern],
        &[Br(55.), Aw(50.), Ct(-10.)],
    ),
    p(
        "010",
        "Full Dynamic Smooth",
        &[Landscape, Modern],
        &[Db(30.), St(30.), Cv(30.)],
    ),
    p(
        "011",
        "Full Dynamic Harsh",
        &[Modern],
        &[Db(50.), St(70.), Fs(30.), Cv(50.)],
    ),
    p(
        "012",
        "Full Spectrum",
        &[Classic],
        &[Film("pan100"), Ct(10.)],
    ),
    p(
        "013",
        "Push Process (N+1)",
        &[Classic, Street],
        &[Film("pan1600"), Ct(30.), Fg("Push 1600", 100.)],
    ),
    p(
        "014",
        "Push Process (N+2)",
        &[Vintage],
        &[Film("pan3200"), Ct(50.), Ab(30.), Fg("Push 3200", 120.)],
    ),
    p(
        "015",
        "Pull Process (N-1)",
        &[Vintage],
        &[Ct(-25.), Stb(15.), Fg("Classic 125", 60.)],
    ),
    p(
        "016",
        "Pull Process (N-2)",
        &[Vintage],
        &[Ct(-45.), Stb(25.), Sh(20.)],
    ),
    p(
        "017",
        "Fine Art Process",
        &[Classic],
        &[
            Film("pan100"),
            Tone("Platinum", 40.),
            Vig("Lens Darken Soft"),
        ],
    ),
    p(
        "018",
        "Antique Plate 1",
        &[Vintage, Tinted],
        &[
            Film("ortho"),
            Tone("Antique", 60.),
            Vig("Lens Darken Strong"),
            Bd(3, 30.),
        ],
    ),
    p(
        "019",
        "Antique Plate 2",
        &[Vintage],
        &[Film("ortho"), Ct(30.), Tone("Sepia 2", 50.), Burn("Burn 3")],
    ),
    p(
        "020",
        "Wet Rocks",
        &[Landscape],
        &[St(60.), Ab(30.), Cf(F::Red, 60.)],
    ),
    p(
        "021",
        "Dark Sky",
        &[Landscape, Classic],
        &[Cf(F::Red, 100.), Ct(20.)],
    ),
    p(
        "022",
        "Blue Sky Drama",
        &[Landscape, Modern],
        &[Cf(F::Orange, 100.), St(40.), Cv(30.)],
    ),
    p(
        "023",
        "Green Foliage",
        &[Landscape],
        &[Cf(F::Green, 80.), St(30.)],
    ),
    p("024", "Underexpose EV-1", &[Classic], &[Br(-35.)]),
    p("025", "Overexpose EV+1", &[Classic], &[Br(35.)]),
    p(
        "026",
        "Soft Portrait",
        &[Portrait],
        &[St(-30.), Sc(20.), Cf(F::Orange, 40.)],
    ),
    p(
        "027",
        "Glowing Skin",
        &[Portrait, Modern],
        &[Sc(30.), Aw(20.), Cf(F::Red, 40.), St(-20.)],
    ),
    p(
        "028",
        "Male Portrait",
        &[Portrait],
        &[St(50.), Ct(25.), Cf(F::Yellow, 40.)],
    ),
    p(
        "029",
        "Female Portrait",
        &[Portrait],
        &[St(-20.), Br(15.), Cf(F::Orange, 60.)],
    ),
    p(
        "030",
        "Child Portrait",
        &[Portrait],
        &[Br(10.), Sc(15.), St(-15.)],
    ),
    p(
        "031",
        "Portrait Low Key",
        &[Portrait],
        &[Br(-30.), Ab(40.), Vig("Spotlight")],
    ),
    p(
        "032",
        "Portrait High Key",
        &[Portrait],
        &[Br(45.), Aw(40.), St(-25.)],
    ),
    p(
        "033",
        "Film Noir 1",
        &[Street, Vintage],
        &[
            Ct(50.),
            Ab(50.),
            Vig("Lens Darken Strong"),
            Fg("Push 800", 80.),
        ],
    ),
    p(
        "034",
        "Film Noir 2",
        &[Street, Vintage],
        &[Ct(70.), Ab(60.), Burn("Burn 3"), Fg("Push 1600", 100.)],
    ),
    p(
        "035",
        "Film Noir 3",
        &[Vintage],
        &[Ct(40.), Tone("Blue Steel", 30.), Vig("Spotlight")],
    ),
    p(
        "036",
        "Holga",
        &[Vintage],
        &[
            Ct(40.),
            Vig("Lens Darken Strong"),
            Fg("Classic 400", 120.),
            Bd(7, 40.),
        ],
    ),
    p(
        "037",
        "Pinhole",
        &[Vintage],
        &[
            Sc(30.),
            St(-30.),
            Vig("Lens Darken Strong"),
            Fg("Classic 400", 100.),
        ],
    ),
    p(
        "038",
        "Wet Plate",
        &[Vintage, Tinted],
        &[
            Film("ortho"),
            Tone("Antique", 40.),
            Bd(11, 50.),
            Burn("Burn 2"),
        ],
    ),
    p(
        "039",
        "Daguerreotype",
        &[Vintage, Tinted],
        &[
            Tone("Gold", 50.),
            Ct(-10.),
            Vig("Lens Darken Soft"),
            Bd(4, 30.),
        ],
    ),
    p("040", "Cyanotype", &[Tinted], &[Tone("Cyanotype", 90.)]),
    p("041", "Sepia Classic", &[Tinted], &[Tone("Sepia 1", 60.)]),
    p(
        "042",
        "Selenium",
        &[Tinted],
        &[Tone("Selenium 1", 50.), Ct(15.)],
    ),
    p("043", "Coffee", &[Tinted], &[Tone("Coffee", 70.)]),
    p(
        "044",
        "Copper Plate",
        &[Tinted],
        &[Tone("Copper", 70.), Ct(20.)],
    ),
    p(
        "045",
        "Split Tone Cool/Warm",
        &[Tinted, Modern],
        &[Tone("Split Cool/Warm", 60.)],
    ),
    p(
        "046",
        "Platinum Print",
        &[Tinted, Classic],
        &[Tone("Platinum", 60.), Sc(20.)],
    ),
    p(
        "047",
        "Infrared Glow",
        &[Modern],
        &[Film("infrared"), Sc(30.), Aw(30.)],
    ),
    p(
        "048",
        "Cinematic Matte",
        &[Trending, Modern],
        &[Film("cinema"), Stb(25.), Ct(20.)],
    ),
    p(
        "049",
        "Clean Minimal",
        &[Trending, Modern],
        &[Br(20.), Aw(30.), St(-10.)],
    ),
    p(
        "050",
        "Deep Shadows",
        &[Trending],
        &[Ab(60.), Br(-15.), St(30.)],
    ),
    p(
        "051",
        "Analog Fade",
        &[Trending],
        &[Stb(30.), Fg("Classic 400", 80.), Tone("Warm Paper", 20.)],
    ),
    p(
        "052",
        "Punchy Mono",
        &[Trending, Modern],
        &[Ct(45.), St(50.), Aw(20.), Ab(20.)],
    ),
    p(
        "053",
        "Soft Glow",
        &[Trending, Modern],
        &[Sc(35.), Aw(25.), St(-25.)],
    ),
    p(
        "054",
        "Classic Portrait 1",
        &[Classic, Portrait],
        &[Film("pan125"), Cf(F::Orange, 50.), Sc(15.)],
    ),
    p(
        "055",
        "Classic Portrait 2",
        &[Classic, Portrait],
        &[Film("pan400"), Cf(F::Red, 40.), Vig("Lens Darken Soft")],
    ),
    p(
        "056",
        "Classic Portrait 3",
        &[Classic, Portrait],
        &[Film("tgrain400"), St(-10.), Br(10.)],
    ),
    p(
        "057",
        "Classic Portrait 4",
        &[Classic, Vintage],
        &[Film("pan125"), Tone("Platinum", 30.)],
    ),
    p(
        "058",
        "Classic Portrait 5",
        &[Classic, Vintage],
        &[Film("pan400"), Burn("Burn 1"), Fg("Classic 400", 80.)],
    ),
    p(
        "059",
        "Street 1",
        &[Street, Classic],
        &[Film("pan400"), Ct(30.), Fg("Classic 400", 100.)],
    ),
    p(
        "060",
        "Street 2",
        &[Street, Vintage],
        &[Film("pan1600"), Ct(45.), Ab(30.)],
    ),
    p(
        "061",
        "Street 3",
        &[Street, Vintage],
        &[Film("tgrain400"), St(40.), Vig("Lens Darken Soft")],
    ),
    p(
        "062",
        "Street 4",
        &[Vintage],
        &[Film("pan3200"), Ct(60.), Burn("Burn 4")],
    ),
    p(
        "063",
        "Street 5",
        &[Vintage],
        &[Film("cinema"), Ct(25.), Fg("Cinema 250", 100.)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_recipe_resolves_and_round_trips() {
        for p in BUILTIN {
            let s = p.settings();
            let j = serde_json::to_string(&s).unwrap();
            assert_eq!(
                serde_json::from_str::<Settings>(&j).unwrap(),
                s,
                "{}",
                p.number
            );
        }
        assert_eq!(BUILTIN.len(), 64);
    }

    #[test]
    fn category_counts_match_the_manual() {
        let expected = [
            (Classic, 16),
            (Landscape, 5),
            (Modern, 16),
            (Portrait, 11),
            (Street, 7),
            (Tinted, 10),
            (Trending, 6),
            (Vintage, 18),
        ];
        for (c, n) in expected {
            assert_eq!(in_category(c).len(), n, "{c:?}");
        }
        assert_eq!(Category::ALL.len(), expected.len());
        // Unique numbers 000..063.
        for (i, p) in BUILTIN.iter().enumerate() {
            assert_eq!(p.number, format!("{i:03}"));
            assert!(
                i == 0 || !p.categories.is_empty(),
                "{} has no category",
                p.number
            );
        }
    }

    #[test]
    fn neutral_preset_is_default() {
        assert_eq!(find("000").unwrap().settings(), Settings::default());
    }

    #[test]
    fn lookup_and_recipe_values() {
        let p = find("021 dark sky").unwrap();
        assert_eq!(p.number, "021");
        let s = p.settings();
        assert!(s.color_filter_active());
        assert_eq!(s.color_filter.hue, 0.0);
        assert_eq!(s.color_filter.strength, 100.0);
        assert!(s.basic_active());
        assert_eq!(s.basic.contrast, 20.0);
        assert_eq!(find("Cyanotype").unwrap().settings().toning.strength, 90.0);
        let s = find("018").unwrap().settings();
        assert_eq!(s.film.film_id, "ortho");
        assert_eq!(s.borders.border_id, "type_3");
        assert!(s.vignette.present && s.toning.present && s.borders.present);
        assert!(find("999").is_none());
    }
}
