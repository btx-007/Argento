//! The "lite" pipeline of the PhotoCraft filter plug-in (BUILD_PLAN §11.4).
//!
//! PhotoCraft runs a filter plug-in on tiles: each call gets 1024 × 256 pixels plus a border of
//! [`OVERLAP`] pixels on every side (less at the canvas edge), as interleaved floats holding the values
//! the document stores, and the tile's place on the canvas (`_image` in the parameters). Every tile
//! runs in a fresh plug-in instance, so nothing can be measured on the whole image first. Hence:
//!
//! * **No haze removal, no dynamic brightness and no Light Shaping** (whole-image measurement or a reach
//!   of hundreds of pixels, far more than a tile's border).
//! * **Fixed contrast pivot 0.5** instead of the measured mean.
//! * **Blur sizes are capped** ([`blur_cap`]) so every blur, added up, reaches less than the tile
//!   border. Each blur keeps its normal size unless the total would not fit; then the largest ones
//!   shrink first (one common cap).
//!
//! [`render_tile`] processes one tile in place. A whole image is the special case of one tile that
//! covers the canvas, which is how `silverazo-cli --lite` renders, so the plug-in and the CLI agree.
//!
//! The plug-in's sliders ([`LiteParams`]) start from a built-in look and adjust it; their ranges come
//! from `settings.rs`.

use crate::blur::gaussian_reach;
use crate::color::{linear_to_srgb, luma709, srgb_to_linear};
use crate::image::ImageF32;
use crate::pipeline::{render_output, Output, RenderCtx};
use crate::presets::builtin::{self, BUILTIN};
use crate::presets::tonings::{toning_by_name, TONINGS};
use crate::presets::{grain_profile_by_name, FILM_GRAIN_PROFILES};
use crate::settings::{
    ColorFilter, ColorFilterPreset, DodgeBurn, Range, Settings, Vignette,
    FILM_GRAIN_INTENSITY_RANGE, TONE_RANGE, VIGNETTE_AMOUNT_RANGE,
};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use serde::Deserialize;

/// Tile border the plug-in asks PhotoCraft for (BUILD_PLAN §11.4). PhotoCraft allows up to 256, but
/// its tiles are only 1024 × 256, so a 256 px border means computing 4.5× the pixels: too slow
/// (Phase 9 measurements in `docs/tuning.md`). 64 px costs 1.7×.
pub const OVERLAP: u32 = 64;

/// Choice that keeps what the look itself sets (colour filter, grain, toning).
pub const FROM_LOOK: &str = "Look";
/// Grain choice that removes the look's film grain.
pub const GRAIN_OFF: &str = "Off";
/// Toning choice that removes the look's toning.
pub const TONING_NONE: &str = "None";

/// Strength of the whole effect over the original layer, %.
pub const STRENGTH_RANGE: Range = Range::new(0.0, 100.0, 100.0);
/// Added to the look's brightness / contrast / structure, %.
pub const ADJUST_RANGE: Range = TONE_RANGE;
/// Added to the look's vignette amount, %.
pub const VIGNETTE_RANGE: Range = VIGNETTE_AMOUNT_RANGE;
/// Dodge & Burn: burn and dodge strength, % (0 = off; size and threshold keep their defaults).
pub const DODGE_BURN_RANGE: Range = Range::new(0.0, 100.0, 0.0);

/// The plug-in's parameters, as PhotoCraft sends them (missing ones take their defaults).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct LiteParams {
    /// A built-in look, "021 Dark Sky" (number, name or both).
    pub look: String,
    pub strength: f32,
    /// [`FROM_LOOK`] or a colour-filter name.
    pub color_filter: String,
    pub brightness: f32,
    pub contrast: f32,
    pub structure: f32,
    /// [`FROM_LOOK`], [`GRAIN_OFF`] or a film-grain profile name.
    pub grain: String,
    /// [`FROM_LOOK`], [`TONING_NONE`] or a toning name.
    pub toning: String,
    pub vignette: f32,
    /// Dodge & Burn strength (0 = off).
    pub dodge_burn: f32,
}

impl Default for LiteParams {
    fn default() -> Self {
        Self {
            look: BUILTIN[0].full_name(),
            strength: STRENGTH_RANGE.default,
            color_filter: FROM_LOOK.to_string(),
            brightness: ADJUST_RANGE.default,
            contrast: ADJUST_RANGE.default,
            structure: ADJUST_RANGE.default,
            grain: FROM_LOOK.to_string(),
            toning: FROM_LOOK.to_string(),
            vignette: VIGNETTE_RANGE.default,
            dodge_burn: DODGE_BURN_RANGE.default,
        }
    }
}

/// A parameter value the plug-in does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiteError {
    Look,
    ColorFilter,
    Grain,
    Toning,
    /// The pixel buffer is smaller than width × height × channels.
    Buffer,
}

impl core::fmt::Display for LiteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            LiteError::Look => "unknown look",
            LiteError::ColorFilter => "unknown colour filter",
            LiteError::Grain => "unknown grain",
            LiteError::Toning => "unknown toning",
            LiteError::Buffer => "pixel buffer too small",
        })
    }
}

/// Choices of the `look` parameter: every built-in look ("000 Neutral" … "063 …").
pub fn look_choices() -> Vec<String> {
    BUILTIN.iter().map(|p| p.full_name()).collect()
}

/// Choices of `color_filter`: [`FROM_LOOK`], then the colour-filter presets.
pub fn color_filter_choices() -> Vec<String> {
    core::iter::once(FROM_LOOK)
        .chain(ColorFilterPreset::ALL.iter().map(|p| p.name()))
        .map(String::from)
        .collect()
}

/// Choices of `grain`: [`FROM_LOOK`], [`GRAIN_OFF`], then the film-grain profiles.
pub fn grain_choices() -> Vec<String> {
    [FROM_LOOK, GRAIN_OFF]
        .into_iter()
        .chain(FILM_GRAIN_PROFILES.iter().map(|p| p.name))
        .map(String::from)
        .collect()
}

/// Choices of `toning`: [`FROM_LOOK`], [`TONING_NONE`], then the toning presets (without "Neutral",
/// which is the same as None).
pub fn toning_choices() -> Vec<String> {
    [FROM_LOOK, TONING_NONE]
        .into_iter()
        .chain(TONINGS.iter().filter(|t| t.id != "neutral").map(|t| t.name))
        .map(String::from)
        .collect()
}

impl LiteParams {
    /// The look's settings with the sliders applied and the lite restrictions (no haze removal, no
    /// dynamic brightness).
    pub fn settings(&self) -> Result<Settings, LiteError> {
        let mut s = builtin::find(&self.look).ok_or(LiteError::Look)?.settings();

        if !self.color_filter.eq_ignore_ascii_case(FROM_LOOK) {
            let p =
                ColorFilterPreset::from_name(&self.color_filter).ok_or(LiteError::ColorFilter)?;
            s.color_filter = ColorFilter::with(p, p.strength());
        }

        let b = &mut s.basic;
        if self.brightness != 0.0 || self.contrast != 0.0 || self.structure != 0.0 {
            b.present = true;
            b.enabled = true;
        }
        b.brightness = ADJUST_RANGE.clamp(b.brightness + ADJUST_RANGE.clamp(self.brightness));
        b.contrast = ADJUST_RANGE.clamp(b.contrast + ADJUST_RANGE.clamp(self.contrast));
        b.structure = ADJUST_RANGE.clamp(b.structure + ADJUST_RANGE.clamp(self.structure));

        if self.grain.eq_ignore_ascii_case(GRAIN_OFF) {
            s.film_grain.present = false;
        } else if !self.grain.eq_ignore_ascii_case(FROM_LOOK) {
            let id = grain_profile_by_name(&self.grain).ok_or(LiteError::Grain)?;
            s.film_grain.present = true;
            s.film_grain.enabled = true;
            s.film_grain.profile_id = id.to_string();
            s.film_grain.intensity = FILM_GRAIN_INTENSITY_RANGE.default;
        }

        if self.toning.eq_ignore_ascii_case(TONING_NONE) {
            s.toning.present = false;
        } else if !self.toning.eq_ignore_ascii_case(FROM_LOOK) {
            let t = toning_by_name(&self.toning).ok_or(LiteError::Toning)?;
            t.apply_to(&mut s.toning);
            s.toning.present = true;
            s.toning.enabled = true;
        }

        let v = VIGNETTE_RANGE.clamp(self.vignette);
        if v != 0.0 {
            if !s.vignette.present {
                s.vignette = Vignette {
                    present: true,
                    ..Vignette::default()
                };
            }
            s.vignette.enabled = true;
            s.vignette.amount = VIGNETTE_RANGE.clamp(s.vignette.amount + v);
        }

        let db = DODGE_BURN_RANGE.clamp(self.dodge_burn);
        if db > 0.0 {
            s.dodge_burn = DodgeBurn {
                present: true,
                burn: db,
                dodge: db,
                ..DodgeBurn::default()
            };
        }

        restrict(&mut s);
        s.clamp();
        Ok(s)
    }

    /// Strength as a fraction 0..1.
    pub fn mix(&self) -> f32 {
        STRENGTH_RANGE.clamp(self.strength) / 100.0
    }
}

/// The lite restrictions: no haze removal, no dynamic brightness, no Light Shaping.
pub fn restrict(s: &mut Settings) {
    s.haze.present = false;
    s.light_shaping.present = false;
    s.basic.dynamic_brightness = 0.0;
}

/// Gaussian blurs of the lite pipeline as (% of the short side `S`, applied one after another):
/// amplify (3 %), soft contrast (4 %), structure (0.6 %), Dodge & Burn (its size, then a quarter of it).
/// The fixed 1.2 px fine-structure blur is counted separately.
fn blur_percents(s: &Settings) -> Vec<f32> {
    let mut v = Vec::new();
    if s.dodge_burn_active() {
        // The second blur is σ/4 of the (capped) first; counting it as a blur of its own size, capped
        // separately, over-estimates when capped, which is the safe side.
        v.push(s.dodge_burn.size);
        v.push(s.dodge_burn.size / 4.0);
    }
    if !s.basic_active() || s.basic.hide_global {
        return v;
    }
    let b = &s.basic;
    if b.amplify_whites != 0.0 || b.amplify_blacks != 0.0 {
        v.push(3.0);
    }
    if b.soft_contrast != 0.0 {
        v.push(4.0);
    }
    if b.structure != 0.0
        || b.structure_highlights != 0.0
        || b.structure_midtones != 0.0
        || b.structure_shadows != 0.0
    {
        v.push(0.6);
    }
    v
}

/// Total reach in pixels of the lite pipeline's blurs on a canvas with short side `short`, with every
/// blur σ at most `cap` (`None` = no cap). Blurs run one after another, so their reaches add up.
pub fn blur_reach(s: &Settings, short: f32, cap: Option<f32>) -> f32 {
    let fine = if s.basic_active() && !s.basic.hide_global && s.basic.fine_structure != 0.0 {
        gaussian_reach(1.2)
    } else {
        0.0
    };
    blur_percents(s)
        .iter()
        .map(|p| {
            let sigma = p * short / 100.0;
            gaussian_reach(cap.map_or(sigma, |c| sigma.min(c)))
        })
        .sum::<f32>()
        + fine
}

/// Largest blur σ (px) such that all blurs together reach at most `overlap − 2` pixels, or `None` when
/// the uncapped blurs already fit.
pub fn blur_cap(s: &Settings, short: f32, overlap: u32) -> Option<f32> {
    let budget = overlap.saturating_sub(2) as f32;
    if blur_reach(s, short, None) <= budget {
        return None;
    }
    // The reach grows with the cap: bisect between 0 and the largest σ in use.
    let widest = blur_percents(s).into_iter().fold(4.0f32, f32::max);
    let (mut lo, mut hi) = (0.0f32, widest * short / 100.0);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if blur_reach(s, short, Some(mid)) <= budget {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

/// Render context of the lite pipeline for a `canvas` of `[w, h]` pixels whose tiles have a border of
/// `overlap` pixels: fixed pivot, capped blurs.
pub fn ctx(s: &Settings, canvas: [u32; 2], overlap: u32) -> RenderCtx {
    let short = canvas[0].min(canvas[1]) as f32;
    RenderCtx {
        contrast_pivot: Some(0.5),
        canvas: Some(canvas),
        max_blur_px: blur_cap(s, short, overlap),
        ..RenderCtx::default()
    }
}

/// Where a tile sits: the `_image` object PhotoCraft adds to the parameters. `x`, `y` can be negative
/// (the border reaches past the canvas edge).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    pub x: i64,
    pub y: i64,
    pub width: u32,
    pub height: u32,
    pub canvas_width: u32,
    pub canvas_height: u32,
    /// Border on every side, in pixels (the manifest's `overlap`). The blur cap depends on it, so a
    /// whole-image render must use the plug-in's value to match the plug-in.
    #[serde(default = "default_overlap")]
    pub overlap: u32,
}

fn default_overlap() -> u32 {
    OVERLAP
}

impl Tile {
    /// One tile covering a whole `w × h` image, blurs capped as for the plug-in's [`OVERLAP`].
    pub fn whole(w: u32, h: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width: w,
            height: h,
            canvas_width: w,
            canvas_height: h,
            overlap: OVERLAP,
        }
    }
}

/// Renders one tile in place. `buf` holds `tile.width × tile.height` pixels of `channels` interleaved
/// floats (the stored, encoded values, 0..1); `color` = RGB (channels 0..3), otherwise gray (channel 0).
/// Further channels (alpha) are kept. Only the part of the tile on the canvas is processed.
pub fn render_tile(
    buf: &mut [f32],
    channels: usize,
    color: bool,
    tile: &Tile,
    p: &LiteParams,
) -> Result<(), LiteError> {
    let s = p.settings()?;
    let (tw, th) = (tile.width as usize, tile.height as usize);
    if channels == 0 || (color && channels < 3) || buf.len() < tw * th * channels {
        return Err(LiteError::Buffer);
    }
    // The tile's part on the canvas, in tile coordinates.
    let (cw, ch) = (tile.canvas_width as i64, tile.canvas_height as i64);
    let x0 = (-tile.x).clamp(0, tw as i64) as usize;
    let y0 = (-tile.y).clamp(0, th as i64) as usize;
    let x1 = (cw - tile.x).clamp(x0 as i64, tw as i64) as usize;
    let y1 = (ch - tile.y).clamp(y0 as i64, th as i64) as usize;
    let (w, h) = (x1 - x0, y1 - y0);
    if w == 0 || h == 0 {
        return Ok(());
    }
    let at = |x: usize, y: usize| ((y0 + y) * tw + x0 + x) * channels;

    let mut src = ImageF32::new(w as u32, h as u32);
    for y in 0..h {
        for x in 0..w {
            let i = at(x, y);
            let enc = if color {
                [buf[i], buf[i + 1], buf[i + 2]]
            } else {
                [buf[i]; 3]
            };
            src.data[y * w + x] = enc.map(|v| srgb_to_linear(v.clamp(0.0, 1.0)));
        }
    }

    let ctx = RenderCtx {
        origin: [(tile.x + x0 as i64) as u32, (tile.y + y0 as i64) as u32],
        ..ctx(&s, [tile.canvas_width, tile.canvas_height], tile.overlap)
    };
    let out = render_output(&src, &s, &ctx).0;

    let k = p.mix();
    // Exact at k = 0 (original) and k = 1 (result).
    let blend = |old: f32, new: f32| old * (1.0 - k) + new * k;
    for y in 0..h {
        for x in 0..w {
            let i = at(x, y);
            let j = y * w + x;
            if color {
                let enc = match &out {
                    Output::Gray(l) => [l.data[j]; 3],
                    Output::Rgb(rgb) => rgb.data[j].map(linear_to_srgb),
                };
                for c in 0..3 {
                    buf[i + c] = blend(buf[i + c], enc[c]);
                }
            } else {
                let l = match &out {
                    Output::Gray(l) => l.data[j],
                    Output::Rgb(rgb) => linear_to_srgb(luma709(rgb.data[j])),
                };
                buf[i] = blend(buf[i], l);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// An encoded RGBA test picture with colour, gradients and fine texture.
    fn picture(w: usize, h: usize) -> Vec<f32> {
        let mut v = vec![0.0f32; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let tex = if (x / 2 + y / 3) % 2 == 0 {
                    0.08
                } else {
                    -0.08
                };
                v[i] = (x as f32 / w as f32 + tex).clamp(0.0, 1.0);
                v[i + 1] = (y as f32 / h as f32 * 0.8 + 0.1 - tex).clamp(0.0, 1.0);
                v[i + 2] = (0.5 + 0.4 * ((x + 2 * y) as f32 * 0.05).sin()).clamp(0.0, 1.0);
                v[i + 3] = 0.25 + 0.5 * ((x + y) % 2) as f32;
            }
        }
        v
    }

    fn params(look: &str) -> LiteParams {
        LiteParams {
            look: look.to_string(),
            ..LiteParams::default()
        }
    }

    /// Renders `img` (w × h RGBA) as PhotoCraft would: tiles of `tw × th` plus `ov` border.
    fn tiled(
        img: &[f32],
        w: usize,
        h: usize,
        tw: usize,
        th: usize,
        ov: usize,
        p: &LiteParams,
    ) -> Vec<f32> {
        let mut out = img.to_vec();
        for ty in (0..h).step_by(th) {
            for tx in (0..w).step_by(tw) {
                let (x, y) = (tx as i64 - ov as i64, ty as i64 - ov as i64);
                let (bw, bh) = (tw.min(w - tx) + 2 * ov, th.min(h - ty) + 2 * ov);
                let mut buf = vec![0.0f32; bw * bh * 4];
                for j in 0..bh {
                    for i in 0..bw {
                        let (cx, cy) = (x + i as i64, y + j as i64);
                        if cx >= 0 && cy >= 0 && (cx as usize) < w && (cy as usize) < h {
                            let s = (cy as usize * w + cx as usize) * 4;
                            buf[(j * bw + i) * 4..][..4].copy_from_slice(&img[s..s + 4]);
                        }
                    }
                }
                let tile = Tile {
                    x,
                    y,
                    width: bw as u32,
                    height: bh as u32,
                    canvas_width: w as u32,
                    canvas_height: h as u32,
                    overlap: ov as u32,
                };
                render_tile(&mut buf, 4, true, &tile, p).unwrap();
                // Keep the interior only, as PhotoCraft does.
                for j in ov..bh - ov {
                    for i in ov..bw - ov {
                        let d = ((ty + j - ov) * w + tx + i - ov) * 4;
                        out[d..d + 4].copy_from_slice(&buf[(j * bw + i) * 4..][..4]);
                    }
                }
            }
        }
        out
    }

    fn max_diff(a: &[f32], b: &[f32]) -> f32 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn every_look_and_choice_resolves() {
        for look in look_choices() {
            params(&look).settings().unwrap();
        }
        for (field, list) in [
            (0, color_filter_choices()),
            (1, grain_choices()),
            (2, toning_choices()),
        ] {
            for c in list {
                let mut p = LiteParams::default();
                match field {
                    0 => p.color_filter = c,
                    1 => p.grain = c,
                    _ => p.toning = c,
                }
                p.settings().unwrap();
            }
        }
        assert_eq!(
            look_choices().len(),
            64,
            "PhotoCraft allows at most 64 choices"
        );
        assert_eq!(params("999 Nothing").settings(), Err(LiteError::Look));
    }

    #[test]
    fn lite_drops_haze_and_dynamic_brightness() {
        let s = params("011").settings().unwrap();
        assert!(!s.haze_active());
        assert_eq!(s.basic.dynamic_brightness, 0.0);
        assert_eq!(s.basic.structure, 70.0);
    }

    #[test]
    fn sliders_add_to_the_look() {
        let mut p = params("021 Dark Sky");
        p.contrast = 30.0;
        p.vignette = -40.0;
        p.toning = "Sepia 1".to_string();
        p.color_filter = "Neutral".to_string();
        let s = p.settings().unwrap();
        assert_eq!(s.basic.contrast, 50.0); // 20 from the look + 30
        assert_eq!(s.vignette.amount, -40.0);
        assert!(s.vignette_active() && s.toning_active());
        assert_eq!(s.color_filter.strength, 0.0);
    }

    #[test]
    fn dodge_burn_slider_and_no_light_shaping() {
        let mut p = params("021");
        assert!(!p.settings().unwrap().dodge_burn_active());
        p.dodge_burn = 60.0;
        let s = p.settings().unwrap();
        assert!(s.dodge_burn_active());
        assert_eq!((s.dodge_burn.burn, s.dodge_burn.dodge), (60.0, 60.0));
        // It counts in the blur cap: on a 24 MP canvas the cap shrinks.
        let plain = blur_cap(&params("021").settings().unwrap(), 4000.0, OVERLAP);
        let with = blur_cap(&s, 4000.0, OVERLAP).expect("capped");
        assert!(plain.is_none_or(|c| with <= c));
        // Light Shaping never runs in the plug-in.
        let mut ls = params("000").settings().unwrap();
        ls.light_shaping.present = true;
        restrict(&mut ls);
        assert!(!ls.light_shaping_active());
        // The plug-in output changes.
        let (w, h) = (80usize, 60usize);
        let img = picture(w, h);
        let mut a = img.clone();
        let mut b = img.clone();
        let tile = Tile::whole(w as u32, h as u32);
        render_tile(&mut a, 4, true, &tile, &params("021")).unwrap();
        render_tile(&mut b, 4, true, &tile, &p).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn blur_cap_keeps_every_blur_inside_the_border() {
        // 027: soft contrast + amplify + structure + fine structure.
        let s = params("027 Glowing Skin").settings().unwrap();
        let budget = (OVERLAP - 2) as f32;
        for short in [100.0f32, 400.0, 1000.0, 4000.0, 12000.0] {
            match blur_cap(&s, short, OVERLAP) {
                None => assert!(blur_reach(&s, short, None) <= budget, "{short}"),
                Some(cap) => {
                    assert!(blur_reach(&s, short, None) > budget);
                    assert!(blur_reach(&s, short, Some(cap)) <= budget, "{short}");
                    assert!(cap > 2.0, "{short}: cap {cap}");
                }
            }
        }
        assert!(
            blur_cap(&s, 4000.0, OVERLAP).is_some(),
            "24 MP needs the cap"
        );
        // Structure alone keeps its full size on a 1600 px image.
        let st = params("028").settings().unwrap();
        assert_eq!(blur_cap(&st, 1600.0, OVERLAP), None);
    }

    #[test]
    fn tiles_match_the_whole_image() {
        // A small canvas with small tiles and a 24 px border: the blurs of these looks need more, so
        // the cap is active, as on a large photo with PhotoCraft's 256 px border.
        let (w, h, ov) = (300usize, 220usize, 24u32);
        let img = picture(w, h);
        let cases = [
            ("002 High Contrast Harsh", 0.0),
            ("027", 0.0),
            ("018", 0.0),
            ("013", 0.0),
            ("000", 80.0),
            ("027", 60.0),
        ];
        for (look, db) in cases {
            let p = LiteParams {
                dodge_burn: db,
                ..params(look)
            };
            let s = p.settings().unwrap();
            if look == "027" {
                assert!(blur_cap(&s, h as f32, ov).is_some(), "cap active");
            }
            let mut whole = img.clone();
            let all = Tile {
                overlap: ov,
                ..Tile::whole(w as u32, h as u32)
            };
            render_tile(&mut whole, 4, true, &all, &p).unwrap();
            let t = tiled(&img, w, h, 128, 64, ov as usize, &p);
            let d = max_diff(&whole, &t);
            assert!(d < 1.0 / 255.0, "{look}: tiles differ by {d}");
        }
    }

    #[test]
    fn alpha_is_kept_and_strength_mixes() {
        let (w, h) = (40usize, 30usize);
        let img = picture(w, h);
        let mut p = params("021");
        p.strength = 0.0;
        let mut out = img.clone();
        render_tile(&mut out, 4, true, &Tile::whole(w as u32, h as u32), &p).unwrap();
        assert_eq!(out, img, "strength 0 changes nothing");

        p.strength = 100.0;
        let mut full = img.clone();
        render_tile(&mut full, 4, true, &Tile::whole(w as u32, h as u32), &p).unwrap();
        p.strength = 50.0;
        let mut half = img.clone();
        render_tile(&mut half, 4, true, &Tile::whole(w as u32, h as u32), &p).unwrap();
        for i in 0..img.len() {
            if i % 4 == 3 {
                assert_eq!(full[i], img[i], "alpha kept");
            } else {
                assert!((half[i] - 0.5 * (img[i] + full[i])).abs() < 1e-5);
            }
        }
        // Without toning the result is gray.
        assert!(full.chunks(4).all(|px| px[0] == px[1] && px[1] == px[2]));
    }

    #[test]
    fn gray_documents_and_bad_buffers() {
        let mut g = vec![0.2f32, 0.9, 0.5, 0.7];
        let p = params("005 Low Contrast");
        render_tile(&mut g, 1, false, &Tile::whole(2, 2), &p).unwrap();
        assert!(
            g[0] > 0.2 && g[1] < 0.9,
            "low contrast pulls towards the middle: {g:?}"
        );
        let mut short = vec![0.0f32; 7];
        assert_eq!(
            render_tile(&mut short, 4, true, &Tile::whole(2, 1), &p),
            Err(LiteError::Buffer)
        );
    }
}
