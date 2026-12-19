//! The fixed processing order (BUILD_PLAN §5). Implemented so far:
//!
//! 1. Haze removal on linear RGB ([`convert`])
//! 2. B&W conversion: film sensitivity + colour filter → `L` ([`convert`])
//! 3. Basic Adjustments: brightness group → contrast group → structure group → tonality protection ([`tone`])
//! 4. Selective Tones, then Dodge & Burn and Light Shaping (both shared with Colorazo) ([`tone`])
//! 5. Film Types levels and RGB curve ([`tone`])
//! 6. Grain: film grain (profile), then original grain ([`finish`])
//! 7. Toning → RGB ([`finish`])
//! 8. Selective colorization (local "StC" field) ([`finish`])
//! 9. Vignette, then Burn Edges ([`finish`])
//! 10. Image Borders ([`finish`])
//! 11. R/G/B channel curves on the final RGB ([`finish`])
//! 12. Clamp, return linear RGB
//!
//! When the result is gray (no toning, no channel curves), steps 6–10 run on `L` directly and the output
//! stays a [`GrayF32`] ([`Output::Gray`]), which is cheaper and lets the preview show `L` as is.
//!
//! The conversion and the tone steps are separate functions so the GUI can cache the conversion while a
//! tone slider is dragged (§6.13); `Settings::conversion_key` says when the cache is stale.
//!
//! **Proxy and full resolution.** A few values depend on the whole image (contrast pivot, haze light).
//! They are measured once on the preview proxy and stored in [`RenderCtx`]; the full-resolution render
//! reuses them via [`RenderCtx::for_full_res`], so the exported file looks like the preview.

use crate::filters::basic::{self, Band, Radii, StructureParams};
use crate::filters::borders::{self, BorderParams};
use crate::filters::burn::BurnMap;
use crate::filters::grain::{self, GrainLayer};
use crate::filters::selective_tones::{self, SelectiveTonesParams};
use crate::filters::toning::{self, ToningParams};
use crate::filters::vignette::{VignetteMap, VignetteParams};
use crate::filters::{
    bw, curves, dodge_burn, film, haze, light_shaping, selective_color, Canvas, Target,
};
use crate::image::{GrayF32, ImageF32};
use crate::local::field::Field;
use crate::local::mask::{self, LocalFields, MaskSource, RefColor};
use crate::presets::{borders::border_type, grain_profile};
use crate::settings::{LocalSlider, Settings};

/// Render context: proxy scale plus the whole-image measurements.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderCtx {
    /// Pixels of this render per full-resolution pixel (1 for the full image, < 1 for the proxy).
    /// Only the fixed-size fine-structure radius (1.2 px at 1:1) uses it.
    pub scale: f32,
    /// Contrast pivot (mean `L` after the brightness group). `None` = measure it.
    pub contrast_pivot: Option<f32>,
    /// Atmospheric light for haze removal. `None` = measure it.
    pub haze_light: Option<f32>,
    /// Offset of this render on the canvas, in render pixels (tiles; 0 for a whole image).
    pub origin: [u32; 2],
    /// Canvas size in render pixels. `None` = the size of the image being rendered.
    pub canvas: Option<[u32; 2]>,
    /// Extra seed mixed into the grain noise (0 by default).
    pub seed: u32,
    /// Largest blur size in pixels, `None` = no limit (see [`Radii::max_px`]; set by [`crate::lite`]).
    pub max_blur_px: Option<f32>,
    /// Reference colours of local adjustments, measured once (on the proxy) and reused by tiles and
    /// the full-resolution render.
    pub local_refs: alloc::vec::Vec<RefColor>,
}

impl Default for RenderCtx {
    fn default() -> Self {
        Self {
            scale: 1.0,
            contrast_pivot: None,
            haze_light: None,
            origin: [0, 0],
            canvas: None,
            seed: 0,
            max_blur_px: None,
            local_refs: alloc::vec::Vec::new(),
        }
    }
}

impl RenderCtx {
    /// Context for rendering a proxy that is `proxy_w / full_w` of the full image.
    pub fn proxy(proxy_w: u32, full_w: u32) -> Self {
        Self {
            scale: if full_w == 0 {
                1.0
            } else {
                proxy_w as f32 / full_w as f32
            },
            ..Self::default()
        }
    }

    /// The same measurements, for rendering the full-resolution image.
    pub fn for_full_res(&self) -> Self {
        Self {
            scale: 1.0,
            origin: [0, 0],
            canvas: None,
            ..self.clone()
        }
    }

    /// Short side of the canvas when it is set (tiles), for blur radii given in % of `S`.
    pub fn canvas_short(&self) -> Option<f32> {
        self.canvas.map(|[w, h]| w.min(h) as f32)
    }

    /// How blur radii in % of the short side become pixels for this render.
    pub fn radii(&self) -> Radii {
        Radii {
            short: self.canvas_short(),
            max_px: self.max_blur_px,
        }
    }

    /// Where an image of `w × h` render pixels sits on the canvas.
    pub fn canvas_for(&self, w: u32, h: u32) -> Canvas {
        let [cw, ch] = self.canvas.unwrap_or([w, h]);
        Canvas {
            w: cw as f32,
            h: ch as f32,
            ox: self.origin[0],
            oy: self.origin[1],
        }
    }
}

/// Result of the pipeline: gray `L` (sRGB-encoded) when nothing adds colour, otherwise linear RGB.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Gray(GrayF32),
    Rgb(ImageF32),
}

impl Output {
    /// Linear RGB.
    pub fn into_rgb(self) -> ImageF32 {
        match self {
            Output::Gray(l) => l.to_linear_rgb(),
            Output::Rgb(rgb) => rgb,
        }
    }

    /// 8-bit sRGB display bytes: one per pixel for gray, three for RGB.
    pub fn to_display_bytes(&self) -> (u32, u32, alloc::vec::Vec<u8>, bool) {
        match self {
            Output::Gray(l) => (l.w, l.h, l.to_u8(), false),
            Output::Rgb(rgb) => (rgb.w, rgb.h, rgb.to_srgb8(), true),
        }
    }
}

/// Steps 1–2: haze removal and B&W conversion. Stores a measured haze light in `ctx`.
pub fn convert(src: &ImageF32, s: &Settings, ctx: &mut RenderCtx) -> GrayF32 {
    let mut p = bw::BwParams::default();
    if s.color_filter_active() {
        p.hue_deg = s.color_filter.hue;
        p.strength = Field::constant(s.color_filter.strength / 100.0);
    }
    if s.film.enabled {
        p.sensitivity = s.film.sensitivity.to_array().map(|v| v / 100.0);
    }
    let t_haze = if s.haze_active() {
        s.haze.intensity / 100.0
    } else {
        0.0
    };
    if t_haze > 0.0 {
        let (clear, light) = haze::apply(src, t_haze, ctx.haze_light, ctx.canvas_short());
        ctx.haze_light = Some(light);
        bw::apply(&clear, &p)
    } else {
        bw::apply(src, &p)
    }
}

/// Steps 3–5 on `L`, in place. `src` is the image `L` was converted from (same size), for the masks of
/// local adjustments. Stores a measured contrast pivot and reference colours in `ctx`.
pub fn tone(l: &mut GrayF32, src: &ImageF32, s: &Settings, ctx: &mut RenderCtx) {
    let canvas = ctx.canvas_for(l.w, l.h);
    let mut lf = if src.w == l.w && src.h == l.h {
        let mut ms = MaskSource::new(src, canvas);
        mask::fields(s, &mut ms, &mut ctx.local_refs, |k| {
            k != LocalSlider::Colorize
        })
    } else {
        LocalFields::none()
    };
    let basic_local = [
        LocalSlider::Brightness,
        LocalSlider::Contrast,
        LocalSlider::Structure,
        LocalSlider::AmplifyWhites,
        LocalSlider::AmplifyBlacks,
        LocalSlider::FineStructure,
    ]
    .iter()
    .any(|&k| lf.has(k));
    // The section's on/off switch turns everything off, local deltas included. The eye
    // ("Hide global adjustments") hides only the global values. A section that is not in the panel at all
    // (removed with its X) still lets local adjustments use its sliders.
    let basic_switched_off = s.basic.present && !s.basic.enabled;
    if !basic_switched_off && (s.basic_active() || basic_local) {
        let b = &s.basic;
        // Global values count only when the section is active and "Hide global adjustments" is off.
        let k = if s.basic_active() && !b.hide_global {
            0.01
        } else {
            0.0
        };
        let f = |v: f32| Field::constant(v * k);

        // Brightness group.
        basic::brightness(l, &lf.take(LocalSlider::Brightness, b.brightness * k));
        basic::tone_band(l, Band::Highlights, &f(b.highlights));
        basic::tone_band(l, Band::Midtones, &f(b.midtones));
        basic::tone_band(l, Band::Shadows, &f(b.shadows));
        let radii = ctx.radii();
        basic::dynamic_brightness(l, &f(b.dynamic_brightness), radii);

        // Contrast group.
        let contrast = lf.take(LocalSlider::Contrast, b.contrast * k);
        let soft = f(b.soft_contrast);
        let pivot = if contrast.is_zero() && soft.is_zero() {
            0.5 // unused
        } else {
            *ctx.contrast_pivot.get_or_insert_with(|| l.mean())
        };
        basic::contrast(l, &contrast, pivot);
        basic::amplify(
            l,
            &lf.take(LocalSlider::AmplifyWhites, b.amplify_whites * k),
            &lf.take(LocalSlider::AmplifyBlacks, b.amplify_blacks * k),
            radii,
        );
        basic::soft_contrast(l, &soft, pivot, radii);

        // Structure group.
        basic::structure(
            l,
            &StructureParams {
                structure: lf.take(LocalSlider::Structure, b.structure * k),
                highlights: b.structure_highlights * k,
                midtones: b.structure_midtones * k,
                shadows: b.structure_shadows * k,
                fine: lf.take(LocalSlider::FineStructure, b.fine_structure * k),
                scale: ctx.scale,
                radii,
            },
        );

        // Tonality protection.
        if s.basic_active() {
            basic::protect(l, b.protect_shadows / 100.0, b.protect_highlights / 100.0);
        }
    }
    let st_local = [
        LocalSlider::StHighlights,
        LocalSlider::StMidtones,
        LocalSlider::StShadows,
        LocalSlider::StBlacks,
    ]
    .iter()
    .any(|&k| lf.has(k));
    let st_switched_off = s.selective_tones.present && !s.selective_tones.enabled;
    if !st_switched_off && (s.selective_tones_active() || st_local) {
        let st = &s.selective_tones;
        let k = if s.selective_tones_active() && !st.hide_global {
            0.01
        } else {
            0.0
        };
        selective_tones::apply(
            l,
            &SelectiveTonesParams {
                highlights: lf.take(LocalSlider::StHighlights, st.highlights * k),
                midtones: lf.take(LocalSlider::StMidtones, st.midtones * k),
                shadows: lf.take(LocalSlider::StShadows, st.shadows * k),
                blacks: lf.take(LocalSlider::StBlacks, st.blacks * k),
            },
        );
    }
    // 4b. Dodge & Burn.
    if s.dodge_burn_active() {
        let db = &s.dodge_burn;
        let sigma = ctx.radii().px(db.size, l);
        with_strength(l, db.strength / 100.0, |l| {
            dodge_burn::apply(
                l,
                &db.values(),
                &Field::constant(db.burn / 100.0),
                &Field::constant(db.dodge / 100.0),
                sigma,
            );
        });
    }
    // 4c. Light Shaping.
    if s.light_shaping_active() {
        let ls = &s.light_shaping;
        let sigma = ctx.radii().px(ls.size, l);
        with_strength(l, ls.strength / 100.0, |l| {
            light_shaping::apply(
                l,
                &ls.values(),
                &Field::constant(ls.brighten / 100.0),
                &Field::constant(ls.darken / 100.0),
                sigma,
            );
        });
    }
    film::apply_tone(l, &s.film);
}

/// Runs `filter` on `l` at an overall strength `k` (0..1): `L' = L + k · (filter(L) − L)`. At 1 the result
/// is exactly the filter's, and no copy is made.
fn with_strength(l: &mut GrayF32, k: f32, filter: impl FnOnce(&mut GrayF32)) {
    if k >= 1.0 {
        return filter(l);
    }
    if k <= 0.0 {
        return;
    }
    let before = l.clone();
    filter(l);
    for (v, b) in l.data.iter_mut().zip(&before.data) {
        *v = b + k * (*v - b);
    }
}

/// Full pipeline to gray `L` (steps 1–5). Returns `L` and the context with every measured value
/// filled in (pass it, via [`RenderCtx::for_full_res`], to the full-resolution render).
pub fn render_l(src: &ImageF32, s: &Settings, ctx: &RenderCtx) -> (GrayF32, RenderCtx) {
    let mut ctx = ctx.clone();
    let mut l = convert(src, s, &mut ctx);
    tone(&mut l, src, s, &mut ctx);
    (l, ctx)
}

/// Steps 6–11: from `L` to the final image. `src` is the original (for selective colorization).
pub fn finish(mut l: GrayF32, src: &ImageF32, s: &Settings, ctx: &RenderCtx) -> Output {
    let canvas = ctx.canvas_for(l.w, l.h);

    // 6. Grain: film grain (profile), then original grain.
    if s.film_grain_active() {
        if let Some(p) = grain_profile(&s.film_grain.profile_id) {
            let layer = GrainLayer {
                sigma: p.size_px * s.film_grain.size,
                amplitude: p.amplitude * s.film_grain.intensity / 100.0,
                hardness: p.hardness,
                clumping: p.clumping,
                seed: grain::FILM_SEED ^ ctx.seed,
            };
            grain::add(&mut l, &layer, &canvas, ctx.scale);
        }
    }
    if s.original_grain_active() {
        if let Some(layer) = GrainLayer::original(
            s.film.grain_per_pixel,
            s.film.hardness,
            grain::ORIGINAL_SEED ^ ctx.seed,
        ) {
            grain::add(&mut l, &layer, &canvas, ctx.scale);
        }
    }

    if output_is_gray(s) {
        finish_frame(&mut Target::Gray(&mut l), s, &canvas);
        return Output::Gray(l);
    }

    // 7. Toning → RGB.
    let mut rgb = if s.toning_active() {
        toning::apply(&l, &ToningParams::from_settings(&s.toning))
    } else {
        l.to_linear_rgb()
    };
    drop(l);
    // 8. Selective colorization from the local "StC" field.
    if src.w == rgb.w && src.h == rgb.h && s.local_uses(LocalSlider::Colorize) {
        let mut refs = ctx.local_refs.clone();
        let mut ms = MaskSource::new(src, canvas);
        let mut lf = mask::fields(s, &mut ms, &mut refs, |k| k == LocalSlider::Colorize);
        selective_color::apply(&mut rgb, src, &lf.take(LocalSlider::Colorize, 0.0));
    }
    // 9–10.
    finish_frame(&mut Target::Rgb(&mut rgb), s, &canvas);
    // 11. Channel curves.
    if s.film.enabled && s.film.curves.has_channel_curves() {
        let c = &s.film.curves;
        curves::apply_channel_curves(&mut rgb, &c.red, &c.green, &c.blue);
    }
    // 12. Clamp.
    for px in &mut rgb.data {
        *px = px.map(|v| v.clamp(0.0, 1.0));
    }
    Output::Rgb(rgb)
}
/// Steps 9–10: vignette, burn edges, borders.
fn finish_frame(target: &mut Target, s: &Settings, canvas: &Canvas) {
    // Vignette then burn edges, fused into one pass over the image (same result as two passes, up to
    // float rounding of the intermediate clamp, which cannot trigger: both only scale L within 0..1).
    let (w, h) = (target.width(), target.height());
    let vig = s
        .vignette_active()
        .then(|| VignetteMap::new(&VignetteParams::from_settings(&s.vignette), canvas, w, h))
        .flatten();
    let burn = s
        .burn_edges_active()
        .then(|| BurnMap::new(&s.burn_edges.edges, canvas, w, h))
        .flatten();
    match (&vig, &burn) {
        (Some(v), Some(b)) => target.map_tone(|x, y, l| b.tone(x, y, v.tone(x, y, l))),
        (Some(v), None) => target.map_tone(|x, y, l| v.tone(x, y, l)),
        (None, Some(b)) => target.map_tone(|x, y, l| b.tone(x, y, l)),
        (None, None) => {}
    }
    if s.borders_active() {
        if let Some((n, kind)) = border_type(&s.borders.border_id) {
            let b = &s.borders;
            let p = BorderParams {
                kind: *kind,
                type_number: n as u32,
                size: b.size,
                spread: b.spread,
                style: b.style,
                seed: b.seed,
                colour: None,
            };
            borders::apply(target, &p, canvas);
        }
    }
}

/// True when the final image is gray (R = G = B), so steps 6–10 can work on `L`.
pub fn output_is_gray(s: &Settings) -> bool {
    !s.toning_active()
        && !(s.film.enabled && s.film.curves.has_channel_curves())
        && !s.local_uses(LocalSlider::Colorize)
}

/// Full pipeline. Returns the output and the context with every measured value filled in.
pub fn render_output(src: &ImageF32, s: &Settings, ctx: &RenderCtx) -> (Output, RenderCtx) {
    let (l, ctx) = render_l(src, s, ctx);
    (finish(l, src, s, &ctx), ctx)
}

/// Full pipeline to linear RGB.
pub fn render(src: &ImageF32, s: &Settings, ctx: &RenderCtx) -> ImageF32 {
    render_output(src, s, ctx).0.into_rgb()
}
pub use azo_core::image::Region;

/// How far (in full-resolution pixels) the blurs of the active tools reach, for rendering a region with
/// enough surrounding context. Reaches add up because the tools run one after another. Gaussian blurs
/// count 2σ (the remaining tail weight is < 2.5 %), capped at 25 % of the short side `S`.
pub fn tile_margin(s: &Settings, short: f32) -> u32 {
    let mut pct = 0.0f32;
    if s.haze_active() && s.haze.intensity > 0.0 {
        pct += 0.7 + 4.0 + 2.0; // min filter + guided filter + 2σ of the 1 % local-contrast blur
    }
    let global = s.basic_active() && !s.basic.hide_global;
    let b = &s.basic;
    if global && b.dynamic_brightness != 0.0 {
        pct += 4.0;
    }
    if (global && (b.amplify_whites != 0.0 || b.amplify_blacks != 0.0))
        || s.local_uses(LocalSlider::AmplifyWhites)
        || s.local_uses(LocalSlider::AmplifyBlacks)
    {
        pct += 6.0;
    }
    if global && b.soft_contrast != 0.0 {
        pct += 8.0;
    }
    if (global
        && (b.structure != 0.0
            || b.structure_highlights != 0.0
            || b.structure_midtones != 0.0
            || b.structure_shadows != 0.0))
        || s.local_uses(LocalSlider::Structure)
    {
        pct += 1.2;
    }
    if s.dodge_burn_active() {
        pct += 2.5 * s.dodge_burn.size; // 2σ of the spot blur + 2σ of the soft selection (σ/4)
    }
    if s.light_shaping_active() {
        pct += light_shaping::reach_pct(s.light_shaping.size);
    }
    // Feathered polygon masks blur too.
    pct += mask::mask_reach_pct(s);
    // Up to 100 % of `S`: Light Shaping reaches 9 × its area size (25 % was enough before it).
    let px = crate::math::ceilf(pct.min(100.0) * short / 100.0) as u32;
    // Fine structure (2σ of 1.2 px) and rounding.
    px + 4
}

/// Crops `w × h` at `(x, y)` from an image.
pub fn crop_rgb(img: &ImageF32, r: Region) -> ImageF32 {
    let r = r.clip(img.w, img.h);
    let mut out = ImageF32::new(r.w, r.h);
    for y in 0..r.h as usize {
        let src = (r.y as usize + y) * img.w as usize + r.x as usize;
        out.data[y * r.w as usize..(y + 1) * r.w as usize]
            .copy_from_slice(&img.data[src..src + r.w as usize]);
    }
    out
}

fn crop_gray(img: &GrayF32, r: Region) -> GrayF32 {
    let mut out = GrayF32::new(r.w, r.h);
    for y in 0..r.h as usize {
        let src = (r.y as usize + y) * img.w as usize + r.x as usize;
        out.data[y * r.w as usize..(y + 1) * r.w as usize]
            .copy_from_slice(&img.data[src..src + r.w as usize]);
    }
    out
}

/// Renders only `region` of the full-resolution image, at 1:1, the same as the matching part of a
/// whole-image render: the region is rendered with [`tile_margin`] of surrounding context, blur radii and
/// position-based effects use the whole canvas, and whole-image measurements come from `measured`
/// (normally the preview's context, see [`RenderCtx::for_full_res`]).
pub fn render_region(
    full: &ImageF32,
    s: &Settings,
    measured: &RenderCtx,
    region: Region,
) -> Output {
    let region = region.clip(full.w, full.h);
    let m = tile_margin(s, full.w.min(full.h) as f32);
    let x0 = region.x.saturating_sub(m);
    let y0 = region.y.saturating_sub(m);
    let x1 = (region.x + region.w + m).min(full.w);
    let y1 = (region.y + region.h + m).min(full.h);
    let padded = Region {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    };
    let ctx = RenderCtx {
        origin: [x0, y0],
        canvas: Some([full.w, full.h]),
        ..measured.for_full_res()
    };
    let (out, _) = render_output(&crop_rgb(full, padded), s, &ctx);
    let inner = Region {
        x: region.x - x0,
        y: region.y - y0,
        w: region.w,
        h: region.h,
    };
    match out {
        Output::Gray(l) => Output::Gray(crop_gray(&l, inner)),
        Output::Rgb(rgb) => Output::Rgb(crop_rgb(&rgb, inner)),
    }
}
/// Renders `full` the way the GUI does: measure on a proxy with long edge `proxy_long_edge`, then render
/// the full image with those measurements. Used by the CLI and tests.
pub fn render_via_proxy(full: &ImageF32, s: &Settings, proxy_long_edge: u32) -> ImageF32 {
    let proxy = full.downscale_to(proxy_long_edge);
    let (_, ctx) = render_l(&proxy, s, &RenderCtx::proxy(proxy.w, full.w));
    render(full, s, &ctx.for_full_res())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{linear_to_srgb, luma709};
    use crate::presets::builtin;
    use alloc::vec::Vec;

    fn test_image() -> ImageF32 {
        let data: Vec<[f32; 3]> = (0..256)
            .map(|i| {
                let v = i as f32 / 255.0;
                [v, (v * 3.0) % 1.0, 1.0 - v]
            })
            .collect();
        ImageF32 { w: 16, h: 16, data }
    }

    #[test]
    fn neutral_settings_give_exact_luma() {
        let src = test_image();
        let (l, _) = render_l(&src, &Settings::neutral(), &RenderCtx::default());
        for (px, v) in src.data.iter().zip(&l.data) {
            assert!((linear_to_srgb(luma709(*px)) - v).abs() < 1e-6);
        }
    }

    #[test]
    fn red_filter_on_patches() {
        // Phase 1 acceptance: Red makes a pure red patch brighter and a cyan patch darker.
        let src = ImageF32 {
            w: 2,
            h: 1,
            data: alloc::vec![[1.0, 0.0, 0.0], [0.0, 1.0, 1.0]],
        };
        let n = render_l(&src, &Settings::neutral(), &RenderCtx::default()).0;
        let r = render_l(
            &src,
            &builtin::find("021").unwrap().settings(),
            &RenderCtx::default(),
        )
        .0;
        assert!(r.data[0] > n.data[0]);
        assert!(r.data[1] < n.data[1]);
    }

    #[test]
    fn fixed_pivot_is_used() {
        let src = test_image();
        let s = Settings::pilot();
        let (_, c) = render_l(&src, &s, &RenderCtx::default());
        let p = c.contrast_pivot.unwrap();
        let ctx = RenderCtx {
            contrast_pivot: Some(0.3),
            ..RenderCtx::default()
        };
        let (_, c2) = render_l(&src, &s, &ctx);
        assert!(p != 0.3);
        assert_eq!(c2.contrast_pivot, Some(0.3));
    }

    #[test]
    fn closed_sections_do_nothing() {
        let src = test_image();
        let mut s = Settings::pilot();
        s.color_filter.present = false;
        s.basic.enabled = false;
        assert_eq!(
            render(&src, &s, &RenderCtx::default()),
            render(&src, &Settings::neutral(), &RenderCtx::default())
        );
    }

    /// Phase 3 settings: both grains, toning, vignette, burn edges and a border.
    fn finishing(toned: bool) -> Settings {
        let mut s = Settings::neutral();
        s.film.select_id("pan400");
        s.film_grain.present = true;
        s.film_grain.profile_id = "push_1600".into();
        s.film_grain.intensity = 120.0;
        if toned {
            crate::presets::tonings::toning_by_name("Sepia 1")
                .unwrap()
                .apply_to(&mut s.toning);
            s.toning.present = true;
            s.toning.strength = 80.0;
        }
        s.vignette.present = true;
        s.vignette.amount = -60.0;
        s.vignette.center = [0.4, 0.6];
        s.burn_edges.present = true;
        s.burn_edges.edges[0].strength = 70.0;
        s.burn_edges.edges[3].strength = 40.0;
        s.borders.present = true;
        s.borders.border_id = "type_7".into();
        s.borders.seed = 42;
        s
    }

    fn photo(w: u32, h: u32) -> ImageF32 {
        let mut img = ImageF32::new(w, h);
        for (i, p) in img.data.iter_mut().enumerate() {
            let (x, y) = (
                (i as u32 % w) as f32 / w as f32,
                (i as u32 / w) as f32 / h as f32,
            );
            *p = [x, 0.5 * y + 0.2, 1.0 - x * y];
        }
        img
    }

    fn crop(img: &ImageF32, x0: u32, y0: u32, w: u32, h: u32) -> ImageF32 {
        let mut out = ImageF32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                out.data[(y * w + x) as usize] = img.data[((y0 + y) * img.w + x0 + x) as usize];
            }
        }
        out
    }

    #[test]
    fn four_tiles_match_the_whole_render() {
        let (w, h) = (90u32, 70u32);
        let src = photo(w, h);
        for toned in [false, true] {
            let s = finishing(toned);
            let whole = render(&src, &s, &RenderCtx::default());
            for (x0, y0, tw, th) in [
                (0, 0, 45, 35),
                (45, 0, 45, 35),
                (0, 35, 45, 35),
                (45, 35, 45, 35),
            ] {
                let ctx = RenderCtx {
                    origin: [x0, y0],
                    canvas: Some([w, h]),
                    ..RenderCtx::default()
                };
                let tile = render(&crop(&src, x0, y0, tw, th), &s, &ctx);
                assert_eq!(
                    tile,
                    crop(&whole, x0, y0, tw, th),
                    "tile {x0},{y0} toned {toned}"
                );
            }
        }
    }

    #[test]
    fn region_render_matches_the_whole_render() {
        let (w, h) = (160u32, 120u32);
        let src = photo(w, h);
        let r = Region {
            x: 50,
            y: 30,
            w: 60,
            h: 40,
        };
        // Per-pixel tools and finishing: exact.
        let mut s = finishing(true);
        s.color_filter =
            crate::settings::ColorFilter::with(crate::settings::ColorFilterPreset::Red, 100.0);
        s.basic.present = true;
        s.basic.contrast = 40.0;
        let (whole, ctx) = render_output(&src, &s, &RenderCtx::default());
        let part = render_region(&src, &s, &ctx, r).into_rgb();
        assert_eq!(part, crop_rgb(&whole.into_rgb(), r));

        // Blur-based tools: the same up to the truncated blur tails (well under one 8-bit step).
        let mut s = Settings::neutral();
        s.basic.present = true;
        s.basic.structure = 60.0;
        s.basic.soft_contrast = 50.0;
        s.basic.amplify_whites = 40.0;
        s.basic.dynamic_brightness = 30.0;
        s.haze.present = true;
        s.haze.intensity = 40.0;
        let (whole, ctx) = render_output(&src, &s, &RenderCtx::default());
        let whole = crop_rgb(&whole.into_rgb(), r);
        let part = render_region(&src, &s, &ctx, r).into_rgb();
        let max = part
            .data
            .iter()
            .flatten()
            .zip(whole.data.iter().flatten())
            .map(|(a, b)| (linear_to_srgb(*a) - linear_to_srgb(*b)).abs())
            .fold(0.0f32, f32::max);
        assert!(max < 1.0 / 255.0, "max difference {max}");
    }

    /// Overall strength of Dodge & Burn and Light Shaping: 100 is the plain filter, 0 nothing, 50 lies
    /// halfway in tone; settings saved without the slider load at 100.
    #[test]
    fn overall_strength_fades_the_filter() {
        let src = photo(96, 72);
        type Set = fn(&mut Settings, f32);
        let cases: [Set; 2] = [
            |s, k| {
                s.dodge_burn.present = true;
                s.dodge_burn.size = 4.0;
                s.dodge_burn.threshold = 5.0;
                s.dodge_burn.strength = k;
            },
            |s, k| {
                s.light_shaping.present = true;
                s.light_shaping.strength = k;
            },
        ];
        for set in cases {
            let tones = |k: f32| {
                let mut s = Settings::neutral();
                set(&mut s, k);
                let mut l = GrayF32::new(96, 72);
                for (v, p) in l.data.iter_mut().zip(&src.data) {
                    *v = linear_to_srgb(p[1]);
                }
                tone(&mut l, &src, &s, &mut RenderCtx::default());
                l
            };
            let (none, half, full) = (tones(0.0), tones(50.0), tones(100.0));
            assert_ne!(none.data, full.data);
            for i in 0..none.data.len() {
                let want = 0.5 * (none.data[i] + full.data[i]);
                assert!((half.data[i] - want).abs() < 1e-5);
            }
        }
        // Strength 0 switches the filter off.
        let mut s = Settings::neutral();
        cases[0](&mut s, 0.0);
        cases[1](&mut s, 0.0);
        assert!(!s.dodge_burn_active() && !s.light_shaping_active());
        // Files from 0.3.1 have no strength: they load at 100.
        let old: Settings = serde_json::from_str(
            r#"{"dodge_burn":{"present":true,"burn":30.0},"light_shaping":{"present":true}}"#,
        )
        .unwrap();
        assert_eq!(old.dodge_burn.strength, 100.0);
        assert_eq!(old.light_shaping.strength, 100.0);
    }

    #[test]
    fn dodge_burn_changes_the_image_and_tiles_match() {
        let (w, h) = (160u32, 120u32);
        let src = photo(w, h);
        let mut s = Settings::neutral();
        s.dodge_burn.present = true;
        s.dodge_burn.size = 4.0;
        s.dodge_burn.threshold = 5.0;
        let plain = render(&src, &Settings::neutral(), &RenderCtx::default());
        let (whole, ctx) = render_output(&src, &s, &RenderCtx::default());
        let whole = whole.into_rgb();
        assert_ne!(whole, plain);
        // Switched off: no effect.
        let mut off = s.clone();
        off.dodge_burn.enabled = false;
        assert_eq!(render(&src, &off, &RenderCtx::default()), plain);
        // A tile with its margin matches the whole render (blur tails only).
        let r = Region {
            x: 50,
            y: 30,
            w: 60,
            h: 40,
        };
        let part = render_region(&src, &s, &ctx, r).into_rgb();
        let whole = crop_rgb(&whole, r);
        let max = part
            .data
            .iter()
            .flatten()
            .zip(whole.data.iter().flatten())
            .map(|(a, b)| (linear_to_srgb(*a) - linear_to_srgb(*b)).abs())
            .fold(0.0f32, f32::max);
        assert!(max < 1.0 / 255.0, "max difference {max}");
    }

    #[test]
    fn light_shaping_changes_the_image_and_tiles_match() {
        let (w, h) = (160u32, 120u32);
        let src = photo(w, h);
        let mut s = Settings::neutral();
        s.light_shaping.present = true;
        s.light_shaping.size = 5.0;
        let plain = render(&src, &Settings::neutral(), &RenderCtx::default());
        let (whole, ctx) = render_output(&src, &s, &RenderCtx::default());
        let whole = whole.into_rgb();
        assert_ne!(whole, plain);
        let mut off = s.clone();
        off.light_shaping.enabled = false;
        assert_eq!(render(&src, &off, &RenderCtx::default()), plain);
        for r in [
            Region {
                x: 0,
                y: 0,
                w: 50,
                h: 40,
            },
            Region {
                x: 100,
                y: 70,
                w: 60,
                h: 50,
            },
        ] {
            let part = render_region(&src, &s, &ctx, r).into_rgb();
            let max = part
                .data
                .iter()
                .flatten()
                .zip(crop_rgb(&whole, r).data.iter().flatten())
                .map(|(a, b)| (linear_to_srgb(*a) - linear_to_srgb(*b)).abs())
                .fold(0.0f32, f32::max);
            assert!(max < 1.0 / 255.0, "{r:?}: max difference {max}");
        }
    }

    #[test]
    fn grain_is_deterministic_per_seed() {
        let src = photo(64, 48);
        let s = finishing(false);
        let a = render(&src, &s, &RenderCtx::default());
        assert_eq!(a, render(&src, &s, &RenderCtx::default()));
        let other = RenderCtx {
            seed: 9,
            ..RenderCtx::default()
        };
        assert_ne!(a, render(&src, &s, &other));
    }

    #[test]
    fn finishing_sections_at_zero_are_identity() {
        let src = photo(40, 30);
        let mut s = Settings::neutral();
        s.film_grain.present = true; // profile "off"
        s.toning.present = true; // strength 0
        s.vignette.present = true; // amount 0
        s.burn_edges.present = true; // strength 0
        s.borders.present = true; // border "off"
        assert!(output_is_gray(&s));
        assert_eq!(
            render(&src, &s, &RenderCtx::default()),
            render(&src, &Settings::neutral(), &RenderCtx::default())
        );
    }

    #[test]
    fn toned_output_keeps_luminance() {
        let src = photo(40, 30);
        let mut s = Settings::neutral();
        crate::presets::tonings::toning_by_name("Split Cool/Warm")
            .unwrap()
            .apply_to(&mut s.toning);
        s.toning.present = true;
        s.toning.strength = 100.0;
        assert!(!output_is_gray(&s));
        let gray = render(&src, &Settings::neutral(), &RenderCtx::default());
        let toned = render(&src, &s, &RenderCtx::default());
        for (a, b) in gray.data.iter().zip(&toned.data) {
            assert!((luma709(*a) - luma709(*b)).abs() < 1e-3);
        }
        assert!(toned.data.iter().any(|p| (p[0] - p[2]).abs() > 0.01));
    }

    #[test]
    fn channel_curves_make_colour_output() {
        let src = test_image();
        let mut s = Settings::neutral();
        assert!(output_is_gray(&s));
        s.film.curves.blue = alloc::vec![[0.0, 0.2], [1.0, 1.0]];
        assert!(!output_is_gray(&s));
        let out = render(&src, &s, &RenderCtx::default());
        assert!(out.data.iter().any(|p| p[2] > p[0]));
    }

    /// Every Phase 2 slider name with a setter, for the per-slider tests.
    type Setter = fn(&mut Settings, f32);

    fn sliders() -> Vec<(&'static str, Setter)> {
        alloc::vec![
            ("brightness", |s, v| s.basic.brightness = v),
            ("highlights", |s, v| s.basic.highlights = v),
            ("midtones", |s, v| s.basic.midtones = v),
            ("shadows", |s, v| s.basic.shadows = v),
            ("dynamic_brightness", |s, v| s.basic.dynamic_brightness = v),
            ("contrast", |s, v| s.basic.contrast = v),
            ("soft_contrast", |s, v| s.basic.soft_contrast = v),
            ("amplify_whites", |s, v| s.basic.amplify_whites = v.abs()),
            ("amplify_blacks", |s, v| s.basic.amplify_blacks = v.abs()),
            ("structure", |s, v| s.basic.structure = v),
            ("structure_highlights", |s, v| s
                .basic
                .structure_highlights = v),
            ("structure_midtones", |s, v| s.basic.structure_midtones = v),
            ("structure_shadows", |s, v| s.basic.structure_shadows = v),
            ("fine_structure", |s, v| s.basic.fine_structure = v),
            ("protect_shadows", |s, v| s.basic.protect_shadows = v.abs()),
            ("protect_highlights", |s, v| s.basic.protect_highlights =
                v.abs()),
            ("st_highlights", |s, v| s.selective_tones.highlights = v),
            ("st_midtones", |s, v| s.selective_tones.midtones = v),
            ("st_shadows", |s, v| s.selective_tones.shadows = v),
            ("st_blacks", |s, v| s.selective_tones.blacks = v),
            ("haze", |s, v| s.haze.intensity = v.abs()),
        ]
    }

    fn all_present() -> Settings {
        let mut s = Settings::neutral();
        s.basic.present = true;
        s.selective_tones.present = true;
        s.haze.present = true;
        s
    }

    #[test]
    fn open_sections_at_zero_are_bit_identical() {
        let src = test_image();
        let ctx = RenderCtx::default();
        assert_eq!(
            render(&src, &all_present(), &ctx),
            render(&src, &Settings::neutral(), &ctx)
        );
    }

    #[test]
    fn every_slider_changes_the_image_and_stays_finite() {
        // A 200×200 image with colour, gradients and texture (big enough for every blur radius).
        let (w, h) = (200u32, 200u32);
        let mut src = ImageF32::new(w, h);
        for (i, p) in src.data.iter_mut().enumerate() {
            let (x, y) = ((i as u32 % w) as f32 / 199.0, (i as u32 / w) as f32 / 199.0);
            let tex = if (i / 2) % 2 == 0 { 0.05 } else { 0.0 };
            *p = [x * 0.8 + tex, y * 0.8, (1.0 - x) * 0.6 * y + tex];
        }
        let base = render(&src, &Settings::neutral(), &RenderCtx::default());
        for (name, set) in sliders() {
            for v in [-100.0f32, 60.0, 100.0] {
                let mut s = all_present();
                set(&mut s, v);
                let out = render(&src, &s, &RenderCtx::default());
                assert!(
                    out.data
                        .iter()
                        .flatten()
                        .all(|x| x.is_finite() && (0.0..=1.0).contains(x)),
                    "{name} {v}"
                );
                assert_ne!(out, base, "{name} {v} has no effect");
            }
            // Flat black and white images: no NaN, no panic.
            for c in [0.0f32, 1.0] {
                let flat = ImageF32 {
                    w: 6,
                    h: 6,
                    data: alloc::vec![[c; 3]; 36],
                };
                let mut s = all_present();
                set(&mut s, 100.0);
                let out = render(&flat, &s, &RenderCtx::default());
                assert!(
                    out.data.iter().flatten().all(|x| x.is_finite()),
                    "{name} on {c}"
                );
            }
        }
    }

    #[test]
    fn hide_global_switches_sections_off() {
        let src = test_image();
        let mut s = all_present();
        s.basic.contrast = 50.0;
        s.selective_tones.blacks = 50.0;
        s.basic.hide_global = true;
        s.selective_tones.hide_global = true;
        assert_eq!(
            render(&src, &s, &RenderCtx::default()),
            render(&src, &Settings::neutral(), &RenderCtx::default())
        );
    }

    #[test]
    fn proxy_measurements_are_reused_at_full_res() {
        let src = test_image();
        let mut s = all_present();
        s.basic.contrast = 50.0;
        s.haze.intensity = 60.0;
        let (_, ctx) = render_l(&src, &s, &RenderCtx::proxy(8, 16));
        assert_eq!(ctx.scale, 0.5);
        assert!(ctx.contrast_pivot.is_some() && ctx.haze_light.is_some());
        let full = ctx.for_full_res();
        assert_eq!(full.scale, 1.0);
        assert_eq!(full.contrast_pivot, ctx.contrast_pivot);
    }

    fn with_point(c: [f32; 2], set: impl Fn(&mut crate::settings::LocalValues)) -> Settings {
        use crate::settings::{LocalAdj, LocalShape};
        let mut s = Settings::neutral();
        s.local.present = true;
        let mut a = LocalAdj::new("Control Point 1".into(), LocalShape::point(c));
        set(&mut a.values);
        s.local.list.push(a);
        s
    }

    #[test]
    fn control_point_brightens_only_its_area() {
        let src = photo(120, 80);
        let base = render_l(&src, &Settings::neutral(), &RenderCtx::default()).0;
        let s = with_point([0.25, 0.5], |v| v.brightness = 80.0);
        let l = render_l(&src, &s, &RenderCtx::default()).0;
        let at = |g: &GrayF32, x: usize, y: usize| g.data[y * 120 + x];
        assert!(at(&l, 30, 40) > at(&base, 30, 40) + 0.05);
        assert_eq!(at(&l, 110, 5), at(&base, 110, 5));
        // Hidden (master checkbox off) = no effect.
        let mut off = s.clone();
        off.local.enabled = false;
        assert_eq!(render_l(&src, &off, &RenderCtx::default()).0, base);
    }

    #[test]
    fn hide_global_keeps_local_deltas() {
        let src = photo(80, 60);
        let mut s = with_point([0.5, 0.5], |v| v.contrast = 70.0);
        s.basic.present = true;
        s.basic.contrast = -50.0;
        s.basic.hide_global = true;
        let only_local = with_point([0.5, 0.5], |v| v.contrast = 70.0);
        assert_eq!(
            render(&src, &s, &RenderCtx::default()),
            render(&src, &only_local, &RenderCtx::default())
        );
        assert_ne!(
            render(&src, &only_local, &RenderCtx::default()),
            render(&src, &Settings::neutral(), &RenderCtx::default())
        );
    }

    /// The switch turns a section off completely (local deltas too); the eye keeps the local deltas.
    #[test]
    fn switch_off_drops_local_deltas_but_eye_keeps_them() {
        let src = photo(80, 60);
        let neutral = render(&src, &Settings::neutral(), &RenderCtx::default());
        let mut s = with_point([0.5, 0.5], |v| {
            v.contrast = 70.0;
            v.st_midtones = 60.0;
        });
        s.basic.present = true;
        s.basic.contrast = -50.0;
        s.selective_tones.present = true;
        s.selective_tones.midtones = -40.0;

        let mut eye = s.clone();
        eye.basic.hide_global = true;
        eye.selective_tones.hide_global = true;
        assert_ne!(render(&src, &eye, &RenderCtx::default()), neutral);

        let mut off = s.clone();
        off.basic.enabled = false;
        off.selective_tones.enabled = false;
        assert_eq!(render(&src, &off, &RenderCtx::default()), neutral);

        // Only Basic switched off: the Selective Tones point still works.
        let mut basic_off = s.clone();
        basic_off.basic.enabled = false;
        basic_off.selective_tones.midtones = 0.0;
        assert_ne!(render(&src, &basic_off, &RenderCtx::default()), neutral);
    }

    #[test]
    fn selective_colorization_brings_colour_back_locally() {
        let src = photo(100, 60);
        let s = with_point([0.3, 0.5], |v| v.colorize = 100.0);
        assert!(!output_is_gray(&s));
        let out = render(&src, &s, &RenderCtx::default());
        let p = out.data[30 * 100 + 30];
        let q = out.data[2 * 100 + 98];
        assert!((p[0] - p[2]).abs() > 0.02, "{p:?}");
        assert!((q[0] - q[2]).abs() < 1e-6, "{q:?}");
    }

    #[test]
    fn region_render_with_local_adjustments_matches_the_whole_render() {
        let (w, h) = (160u32, 120u32);
        let src = photo(w, h);
        let mut s = with_point([0.45, 0.4], |v| {
            v.brightness = 50.0;
            v.contrast = 30.0;
            v.colorize = 60.0;
        });
        s.local.list.push(crate::settings::LocalAdj::new(
            "Control Polygon 1".into(),
            crate::settings::LocalShape::Polygon {
                points: alloc::vec![[0.5, 0.3], [0.9, 0.4], [0.7, 0.9]],
                feather: 20.0,
            },
        ));
        s.local.list[1].values.st_blacks = -40.0;
        let r = Region {
            x: 50,
            y: 30,
            w: 60,
            h: 40,
        };
        let (whole, ctx) = render_output(&src, &s, &RenderCtx::default());
        assert!(!ctx.local_refs.is_empty());
        let whole = crop_rgb(&whole.into_rgb(), r);
        let part = render_region(&src, &s, &ctx, r).into_rgb();
        let max = part
            .data
            .iter()
            .flatten()
            .zip(whole.data.iter().flatten())
            .map(|(a, b)| (linear_to_srgb(*a) - linear_to_srgb(*b)).abs())
            .fold(0.0f32, f32::max);
        assert!(max < 1.0 / 255.0, "max difference {max}");
    }

    #[test]
    fn extreme_images_stay_finite_for_every_preset() {
        for v in [0.0f32, 1.0] {
            let src = ImageF32 {
                w: 2,
                h: 2,
                data: alloc::vec![[v; 3]; 4],
            };
            for p in builtin::BUILTIN {
                let out = render(&src, &p.settings(), &RenderCtx::default());
                assert!(
                    out.data.iter().flatten().all(|x| x.is_finite()),
                    "{}",
                    p.number
                );
            }
        }
    }
}
