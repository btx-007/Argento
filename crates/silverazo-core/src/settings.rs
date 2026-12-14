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
use alloc::vec;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Range and default of one slider, in the units the user sees (% or degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

impl Range {
    pub const fn new(min: f32, max: f32, default: f32) -> Self {
        Self { min, max, default }
    }
    /// Clamps into the range; NaN becomes the default.
    pub fn clamp(&self, v: f32) -> f32 {
        if v.is_nan() {
            self.default
        } else {
            v.clamp(self.min, self.max)
        }
    }
}

// ---------------------------------------------------------------- ranges (BUILD_PLAN §4 table)

/// Film sensitivity sliders (red … violet), %.
pub const SENSITIVITY_RANGE: Range = Range::new(-100.0, 100.0, 0.0);
/// Levels: black point.
pub const LEVELS_SHADOWS_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Levels: midtone (50 = gamma 1).
pub const LEVELS_MIDTONES_RANGE: Range = Range::new(0.0, 100.0, 50.0);
/// Levels: white point.
pub const LEVELS_HIGHLIGHTS_RANGE: Range = Range::new(0.0, 100.0, 100.0);
/// Original grain: grains per pixel (500 = no grain).
pub const GRAIN_PER_PIXEL_RANGE: Range = Range::new(0.0, 500.0, 500.0);
/// Original grain: hardness.
pub const GRAIN_HARDNESS_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Film grain (profile) intensity, %.
pub const FILM_GRAIN_INTENSITY_RANGE: Range = Range::new(0.0, 200.0, 100.0);
/// Film grain size multiplier.
pub const FILM_GRAIN_SIZE_RANGE: Range = Range::new(0.25, 4.0, 1.0);
/// Colour filter hue, degrees.
pub const COLOR_FILTER_HUE_RANGE: Range = Range::new(0.0, 360.0, 0.0);
/// Colour filter strength, % (a named preset sets 100).
pub const COLOR_FILTER_STRENGTH_RANGE: Range = Range::new(0.0, 200.0, 0.0);
/// Bipolar tone sliders (brightness, highlights, midtones, shadows, dynamic brightness, contrast,
/// soft contrast, structure ×4, fine structure, selective tones), %.
pub const TONE_RANGE: Range = Range::new(-100.0, 100.0, 0.0);
/// Brightness, % (same as [`TONE_RANGE`]; named for the GUI).
pub const BRIGHTNESS_RANGE: Range = TONE_RANGE;
/// Contrast, % (same as [`TONE_RANGE`]; named for the GUI).
pub const CONTRAST_RANGE: Range = TONE_RANGE;
/// Amplify whites / blacks, %.
pub const AMPLIFY_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Tonality protection shadows / highlights, %.
pub const PROTECT_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Haze removal intensity.
pub const HAZE_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Toning strength, %.
pub const TONING_STRENGTH_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Silver hue, degrees.
pub const SILVER_HUE_RANGE: Range = Range::new(0.0, 360.0, 30.0);
/// Paper hue, degrees.
pub const PAPER_HUE_RANGE: Range = Range::new(0.0, 360.0, 50.0);
/// Silver / paper toning amount, %.
pub const TONING_AMOUNT_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Toning balance, %.
pub const TONING_BALANCE_RANGE: Range = Range::new(-100.0, 100.0, 0.0);
/// Vignette amount (negative = darker).
pub const VIGNETTE_AMOUNT_RANGE: Range = Range::new(-100.0, 100.0, 0.0);
/// Vignette shape (0 circle … 100 rectangle).
pub const VIGNETTE_SHAPE_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Vignette size.
pub const VIGNETTE_SIZE_RANGE: Range = Range::new(0.0, 100.0, 50.0);
/// Vignette centre coordinate (fraction of width / height).
pub const VIGNETTE_CENTER_RANGE: Range = Range::new(0.0, 1.0, 0.5);
/// Burn edges: strength.
pub const BURN_STRENGTH_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Burn edges: size.
pub const BURN_SIZE_RANGE: Range = Range::new(0.0, 100.0, 25.0);
/// Burn edges: transition.
pub const BURN_TRANSITION_RANGE: Range = Range::new(0.0, 100.0, 50.0);
/// Image border: size.
pub const BORDER_SIZE_RANGE: Range = Range::new(0.0, 100.0, 20.0);
/// Image border: spread.
pub const BORDER_SPREAD_RANGE: Range = Range::new(0.0, 100.0, 25.0);
/// Image border: style (clean → rough).
pub const BORDER_STYLE_RANGE: Range = Range::new(0.0, 100.0, 50.0);

/// Id meaning "no preset / off" for vignette, burn edges, borders and film grain.
pub const OFF: &str = "off";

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

/// Levels (BUILD_PLAN §6.5), 0..100 each.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Levels {
    pub shadows: f32,
    pub midtones: f32,
    pub highlights: f32,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            shadows: LEVELS_SHADOWS_RANGE.default,
            midtones: LEVELS_MIDTONES_RANGE.default,
            highlights: LEVELS_HIGHLIGHTS_RANGE.default,
        }
    }
}

impl Levels {
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }
}

/// Which curve the curve widget edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CurveChannel {
    #[default]
    Rgb,
    Red,
    Green,
    Blue,
}

/// The 45° line.
pub fn identity_curve() -> Vec<[f32; 2]> {
    vec![[0.0, 0.0], [1.0, 1.0]]
}

/// True for a curve that maps every value to itself (only the two default end points).
pub fn curve_is_identity(c: &[[f32; 2]]) -> bool {
    c == [[0.0, 0.0], [1.0, 1.0]]
}

/// Curves: points `(x, y)` in 0..1. `rgb` acts on the gray `L` (§5 step 5); `red/green/blue` on the
/// final RGB (§5 step 11).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    pub channel: CurveChannel,
    pub rgb: Vec<[f32; 2]>,
    pub red: Vec<[f32; 2]>,
    pub green: Vec<[f32; 2]>,
    pub blue: Vec<[f32; 2]>,
}

impl Default for Curves {
    fn default() -> Self {
        Self {
            channel: CurveChannel::Rgb,
            rgb: identity_curve(),
            red: identity_curve(),
            green: identity_curve(),
            blue: identity_curve(),
        }
    }
}

impl Curves {
    /// True when any of the R, G, B curves was edited.
    pub fn has_channel_curves(&self) -> bool {
        !(curve_is_identity(&self.red)
            && curve_is_identity(&self.green)
            && curve_is_identity(&self.blue))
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

// ---------------------------------------------------------------- Film Grain (profiles)

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilmGrain {
    pub present: bool,
    pub enabled: bool,
    /// Profile id from `presets::FILM_GRAIN_PROFILES`, or [`OFF`].
    pub profile_id: String,
    pub intensity: f32,
    pub size: f32,
}

impl Default for FilmGrain {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            profile_id: OFF.to_string(),
            intensity: FILM_GRAIN_INTENSITY_RANGE.default,
            size: FILM_GRAIN_SIZE_RANGE.default,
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

// ---------------------------------------------------------------- Selective Tones

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectiveTones {
    pub present: bool,
    pub enabled: bool,
    pub hide_global: bool,
    pub highlights: f32,
    pub midtones: f32,
    pub shadows: f32,
    pub blacks: f32,
}

impl Default for SelectiveTones {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            hide_global: false,
            highlights: TONE_RANGE.default,
            midtones: TONE_RANGE.default,
            shadows: TONE_RANGE.default,
            blacks: TONE_RANGE.default,
        }
    }
}

// ---------------------------------------------------------------- Haze removal

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Haze {
    pub present: bool,
    pub enabled: bool,
    pub intensity: f32,
}

impl Default for Haze {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            intensity: HAZE_RANGE.default,
        }
    }
}

// ---------------------------------------------------------------- Toning

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Toning {
    pub present: bool,
    pub enabled: bool,
    /// Id from `presets::tonings`.
    pub toning_id: String,
    pub strength: f32,
    pub silver_hue: f32,
    pub silver_toning: f32,
    pub paper_hue: f32,
    pub paper_toning: f32,
    pub balance: f32,
}

impl Default for Toning {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            toning_id: "neutral".to_string(),
            strength: TONING_STRENGTH_RANGE.default,
            silver_hue: SILVER_HUE_RANGE.default,
            silver_toning: TONING_AMOUNT_RANGE.default,
            paper_hue: PAPER_HUE_RANGE.default,
            paper_toning: TONING_AMOUNT_RANGE.default,
            balance: TONING_BALANCE_RANGE.default,
        }
    }
}

// ---------------------------------------------------------------- Vignette

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vignette {
    pub present: bool,
    pub enabled: bool,
    pub vignette_id: String,
    pub amount: f32,
    pub shape: f32,
    pub size: f32,
    /// (x, y) as fractions of width / height.
    pub center: [f32; 2],
}

impl Default for Vignette {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            vignette_id: OFF.to_string(),
            amount: VIGNETTE_AMOUNT_RANGE.default,
            shape: VIGNETTE_SHAPE_RANGE.default,
            size: VIGNETTE_SIZE_RANGE.default,
            center: [VIGNETTE_CENTER_RANGE.default; 2],
        }
    }
}

// ---------------------------------------------------------------- Burn Edges

/// One edge of the burn-edges filter.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BurnEdge {
    pub strength: f32,
    pub size: f32,
    pub transition: f32,
}

impl Default for BurnEdge {
    fn default() -> Self {
        Self {
            strength: BURN_STRENGTH_RANGE.default,
            size: BURN_SIZE_RANGE.default,
            transition: BURN_TRANSITION_RANGE.default,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EdgeSide {
    #[default]
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BurnEdges {
    pub present: bool,
    pub enabled: bool,
    pub burn_id: String,
    /// Top, right, bottom, left.
    pub edges: [BurnEdge; 4],
    /// UI only: which edge the sliders edit.
    pub selected_edge: EdgeSide,
}

impl Default for BurnEdges {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            burn_id: OFF.to_string(),
            edges: [BurnEdge::default(); 4],
            selected_edge: EdgeSide::Top,
        }
    }
}

// ---------------------------------------------------------------- Image Borders

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Borders {
    pub present: bool,
    pub enabled: bool,
    /// [`OFF`] or `type_1` … `type_15`.
    pub border_id: String,
    pub size: f32,
    pub spread: f32,
    pub style: f32,
    /// "Vary Style" seed.
    pub seed: u32,
}

impl Default for Borders {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            border_id: OFF.to_string(),
            size: BORDER_SIZE_RANGE.default,
            spread: BORDER_SPREAD_RANGE.default,
            style: BORDER_STYLE_RANGE.default,
            seed: 0,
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
/// Control point size: radius in % of the short image side.
pub const POINT_SIZE_RANGE: Range = Range::new(1.0, 100.0, 15.0);
/// Ellipse axis scale of a control point (1 = circle).
pub const POINT_SCALE_RANGE: Range = Range::new(0.1, 10.0, 1.0);
/// Luminance / chrominance selectivity (Lm, Chr), %.
pub const SELECTIVITY_RANGE: Range = Range::new(0.0, 100.0, 50.0);
/// Diffusion of a control point (Df), %.
pub const DIFFUSION_RANGE: Range = Range::new(0.0, 100.0, 100.0);
/// Feather of a control polygon (Fe), %.
pub const FEATHER_RANGE: Range = Range::new(0.0, 100.0, 0.0);
/// Opacity of an adjustment, %.
pub const OPACITY_RANGE: Range = Range::new(0.0, 100.0, 100.0);
/// Positions (fractions of the image width / height). Lines may reach beyond the image.
pub const LOCAL_POS_RANGE: Range = Range::new(-2.0, 3.0, 0.5);
/// Luminosity-mask trapezoid corners (L, 0..1).
pub const LUM_TRAP_RANGE: Range = Range::new(0.0, 1.0, 0.5);
/// Colour-mask trapezoid corners (hue in degrees; may pass 0/360 to wrap).
pub const HUE_TRAP_RANGE: Range = Range::new(-180.0, 540.0, 0.0);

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

/// A grayscale mask imported from a file (§7.1 "Import Masks…"), stored downscaled in the settings.
/// Serialised as `{ "w", "h", "data": base64 }`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MaskImage {
    pub w: u32,
    pub h: u32,
    /// One byte per pixel, row by row. Shared, so History steps don't copy it.
    pub data: alloc::sync::Arc<Vec<u8>>,
}

/// Longest side an imported mask is stored at.
pub const IMPORTED_MASK_LONG_EDGE: u32 = 1024;
/// Longest side AI masks and depth maps are stored at (the models work at 1024 / 518 anyway).
pub const AI_MASK_LONG_EDGE: u32 = 1024;
/// Depth-mask trapezoid corners: nearness 0 (far) .. 1 (near).
pub const DEPTH_TRAP_RANGE: Range = Range::new(0.0, 1.0, 0.5);

/// One click of an AI selection: position (fractions of the image) and whether it adds the thing under
/// it (`true`) or removes it (`false`, Alt-click).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiPrompt {
    pub pos: [f32; 2],
    pub include: bool,
}

#[derive(Serialize, Deserialize)]
struct MaskImageRepr {
    w: u32,
    h: u32,
    data: String,
}

impl Serialize for MaskImage {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        MaskImageRepr {
            w: self.w,
            h: self.h,
            data: crate::local::b64::encode(&self.data),
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for MaskImage {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let r = MaskImageRepr::deserialize(d)?;
        let mut data = crate::local::b64::decode(&r.data).unwrap_or_default();
        // A damaged file gives an empty mask instead of a failed load.
        let (w, h) = if data.len() == r.w as usize * r.h as usize {
            (r.w, r.h)
        } else {
            data.clear();
            (0, 0)
        };
        Ok(MaskImage {
            w,
            h,
            data: alloc::sync::Arc::new(data),
        })
    }
}

/// The selection part of a local adjustment (BUILD_PLAN §7.2–7.4). Positions are fractions of the image
/// width / height (so they survive resizing and proxies).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum LocalShape {
    /// Control point: centre, radius (`size` % of the short side), ellipse scales and angle (degrees),
    /// diffusion (%).
    Point {
        center: [f32; 2],
        size: f32,
        scale: [f32; 2],
        angle: f32,
        diffusion: f32,
    },
    /// Control line: full effect behind the line through `center`, fading to 0 at the line through
    /// `handle` (both perpendicular to `handle − center`).
    Line { center: [f32; 2], handle: [f32; 2] },
    /// Control polygon (closed), feather (%).
    Polygon { points: Vec<[f32; 2]>, feather: f32 },
    /// Luminosity mask: trapezoid `[a, b, c, d]` on L (0..1). `chain` mirrors handle moves.
    Luminosity { trap: [f32; 4], chain: bool },
    /// Colour mask: trapezoid `[a, b, c, d]` on hue (degrees).
    Color { trap: [f32; 4], chain: bool },
    /// Mask imported from a grayscale file.
    Imported { name: String, mask: MaskImage },
    /// Object / Area Selection AI (Phase 11): the clicks, and the mask the app's AI module made from them.
    /// `made_from` is the list of clicks the stored mask belongs to; while it differs from `prompts` the app
    /// computes a new mask. The engine only reads `mask` (feathered like a polygon).
    Ai {
        area: bool,
        prompts: Vec<AiPrompt>,
        #[serde(default)]
        made_from: Vec<AiPrompt>,
        #[serde(default)]
        mask: MaskImage,
        feather: f32,
    },
    /// Depth Mask AI (Phase 11): trapezoid `[a, b, c, d]` on nearness (0 far .. 1 near) over the depth map
    /// the app's AI module made (empty until it is ready).
    Depth {
        trap: [f32; 4],
        chain: bool,
        #[serde(default)]
        depth: MaskImage,
    },
}

/// Which tool made an adjustment (for the add menu, icons and names).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalTool {
    Point,
    Line,
    Polygon,
    Luminosity,
    Color,
    Imported,
    ObjectAi,
    AreaAi,
    Depth,
}

impl LocalShape {
    pub fn tool(&self) -> LocalTool {
        match self {
            LocalShape::Point { .. } => LocalTool::Point,
            LocalShape::Line { .. } => LocalTool::Line,
            LocalShape::Polygon { .. } => LocalTool::Polygon,
            LocalShape::Luminosity { .. } => LocalTool::Luminosity,
            LocalShape::Color { .. } => LocalTool::Color,
            LocalShape::Imported { .. } => LocalTool::Imported,
            LocalShape::Ai { area: false, .. } => LocalTool::ObjectAi,
            LocalShape::Ai { area: true, .. } => LocalTool::AreaAi,
            LocalShape::Depth { .. } => LocalTool::Depth,
        }
    }

    /// A new AI selection from one click (no mask yet).
    pub fn ai(area: bool, at: [f32; 2], include: bool) -> Self {
        LocalShape::Ai {
            area,
            prompts: alloc::vec![AiPrompt { pos: at, include }],
            made_from: Vec::new(),
            mask: MaskImage::default(),
            feather: FEATHER_RANGE.default,
        }
    }

    /// A new depth mask selecting the near half of the picture (no depth map yet).
    pub fn depth() -> Self {
        LocalShape::Depth {
            trap: [0.45, 0.65, 1.0, 1.0],
            chain: false,
            depth: MaskImage::default(),
        }
    }

    /// Depth trapezoid centred on nearness `n` (0..1).
    pub fn depth_trap(n: f32) -> [f32; 4] {
        [n - 0.2, n - 0.1, n + 0.1, n + 0.2].map(|v| DEPTH_TRAP_RANGE.clamp(v))
    }

    /// A new control point at `c`.
    pub fn point(c: [f32; 2]) -> Self {
        LocalShape::Point {
            center: c,
            size: POINT_SIZE_RANGE.default,
            scale: [1.0, 1.0],
            angle: 0.0,
            diffusion: DIFFUSION_RANGE.default,
        }
    }

    /// A new control line at `c`, fading out towards the bottom of the image.
    pub fn line(c: [f32; 2]) -> Self {
        LocalShape::Line {
            center: c,
            handle: [c[0], c[1] + 0.25],
        }
    }

    /// Luminosity mask centred on `l` (0..1).
    pub fn luminosity(l: f32) -> Self {
        LocalShape::Luminosity {
            trap: [l - 0.2, l - 0.1, l + 0.1, l + 0.2].map(|v| v.clamp(0.0, 1.0)),
            chain: true,
        }
    }

    /// Colour mask centred on hue `h` (degrees).
    pub fn color(h: f32) -> Self {
        LocalShape::Color {
            trap: [h - 30.0, h - 10.0, h + 10.0, h + 30.0],
            chain: true,
        }
    }

    /// True when the colour similarity (Lm, Chr) and colour picker apply (points, lines, polygons).
    pub fn has_selectivity(&self) -> bool {
        matches!(
            self,
            LocalShape::Point { .. } | LocalShape::Line { .. } | LocalShape::Polygon { .. }
        )
    }

    /// The place the reference colour is measured when no picker position is set.
    pub fn anchor(&self) -> Option<[f32; 2]> {
        match self {
            LocalShape::Point { center, .. } | LocalShape::Line { center, .. } => Some(*center),
            LocalShape::Polygon { points, .. } if !points.is_empty() => {
                let n = points.len() as f32;
                let s = points
                    .iter()
                    .fold([0.0, 0.0], |a, p| [a[0] + p[0], a[1] + p[1]]);
                Some([s[0] / n, s[1] / n])
            }
            LocalShape::Ai { prompts, .. } => prompts.iter().find(|p| p.include).map(|p| p.pos),
            _ => None,
        }
    }
}

/// One local adjustment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalAdj {
    pub name: String,
    pub enabled: bool,
    pub shape: LocalShape,
    pub values: LocalValues,
    /// Luminance selectivity Lm, %.
    pub luminance: f32,
    /// Chrominance selectivity Chr, %.
    pub chroma: f32,
    pub opacity: f32,
    /// Colour picker position; `None` = the adjustment's own anchor.
    pub picker: Option<[f32; 2]>,
    pub invert: bool,
    /// Made with Alt (a "−" neutral adjustment that only protects).
    pub neutral: bool,
    /// Link group: linked adjustments share slider values (UI only).
    pub link: Option<u32>,
}

impl Default for LocalAdj {
    fn default() -> Self {
        Self::new(String::new(), LocalShape::point([0.5, 0.5]))
    }
}

impl LocalAdj {
    pub fn new(name: String, shape: LocalShape) -> Self {
        Self {
            name,
            enabled: true,
            shape,
            values: LocalValues::default(),
            luminance: SELECTIVITY_RANGE.default,
            chroma: SELECTIVITY_RANGE.default,
            opacity: OPACITY_RANGE.default,
            picker: None,
            invert: false,
            neutral: false,
            link: None,
        }
    }

    /// Where the reference colour is measured.
    pub fn pick_pos(&self) -> Option<[f32; 2]> {
        if !self.shape.has_selectivity() {
            return None;
        }
        self.picker.or_else(|| self.shape.anchor())
    }

    /// Resets selectivity, diffusion / feather and opacity (right-click "Reset").
    pub fn reset_selection(&mut self) {
        self.luminance = SELECTIVITY_RANGE.default;
        self.chroma = SELECTIVITY_RANGE.default;
        self.opacity = OPACITY_RANGE.default;
        self.picker = None;
        match &mut self.shape {
            LocalShape::Point { diffusion, .. } => *diffusion = DIFFUSION_RANGE.default,
            LocalShape::Polygon { feather, .. } | LocalShape::Ai { feather, .. } => {
                *feather = FEATHER_RANGE.default
            }
            _ => {}
        }
    }

    fn clamp(&mut self) {
        let mut a = self.values.to_array();
        for (v, k) in a.iter_mut().zip(LocalSlider::ALL) {
            *v = k.range().clamp(*v);
        }
        self.values = LocalValues::from_array(a);
        self.luminance = SELECTIVITY_RANGE.clamp(self.luminance);
        self.chroma = SELECTIVITY_RANGE.clamp(self.chroma);
        self.opacity = OPACITY_RANGE.clamp(self.opacity);
        let pos = |p: &mut [f32; 2]| *p = p.map(|v| LOCAL_POS_RANGE.clamp(v));
        if let Some(p) = &mut self.picker {
            pos(p);
        }
        match &mut self.shape {
            LocalShape::Point {
                center,
                size,
                scale,
                angle,
                diffusion,
            } => {
                pos(center);
                *size = POINT_SIZE_RANGE.clamp(*size);
                *scale = scale.map(|v| POINT_SCALE_RANGE.clamp(v));
                *angle = if angle.is_finite() {
                    *angle % 360.0
                } else {
                    0.0
                };
                *diffusion = DIFFUSION_RANGE.clamp(*diffusion);
            }
            LocalShape::Line { center, handle } => {
                pos(center);
                pos(handle);
            }
            LocalShape::Polygon { points, feather } => {
                points.retain(|p| p[0].is_finite() && p[1].is_finite());
                points.iter_mut().for_each(pos);
                *feather = FEATHER_RANGE.clamp(*feather);
            }
            LocalShape::Luminosity { trap, .. } => clamp_trap(trap, LUM_TRAP_RANGE),
            LocalShape::Color { trap, .. } => clamp_trap(trap, HUE_TRAP_RANGE),
            LocalShape::Imported { .. } => {}
            LocalShape::Ai {
                prompts, feather, ..
            } => {
                prompts.retain(|p| p.pos[0].is_finite() && p.pos[1].is_finite());
                prompts.iter_mut().for_each(|p| pos(&mut p.pos));
                *feather = FEATHER_RANGE.clamp(*feather);
            }
            LocalShape::Depth { trap, .. } => clamp_trap(trap, DEPTH_TRAP_RANGE),
        }
    }
}

/// Clamps trapezoid corners into `r` and sorts them (a ≤ b ≤ c ≤ d).
fn clamp_trap(t: &mut [f32; 4], r: Range) {
    for v in t.iter_mut() {
        *v = r.clamp(*v);
    }
    t.sort_by(|a, b| a.total_cmp(b));
}

/// The Local Adjustments section.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalAdjustments {
    pub present: bool,
    /// Master checkbox: show / hide the effect of all adjustments.
    pub enabled: bool,
    pub list: Vec<LocalAdj>,
}

impl Default for LocalAdjustments {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            list: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------- all settings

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

/// Clamps points to 0..1, drops non-finite ones, sorts by x, removes duplicate x and resets to the
/// 45° line when fewer than two points remain.
pub fn repair_curve(c: &mut Vec<[f32; 2]>) {
    c.retain(|p| p[0].is_finite() && p[1].is_finite());
    for p in c.iter_mut() {
        p[0] = p[0].clamp(0.0, 1.0);
        p[1] = p[1].clamp(0.0, 1.0);
    }
    c.sort_by(|a, b| a[0].total_cmp(&b[0]));
    c.dedup_by(|a, b| a[0] == b[0]);
    if c.len() < 2 {
        *c = identity_curve();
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
