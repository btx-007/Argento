//! Settings: every parameter's range and default lives here and nowhere else (BUILD_PLAN §4).
//! The GUI reads its slider ranges from the `*_RANGE` constants.
//!
//! `Settings` is serialised to JSON for presets, history and the "edit later" data. Every struct has
//! `#[serde(default)]`, so missing keys take their defaults and old files keep loading; unknown keys are
//! ignored.
//!
//! Each filter section has `enabled` (header switch) and `present` (section shown; "X" closes it).
//! A section is rendered only when both are true ([`Settings::active`] helpers). Film Types is always present.
//!
//! `Settings::default()` = preset **000 Neutral**. The pilot's start look is [`Settings::pilot`].

use crate::presets::films::{film_by_id, Film};
use alloc::string::{String, ToString};
use serde::{Deserialize, Serialize};

pub use azo_core::settings::*;

/// Film sensitivity sliders (red … violet), %.
pub const SENSITIVITY_RANGE: Range = Range::new(-100.0, 100.0, 0.0);
/// Colour filter hue, degrees.
pub const COLOR_FILTER_HUE_RANGE: Range = Range::new(0.0, 360.0, 0.0);
/// Colour filter strength, % (a named preset sets 100).
pub const COLOR_FILTER_STRENGTH_RANGE: Range = Range::new(0.0, 200.0, 0.0);
/// Overall strength of Dodge & Burn and of Light Shaping, %: fades between the tones without the filter (0)
/// and its full result (100). The default keeps photos and presets saved before the slider unchanged.
pub const OVERALL_STRENGTH_RANGE: Range = Range::new(0.0, 100.0, 100.0);

// ---------------------------------------------------------------- Film Types

/// The six film-sensitivity sliders (BUILD_PLAN §6.1 step 3), in %.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Sensitivity {
    pub red: f32,
    pub yellow: f32,
    pub green: f32,
    pub cyan: f32,
    pub blue: f32,
    pub violet: f32,
}

impl Sensitivity {
    /// In hue order red, yellow, green, cyan, blue, violet.
    pub fn to_array(self) -> [f32; 6] {
        [
            self.red,
            self.yellow,
            self.green,
            self.cyan,
            self.blue,
            self.violet,
        ]
    }
    pub fn from_array(a: [f32; 6]) -> Self {
        Self {
            red: a[0],
            yellow: a[1],
            green: a[2],
            cyan: a[3],
            blue: a[4],
            violet: a[5],
        }
    }
    pub fn is_zero(&self) -> bool {
        self.to_array().iter().all(|&v| v == 0.0)
    }
}

/// Film Types section (always present; BUILD_PLAN §6.2). Selecting a film writes its values into
/// the sensitivity sliders, the RGB curve and the original-grain sliders; the user can edit them after.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilmTypes {
    pub enabled: bool,
    pub film_id: String,
    pub sensitivity: Sensitivity,
    pub levels: Levels,
    pub curves: Curves,
    pub grain_per_pixel: f32,
    pub hardness: f32,
}

impl Default for FilmTypes {
    fn default() -> Self {
        Self {
            enabled: true,
            film_id: "neutral".to_string(),
            sensitivity: Sensitivity::default(),
            levels: Levels::default(),
            curves: Curves::default(),
            grain_per_pixel: GRAIN_PER_PIXEL_RANGE.default,
            hardness: GRAIN_HARDNESS_RANGE.default,
        }
    }
}

impl FilmTypes {
    /// Selects a film: writes its sensitivity, RGB curve and grain values (levels are kept).
    pub fn select(&mut self, film: &Film) {
        self.film_id = film.id.to_string();
        self.sensitivity = Sensitivity::from_array(film.sensitivity);
        self.curves.rgb = film.curve.to_vec();
        self.grain_per_pixel = film.grain_per_pixel;
        self.hardness = film.hardness;
    }

    /// Selects a film by id. Returns false (and changes nothing) for an unknown id.
    pub fn select_id(&mut self, id: &str) -> bool {
        match film_by_id(id) {
            Some(f) => {
                self.select(f);
                true
            }
            None => false,
        }
    }
}

// ---------------------------------------------------------------- Color Filter

/// Colour filter presets (BUILD_PLAN §6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColorFilterPreset {
    #[default]
    Neutral,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
}

impl ColorFilterPreset {
    pub const ALL: [ColorFilterPreset; 6] = [
        Self::Neutral,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
    ];

    /// Filter hue in degrees. Neutral has no fixed hue (keeps the current one).
    pub fn hue(self) -> Option<f32> {
        match self {
            Self::Neutral => None,
            Self::Red => Some(0.0),
            Self::Orange => Some(30.0),
            Self::Yellow => Some(60.0),
            Self::Green => Some(120.0),
            Self::Blue => Some(225.0),
        }
    }

    /// Strength (%) the preset sets when chosen.
    pub fn strength(self) -> f32 {
        match self {
            Self::Neutral => 0.0,
            _ => 100.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Neutral => "Neutral",
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
        }
    }

    /// Case-insensitive lookup by name.
    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(s))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorFilter {
    pub present: bool,
    pub enabled: bool,
    pub preset: ColorFilterPreset,
    /// Degrees, 0..360.
    pub hue: f32,
    /// Percent, 0..200.
    pub strength: f32,
}

impl Default for ColorFilter {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            preset: ColorFilterPreset::Neutral,
            hue: COLOR_FILTER_HUE_RANGE.default,
            strength: COLOR_FILTER_STRENGTH_RANGE.default,
        }
    }
}

impl ColorFilter {
    /// Chooses a preset: sets its hue (Neutral keeps the current hue) and strength. Flags are kept.
    pub fn set_preset(&mut self, preset: ColorFilterPreset) {
        self.preset = preset;
        if let Some(h) = preset.hue() {
            self.hue = h;
        }
        self.strength = preset.strength();
    }

    /// A present, enabled colour filter with `preset` at `strength` %.
    pub fn with(preset: ColorFilterPreset, strength: f32) -> Self {
        let mut cf = Self {
            present: true,
            ..Self::default()
        };
        cf.set_preset(preset);
        cf.strength = strength;
        cf
    }
}

// ---------------------------------------------------------------- Basic Adjustments

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BasicAdjustments {
    pub present: bool,
    pub enabled: bool,
    /// "Hide global adjustments" eye: render with global values 0 but keep local deltas.
    pub hide_global: bool,
    // Brightness group (TONE_RANGE)
    pub brightness: f32,
    pub highlights: f32,
    pub midtones: f32,
    pub shadows: f32,
    pub dynamic_brightness: f32,
    // Contrast group
    pub contrast: f32,
    pub soft_contrast: f32,
    /// AMPLIFY_RANGE
    pub amplify_whites: f32,
    /// AMPLIFY_RANGE
    pub amplify_blacks: f32,
    // Structure group (TONE_RANGE)
    pub structure: f32,
    pub structure_highlights: f32,
    pub structure_midtones: f32,
    pub structure_shadows: f32,
    pub fine_structure: f32,
    // Tonality protection (PROTECT_RANGE)
    pub protect_shadows: f32,
    pub protect_highlights: f32,
}

impl Default for BasicAdjustments {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            hide_global: false,
            brightness: TONE_RANGE.default,
            highlights: TONE_RANGE.default,
            midtones: TONE_RANGE.default,
            shadows: TONE_RANGE.default,
            dynamic_brightness: TONE_RANGE.default,
            contrast: TONE_RANGE.default,
            soft_contrast: TONE_RANGE.default,
            amplify_whites: AMPLIFY_RANGE.default,
            amplify_blacks: AMPLIFY_RANGE.default,
            structure: TONE_RANGE.default,
            structure_highlights: TONE_RANGE.default,
            structure_midtones: TONE_RANGE.default,
            structure_shadows: TONE_RANGE.default,
            fine_structure: TONE_RANGE.default,
            protect_shadows: PROTECT_RANGE.default,
            protect_highlights: PROTECT_RANGE.default,
        }
    }
}

// ---------------------------------------------------------------- Local adjustments (§7)

/// Local bipolar sliders (Br, Ct, Str, FSt, selective tones), %.
pub const LOCAL_TONE_RANGE: Range = TONE_RANGE;
/// Local amplify whites / blacks, %.
pub const LOCAL_AMPLIFY_RANGE: Range = AMPLIFY_RANGE;
/// Selective colorization (StC), %.
pub const COLORIZE_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// The sliders of one local adjustment, in % (BUILD_PLAN §7.5). Each maps 1:1 to the global slider of
/// the same name, except `colorize` (selective colorization, no global slider).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocalValues {
    pub brightness: f32,
    pub contrast: f32,
    pub structure: f32,
    pub amplify_whites: f32,
    pub amplify_blacks: f32,
    pub fine_structure: f32,
    pub colorize: f32,
    pub st_highlights: f32,
    pub st_midtones: f32,
    pub st_shadows: f32,
    pub st_blacks: f32,
}

/// Which local slider; the index into [`LocalValues::to_array`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalSlider {
    Brightness,
    Contrast,
    Structure,
    AmplifyWhites,
    AmplifyBlacks,
    FineStructure,
    Colorize,
    StHighlights,
    StMidtones,
    StShadows,
    StBlacks,
}

impl LocalSlider {
    pub const ALL: [LocalSlider; 11] = [
        LocalSlider::Brightness,
        LocalSlider::Contrast,
        LocalSlider::Structure,
        LocalSlider::AmplifyWhites,
        LocalSlider::AmplifyBlacks,
        LocalSlider::FineStructure,
        LocalSlider::Colorize,
        LocalSlider::StHighlights,
        LocalSlider::StMidtones,
        LocalSlider::StShadows,
        LocalSlider::StBlacks,
    ];

    /// Short label shown next to on-image sliders (BUILD_PLAN §7.5).
    pub fn short(self) -> &'static str {
        match self {
            LocalSlider::Brightness => "Br",
            LocalSlider::Contrast => "Ct",
            LocalSlider::Structure => "Str",
            LocalSlider::AmplifyWhites => "AW",
            LocalSlider::AmplifyBlacks => "AB",
            LocalSlider::FineStructure => "FSt",
            LocalSlider::Colorize => "StC",
            LocalSlider::StHighlights => "Hl",
            LocalSlider::StMidtones => "Md",
            LocalSlider::StShadows => "Sh",
            LocalSlider::StBlacks => "Bl",
        }
    }

    pub fn range(self) -> Range {
        match self {
            LocalSlider::AmplifyWhites | LocalSlider::AmplifyBlacks => LOCAL_AMPLIFY_RANGE,
            LocalSlider::Colorize => COLORIZE_RANGE,
            _ => LOCAL_TONE_RANGE,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

impl LocalValues {
    pub fn to_array(self) -> [f32; 11] {
        [
            self.brightness,
            self.contrast,
            self.structure,
            self.amplify_whites,
            self.amplify_blacks,
            self.fine_structure,
            self.colorize,
            self.st_highlights,
            self.st_midtones,
            self.st_shadows,
            self.st_blacks,
        ]
    }

    pub fn from_array(a: [f32; 11]) -> Self {
        Self {
            brightness: a[0],
            contrast: a[1],
            structure: a[2],
            amplify_whites: a[3],
            amplify_blacks: a[4],
            fine_structure: a[5],
            colorize: a[6],
            st_highlights: a[7],
            st_midtones: a[8],
            st_shadows: a[9],
            st_blacks: a[10],
        }
    }

    pub fn get(&self, k: LocalSlider) -> f32 {
        self.to_array()[k.index()]
    }

    pub fn set(&mut self, k: LocalSlider, v: f32) {
        let mut a = self.to_array();
        a[k.index()] = k.range().clamp(v);
        *self = Self::from_array(a);
    }

    pub fn is_zero(&self) -> bool {
        self.to_array().iter().all(|&v| v == 0.0)
    }
}

impl azo_core::settings::LocalValueSet for LocalValues {
    fn clamp_values(&mut self) {
        let mut a = self.to_array();
        for (v, k) in a.iter_mut().zip(LocalSlider::ALL) {
            *v = k.range().clamp(*v);
        }
        *self = Self::from_array(a);
    }
}

/// One local adjustment with Silverazo's tone sliders.
pub type LocalAdj = azo_core::settings::LocalAdj<LocalValues>;
/// The Local Adjustments section with Silverazo's tone sliders.
pub type LocalAdjustments = azo_core::settings::LocalAdjustments<LocalValues>;

// ---------------------------------------------------------------- all settings

// ---------------------------------------------------------------- Dodge & Burn

/// Dodge & Burn section (shared filter `azo_core::filters::dodge_burn`, also in Colorazo). Pipeline step
/// 4b, after Selective Tones. Global values only (no local-adjustment sliders yet).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DodgeBurn {
    pub present: bool,
    pub enabled: bool,
    /// Overall strength ([`OVERALL_STRENGTH_RANGE`]).
    pub strength: f32,
    pub burn: f32,
    pub dodge: f32,
    pub size: f32,
    pub threshold: f32,
}

impl Default for DodgeBurn {
    fn default() -> Self {
        let v = DodgeBurnValues::default();
        Self {
            present: false,
            enabled: true,
            strength: OVERALL_STRENGTH_RANGE.default,
            burn: v.burn,
            dodge: v.dodge,
            size: v.size,
            threshold: v.threshold,
        }
    }
}

impl DodgeBurn {
    /// The shared filter's values.
    pub fn values(&self) -> DodgeBurnValues {
        DodgeBurnValues {
            burn: self.burn,
            dodge: self.dodge,
            size: self.size,
            threshold: self.threshold,
        }
    }
}

// ---------------------------------------------------------------- Light Shaping

/// Light Shaping section (shared filter `azo_core::filters::light_shaping`, also in Colorazo): dodging and
/// burning of broad areas. Pipeline step 4c, after Dodge & Burn. Global values only.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightShaping {
    pub present: bool,
    pub enabled: bool,
    /// Overall strength ([`OVERALL_STRENGTH_RANGE`]).
    pub strength: f32,
    pub brighten: f32,
    pub darken: f32,
    pub size: f32,
    pub follow_edges: f32,
    pub protect_highlights: f32,
}

impl Default for LightShaping {
    fn default() -> Self {
        let v = LightShapingValues::default();
        Self {
            present: false,
            enabled: true,
            strength: OVERALL_STRENGTH_RANGE.default,
            brighten: v.brighten,
            darken: v.darken,
            size: v.size,
            follow_edges: v.follow_edges,
            protect_highlights: v.protect_highlights,
        }
    }
}

impl LightShaping {
    /// The shared filter's values.
    pub fn values(&self) -> LightShapingValues {
        LightShapingValues {
            brighten: self.brighten,
            darken: self.darken,
            size: self.size,
            follow_edges: self.follow_edges,
            protect_highlights: self.protect_highlights,
        }
    }
}

/// What the compare view shows as "before".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ReferenceImage {
    #[default]
    Original,
    NeutralBw,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub film: FilmTypes,
    pub film_grain: FilmGrain,
    pub color_filter: ColorFilter,
    pub basic: BasicAdjustments,
    pub selective_tones: SelectiveTones,
    pub dodge_burn: DodgeBurn,
    pub light_shaping: LightShaping,
    pub haze: Haze,
    pub toning: Toning,
    pub vignette: Vignette,
    pub burn_edges: BurnEdges,
    pub borders: Borders,
    pub reference_image: ReferenceImage,
    pub local: LocalAdjustments,
}

/// The part of [`Settings`] that the B&W conversion (pipeline step 2) depends on. The GUI caches the
/// converted image and only redoes the conversion when this changes (§6.13).
#[derive(Clone, Debug, PartialEq)]
pub struct ConversionKey {
    pub color_filter: Option<(f32, f32)>,
    pub sensitivity: Option<Sensitivity>,
    /// Haze-removal intensity (0 = off).
    pub haze: f32,
}

impl Settings {
    /// Preset 000 Neutral: every effect off, plain luminance conversion. Same as `default()`.
    pub fn neutral() -> Self {
        Self::default()
    }

    /// The pilot's start look (PILOT.md §1): Red filter 100 %, contrast +40.
    pub fn pilot() -> Self {
        Self {
            color_filter: ColorFilter::with(ColorFilterPreset::Red, 100.0),
            basic: BasicAdjustments {
                present: true,
                contrast: 40.0,
                ..BasicAdjustments::default()
            },
            ..Self::default()
        }
    }

    /// Colour filter active (present and enabled).
    pub fn color_filter_active(&self) -> bool {
        self.color_filter.present && self.color_filter.enabled
    }

    /// Basic Adjustments active.
    pub fn basic_active(&self) -> bool {
        self.basic.present && self.basic.enabled
    }

    /// Selective Tones active.
    pub fn selective_tones_active(&self) -> bool {
        self.selective_tones.present && self.selective_tones.enabled
    }

    /// Dodge & Burn active (present, enabled and with some strength).
    pub fn dodge_burn_active(&self) -> bool {
        let d = &self.dodge_burn;
        d.present && d.enabled && d.strength > 0.0 && (d.burn > 0.0 || d.dodge > 0.0)
    }

    /// Light Shaping active (present, enabled and with some strength).
    pub fn light_shaping_active(&self) -> bool {
        let l = &self.light_shaping;
        l.present && l.enabled && l.strength > 0.0 && (l.brighten > 0.0 || l.darken > 0.0)
    }

    /// Haze removal active.
    pub fn haze_active(&self) -> bool {
        self.haze.present && self.haze.enabled
    }

    /// Film Grain (profile) active.
    pub fn film_grain_active(&self) -> bool {
        self.film_grain.present
            && self.film_grain.enabled
            && self.film_grain.profile_id != OFF
            && self.film_grain.intensity > 0.0
    }

    /// Original grain (Film Types section) active: grain per pixel below 500.
    pub fn original_grain_active(&self) -> bool {
        self.film.enabled && self.film.grain_per_pixel < 500.0
    }

    /// Toning colours the image (not just present: also non-neutral).
    pub fn toning_active(&self) -> bool {
        let t = &self.toning;
        t.present
            && t.enabled
            && t.strength > 0.0
            && (t.silver_toning > 0.0 || t.paper_toning > 0.0)
    }

    /// Vignette active with a non-zero amount.
    pub fn vignette_active(&self) -> bool {
        self.vignette.present && self.vignette.enabled && self.vignette.amount != 0.0
    }

    /// Burn Edges active with at least one edge.
    pub fn burn_edges_active(&self) -> bool {
        self.burn_edges.present
            && self.burn_edges.enabled
            && self.burn_edges.edges.iter().any(|e| e.strength > 0.0)
    }

    /// Image border active (a border type chosen).
    pub fn borders_active(&self) -> bool {
        self.borders.present && self.borders.enabled && self.borders.border_id != OFF
    }

    /// The local adjustments that take part in rendering (section active, row enabled).
    pub fn active_locals(&self) -> impl Iterator<Item = &LocalAdj> {
        let on = self.local.present && self.local.enabled;
        self.local.list.iter().filter(move |a| on && a.enabled)
    }

    /// True when an active local adjustment has a non-zero value for slider `k`.
    pub fn local_uses(&self, k: LocalSlider) -> bool {
        self.active_locals().any(|a| a.values.get(k) != 0.0)
    }

    /// See [`ConversionKey`].
    pub fn conversion_key(&self) -> ConversionKey {
        ConversionKey {
            color_filter: self
                .color_filter_active()
                .then_some((self.color_filter.hue, self.color_filter.strength)),
            sensitivity: self.film.enabled.then_some(self.film.sensitivity),
            haze: if self.haze_active() {
                self.haze.intensity
            } else {
                0.0
            },
        }
    }

    /// Clamps every value into its range (NaN → default) and repairs curves.
    pub fn clamp(&mut self) {
        let f = &mut self.film;
        let mut sens = f.sensitivity.to_array();
        for v in &mut sens {
            *v = SENSITIVITY_RANGE.clamp(*v);
        }
        f.sensitivity = Sensitivity::from_array(sens);
        f.levels.shadows = LEVELS_SHADOWS_RANGE.clamp(f.levels.shadows);
        f.levels.midtones = LEVELS_MIDTONES_RANGE.clamp(f.levels.midtones);
        f.levels.highlights = LEVELS_HIGHLIGHTS_RANGE.clamp(f.levels.highlights);
        for c in [
            &mut f.curves.rgb,
            &mut f.curves.red,
            &mut f.curves.green,
            &mut f.curves.blue,
        ] {
            repair_curve(c);
        }
        f.grain_per_pixel = GRAIN_PER_PIXEL_RANGE.clamp(f.grain_per_pixel);
        f.hardness = GRAIN_HARDNESS_RANGE.clamp(f.hardness);

        let g = &mut self.film_grain;
        g.intensity = FILM_GRAIN_INTENSITY_RANGE.clamp(g.intensity);
        g.size = FILM_GRAIN_SIZE_RANGE.clamp(g.size);

        let cf = &mut self.color_filter;
        cf.hue = COLOR_FILTER_HUE_RANGE.clamp(cf.hue);
        cf.strength = COLOR_FILTER_STRENGTH_RANGE.clamp(cf.strength);

        let b = &mut self.basic;
        for v in [
            &mut b.brightness,
            &mut b.highlights,
            &mut b.midtones,
            &mut b.shadows,
            &mut b.dynamic_brightness,
            &mut b.contrast,
            &mut b.soft_contrast,
            &mut b.structure,
            &mut b.structure_highlights,
            &mut b.structure_midtones,
            &mut b.structure_shadows,
            &mut b.fine_structure,
        ] {
            *v = TONE_RANGE.clamp(*v);
        }
        b.amplify_whites = AMPLIFY_RANGE.clamp(b.amplify_whites);
        b.amplify_blacks = AMPLIFY_RANGE.clamp(b.amplify_blacks);
        b.protect_shadows = PROTECT_RANGE.clamp(b.protect_shadows);
        b.protect_highlights = PROTECT_RANGE.clamp(b.protect_highlights);

        let st = &mut self.selective_tones;
        for v in [
            &mut st.highlights,
            &mut st.midtones,
            &mut st.shadows,
            &mut st.blacks,
        ] {
            *v = TONE_RANGE.clamp(*v);
        }

        let db = &mut self.dodge_burn;
        db.strength = OVERALL_STRENGTH_RANGE.clamp(db.strength);
        db.burn = DODGE_BURN_STRENGTH_RANGE.clamp(db.burn);
        db.dodge = DODGE_BURN_STRENGTH_RANGE.clamp(db.dodge);
        db.size = DODGE_BURN_SIZE_RANGE.clamp(db.size);
        db.threshold = DODGE_BURN_THRESHOLD_RANGE.clamp(db.threshold);

        let ls = &mut self.light_shaping;
        ls.strength = OVERALL_STRENGTH_RANGE.clamp(ls.strength);
        ls.brighten = LIGHT_SHAPING_STRENGTH_RANGE.clamp(ls.brighten);
        ls.darken = LIGHT_SHAPING_STRENGTH_RANGE.clamp(ls.darken);
        ls.size = LIGHT_SHAPING_SIZE_RANGE.clamp(ls.size);
        ls.follow_edges = LIGHT_SHAPING_EDGES_RANGE.clamp(ls.follow_edges);
        ls.protect_highlights = LIGHT_SHAPING_PROTECT_RANGE.clamp(ls.protect_highlights);

        self.haze.intensity = HAZE_RANGE.clamp(self.haze.intensity);

        let t = &mut self.toning;
        t.strength = TONING_STRENGTH_RANGE.clamp(t.strength);
        t.silver_hue = SILVER_HUE_RANGE.clamp(t.silver_hue);
        t.paper_hue = PAPER_HUE_RANGE.clamp(t.paper_hue);
        t.silver_toning = TONING_AMOUNT_RANGE.clamp(t.silver_toning);
        t.paper_toning = TONING_AMOUNT_RANGE.clamp(t.paper_toning);
        t.balance = TONING_BALANCE_RANGE.clamp(t.balance);

        let v = &mut self.vignette;
        v.amount = VIGNETTE_AMOUNT_RANGE.clamp(v.amount);
        v.shape = VIGNETTE_SHAPE_RANGE.clamp(v.shape);
        v.size = VIGNETTE_SIZE_RANGE.clamp(v.size);
        for c in &mut v.center {
            *c = VIGNETTE_CENTER_RANGE.clamp(*c);
        }

        for e in &mut self.burn_edges.edges {
            e.strength = BURN_STRENGTH_RANGE.clamp(e.strength);
            e.size = BURN_SIZE_RANGE.clamp(e.size);
            e.transition = BURN_TRANSITION_RANGE.clamp(e.transition);
        }

        let bd = &mut self.borders;
        bd.size = BORDER_SIZE_RANGE.clamp(bd.size);
        bd.spread = BORDER_SPREAD_RANGE.clamp(bd.spread);
        bd.style = BORDER_STYLE_RANGE.clamp(bd.style);

        for a in &mut self.local.list {
            a.clamp();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_neutral() {
        let s = Settings::default();
        assert_eq!(s.film.film_id, "neutral");
        assert!(s.film.sensitivity.is_zero());
        assert!(curve_is_identity(&s.film.curves.rgb));
        assert!(!s.color_filter.present);
        assert!(!s.basic.present);
        assert_eq!(s.basic.contrast, 0.0);
    }

    #[test]
    fn pilot_look() {
        let s = Settings::pilot();
        assert!(s.color_filter_active());
        assert_eq!(s.color_filter.preset, ColorFilterPreset::Red);
        assert_eq!(s.color_filter.strength, 100.0);
        assert_eq!(s.basic.contrast, 40.0);
    }

    #[test]
    fn json_round_trip_and_missing_keys() {
        let mut s = Settings::pilot();
        s.film.select_id("pan400");
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&j).unwrap(), s);
        let partial: Settings =
            serde_json::from_str(r#"{"basic":{"brightness":12},"unknown":1}"#).unwrap();
        assert_eq!(partial.basic.brightness, 12.0);
        assert_eq!(partial.basic.contrast, 0.0);
        assert_eq!(partial.film, FilmTypes::default());
    }

    #[test]
    fn clamp_limits_values_and_repairs_curves() {
        let mut s = Settings::default();
        s.basic.contrast = 500.0;
        s.color_filter.strength = f32::NAN;
        s.film.sensitivity.red = -300.0;
        s.film.curves.rgb = vec![[0.5, 2.0]];
        s.film.curves.red = vec![[1.0, 1.0], [0.0, -1.0], [1.0, 0.5]];
        s.clamp();
        assert_eq!(s.basic.contrast, 100.0);
        assert_eq!(s.color_filter.strength, 0.0);
        assert_eq!(s.film.sensitivity.red, -100.0);
        assert!(curve_is_identity(&s.film.curves.rgb));
        assert_eq!(s.film.curves.red, vec![[0.0, 0.0], [1.0, 1.0]]);
    }

    #[test]
    fn selecting_a_film_writes_its_values() {
        let mut f = FilmTypes::default();
        assert!(f.select_id("ortho"));
        assert_eq!(f.sensitivity.red, -60.0);
        assert_eq!(f.grain_per_pixel, 350.0);
        assert!(!curve_is_identity(&f.curves.rgb));
        assert!(!f.select_id("does-not-exist"));
        assert_eq!(f.film_id, "ortho");
    }
}
