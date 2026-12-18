//! Shared settings types: [`Range`] (every slider's range and default), the parameter structs of the
//! shared filters (levels & curves, selective tones, haze, grain profiles, toning, vignette, burn edges,
//! borders) and the local-adjustment types (shapes, masks, the generic [`LocalAdj`]).
//!
//! Each app keeps its own `Settings` struct and re-exports this module. Every struct has
//! `#[serde(default)]`, so missing keys take their defaults and old files keep loading.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use serde::de::DeserializeOwned;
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
/// Dodge & Burn: strength for the darker spots (burn) and for the brighter spots (dodge), %.
pub const DODGE_BURN_STRENGTH_RANGE: Range = Range::new(0.0, 100.0, 50.0);
/// Dodge & Burn: size of the spots it looks for, % of the short side.
pub const DODGE_BURN_SIZE_RANGE: Range = Range::new(0.2, 5.0, 1.0);
/// Dodge & Burn: how much a spot must differ from its surroundings before it is emphasized, %.
pub const DODGE_BURN_THRESHOLD_RANGE: Range = Range::new(0.0, 100.0, 20.0);
/// Light Shaping: brighten the light areas / darken the shadow areas, %.
pub const LIGHT_SHAPING_STRENGTH_RANGE: Range = Range::new(0.0, 100.0, 60.0);
/// Light Shaping: size of the areas, % of the short side.
pub const LIGHT_SHAPING_SIZE_RANGE: Range = Range::new(1.0, 15.0, 5.0);
/// Light Shaping: how closely the change follows the edges of objects, %.
pub const LIGHT_SHAPING_EDGES_RANGE: Range = Range::new(0.0, 100.0, 50.0);
/// Light Shaping: protection of the brightest areas (sky, highlights) from brightening, %.
pub const LIGHT_SHAPING_PROTECT_RANGE: Range = Range::new(0.0, 100.0, 30.0);

/// Id meaning "no preset / off" for vignette, burn edges, borders and film grain.
pub const OFF: &str = "off";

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

// ---------------------------------------------------------------- Dodge & Burn

/// Dodge & Burn values (shared filter `filters::dodge_burn`). Burn and dodge can also be changed by local
/// adjustments, so the filter takes them as fields; size and threshold are global only.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DodgeBurnValues {
    /// Darkens the darker spots, 0..100.
    pub burn: f32,
    /// Lightens the brighter spots, 0..100.
    pub dodge: f32,
    /// Spot size, % of the short side.
    pub size: f32,
    /// Minimum difference to the surroundings, 0..100.
    pub threshold: f32,
}

impl Default for DodgeBurnValues {
    fn default() -> Self {
        Self {
            burn: DODGE_BURN_STRENGTH_RANGE.default,
            dodge: DODGE_BURN_STRENGTH_RANGE.default,
            size: DODGE_BURN_SIZE_RANGE.default,
            threshold: DODGE_BURN_THRESHOLD_RANGE.default,
        }
    }
}

// ---------------------------------------------------------------- Light Shaping

/// Light Shaping values (shared filter `filters::light_shaping`). Brighten and darken can also be changed
/// by local adjustments, so the filter takes them as fields.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightShapingValues {
    /// Brightens the areas that are lighter than their surroundings, 0..100.
    pub brighten: f32,
    /// Darkens the areas that are darker than their surroundings, 0..100.
    pub darken: f32,
    /// Area size, % of the short side.
    pub size: f32,
    /// How closely the change follows object edges, 0..100.
    pub follow_edges: f32,
    /// Keeps the brightest areas from getting brighter, 0..100.
    pub protect_highlights: f32,
}

impl Default for LightShapingValues {
    fn default() -> Self {
        Self {
            brighten: LIGHT_SHAPING_STRENGTH_RANGE.default,
            darken: LIGHT_SHAPING_STRENGTH_RANGE.default,
            size: LIGHT_SHAPING_SIZE_RANGE.default,
            follow_edges: LIGHT_SHAPING_EDGES_RANGE.default,
            protect_highlights: LIGHT_SHAPING_PROTECT_RANGE.default,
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

/// The app-specific slider values of a local adjustment (Silverazo: tone sliders; Colorazo: opacity).
pub trait LocalValueSet:
    Clone + Copy + core::fmt::Debug + PartialEq + Default + Send + Sync + Serialize + DeserializeOwned
{
    /// Clamps every value into its range (NaN → default).
    fn clamp_values(&mut self);
}

/// One local adjustment. `V` holds the app's slider values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    default,
    bound(serialize = "V: Serialize", deserialize = "V: LocalValueSet")
)]
pub struct LocalAdj<V: LocalValueSet> {
    pub name: String,
    pub enabled: bool,
    pub shape: LocalShape,
    pub values: V,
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

impl<V: LocalValueSet> Default for LocalAdj<V> {
    fn default() -> Self {
        Self::new(String::new(), LocalShape::point([0.5, 0.5]))
    }
}

impl<V: LocalValueSet> LocalAdj<V> {
    pub fn new(name: String, shape: LocalShape) -> Self {
        Self {
            name,
            enabled: true,
            shape,
            values: V::default(),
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

    /// Clamps every value into its range and repairs the shape.
    pub fn clamp(&mut self) {
        self.values.clamp_values();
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
#[serde(
    default,
    bound(serialize = "V: Serialize", deserialize = "V: LocalValueSet")
)]
pub struct LocalAdjustments<V: LocalValueSet> {
    pub present: bool,
    /// Master checkbox: show / hide the effect of all adjustments.
    pub enabled: bool,
    pub list: Vec<LocalAdj<V>>,
}

impl<V: LocalValueSet> Default for LocalAdjustments<V> {
    fn default() -> Self {
        Self {
            present: false,
            enabled: true,
            list: Vec::new(),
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
