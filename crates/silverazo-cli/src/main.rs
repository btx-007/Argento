//! `silverazo-cli`: headless Silverazo.
//!
//! ```text
//! silverazo-cli apply --in a.tif --out b.tif [--preset "021 Dark Sky"] [--settings s.json]
//!                   [--film pan400] [--filter red] [--strength 100] [--brightness 0] [--contrast 40]
//! silverazo-cli presets --in photo.jpg --out sheet.jpg --presets 000,012,021   # before/after sheet
//! silverazo-cli sheet --in photo.jpg --out samples/filters/colour_filters.jpg  # all six colour filters side by side
//! silverazo-cli lite --in a.tif --out b.tif --look "027 Glowing Skin" [--params '{"contrast":20}']
//!                                                                       # as the PhotoCraft plug-in renders
//! silverazo-cli list                                                      # presets and films
//! silverazo-cli bench [--megapixels 24]                                   # preview render timing
//! ```

use anyhow::{Context, Result};
use azo_io::SaveOptions;
use clap::{Parser, Subcommand};
use silverazo_core::color::{linear_to_srgb, srgb_to_linear};
use silverazo_core::lite;
use silverazo_core::presets::builtin;
use silverazo_core::presets::films::{film_by_name, FILMS};
use silverazo_core::settings::{ColorFilter, ColorFilterPreset, Settings};
use silverazo_core::{pipeline, ImageF32, RenderCtx};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Long edge of the live-preview proxy (PILOT.md §1).
const PROXY_LONG_EDGE: u32 = 1600;
/// Long edge of the editor's drag preview (silverazo-app SMALL_LONG_EDGE).
const DRAG_LONG_EDGE: u32 = 640;

#[derive(Parser)]
#[command(
    name = "silverazo-cli",
    version,
    about = "Headless Silverazo B&W conversion"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(clap::Args)]
struct Look {
    /// Built-in preset: number, name or both ("021", "Dark Sky", "021 Dark Sky"). Default: 000 Neutral.
    #[arg(long)]
    preset: Option<String>,
    /// Settings JSON file (as written by --dump-settings or the app). Replaces --preset.
    #[arg(long)]
    settings: Option<PathBuf>,
    /// Film type id or name (e.g. pan400, "Classic Pan 400"); applied on top.
    #[arg(long)]
    film: Option<String>,
    /// Colour filter: neutral, red, orange, yellow, green, blue; applied on top.
    #[arg(long)]
    filter: Option<String>,
    /// Colour filter strength in % (0..200). Default: the filter's own strength.
    #[arg(long)]
    strength: Option<f32>,
    /// Brightness in % (−100..100); applied on top.
    #[arg(long, allow_hyphen_values = true)]
    brightness: Option<f32>,
    /// Contrast in % (−100..100); applied on top.
    #[arg(long, allow_hyphen_values = true)]
    contrast: Option<f32>,
    /// Also write the final settings as JSON to this file.
    #[arg(long)]
    dump_settings: Option<PathBuf>,
}

impl Look {
    fn settings(&self) -> Result<Settings> {
        let mut s = if let Some(p) = &self.settings {
            serde_json::from_str(&std::fs::read_to_string(p)?)
                .with_context(|| format!("cannot read settings {}", p.display()))?
        } else if let Some(name) = &self.preset {
            builtin::find(name)
                .with_context(|| format!("unknown preset '{name}' (see `silverazo-cli list`)"))?
                .settings()
        } else {
            Settings::default()
        };
        if let Some(f) = &self.film {
            let film = film_by_name(f)
                .with_context(|| format!("unknown film '{f}' (see `silverazo-cli list`)"))?;
            s.film.select(film);
        }
        if let Some(name) = &self.filter {
            let preset = ColorFilterPreset::from_name(name)
                .with_context(|| format!("unknown filter '{name}'"))?;
            s.color_filter = ColorFilter::with(preset, preset.strength());
        }
        if let Some(st) = self.strength {
            s.color_filter.present = true;
            s.color_filter.strength = st;
        }
        if let Some(v) = self.brightness {
            s.basic.present = true;
            s.basic.brightness = v;
        }
        if let Some(v) = self.contrast {
            s.basic.present = true;
            s.basic.contrast = v;
        }
        s.clamp();
        if let Some(p) = &self.dump_settings {
            std::fs::write(p, serde_json::to_string_pretty(&s)?)?;
        }
        Ok(s)
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Convert one image.
    Apply {
        #[arg(long = "in")]
        input: PathBuf,
        #[arg(long = "out")]
        output: PathBuf,
        #[command(flatten)]
        look: Look,
        /// Output bit depth for TIFF/PNG (8 or 16). JPEG is always 8.
        #[arg(long, default_value_t = 16)]
        depth: u8,
        /// JPEG quality.
        #[arg(long, default_value_t = 90)]
        quality: u8,
    },
    /// Contact sheet: original + the six colour filters (other settings from the options).
    Sheet {
        #[arg(long = "in")]
        input: PathBuf,
        #[arg(long = "out")]
        output: PathBuf,
        /// Tile long edge in pixels.
        #[arg(long, default_value_t = 900)]
        tile: u32,
        #[command(flatten)]
        look: Look,
    },
    /// Before/after sheet: original, then each listed preset, in a grid (4 per row).
    Presets {
        #[arg(long = "in")]
        input: PathBuf,
        #[arg(long = "out")]
        output: PathBuf,
        /// Comma-separated preset numbers or names, e.g. "000,002,021".
        #[arg(long, value_delimiter = ',')]
        presets: Vec<String>,
        /// Tile long edge in pixels.
        #[arg(long, default_value_t = 700)]
        tile: u32,
        /// Instead of shrinking the photo, cut a square of this many pixels from its centre at full
        /// resolution (1:1), to judge grain and fine detail.
        #[arg(long)]
        crop: Option<u32>,
    },
    /// Sheet of the original and every film type (with the other options applied).
    Films {
        #[arg(long = "in")]
        input: PathBuf,
        #[arg(long = "out")]
        output: PathBuf,
        /// Tile long edge in pixels.
        #[arg(long, default_value_t = 600)]
        tile: u32,
        #[command(flatten)]
        look: Look,
    },
    /// Render the whole image the way the PhotoCraft filter plug-in does (lite pipeline, BUILD_PLAN §11.4).
    Lite {
        #[arg(long = "in")]
        input: PathBuf,
        #[arg(long = "out")]
        output: PathBuf,
        /// Built-in look (number, name or both). Overrides `look` in --params.
        #[arg(long)]
        look: Option<String>,
        /// The plug-in's parameters as JSON, e.g. '{"look":"021","contrast":20,"toning":"Sepia 1"}'.
        #[arg(long)]
        params: Option<String>,
        /// Output bit depth for TIFF/PNG (8 or 16). JPEG is always 8.
        #[arg(long, default_value_t = 16)]
        depth: u8,
        /// JPEG quality.
        #[arg(long, default_value_t = 90)]
        quality: u8,
    },
    /// List built-in presets and films.
    List,
    /// Time the preview render of a synthetic image.
    Bench {
        #[arg(long, default_value_t = 24.0)]
        megapixels: f32,
        #[arg(long, default_value_t = 20)]
        runs: u32,
    },
}

/// Proxy-then-full render, as the GUI does, so CLI output matches the preview.
fn render_like_gui(img: &ImageF32, s: &Settings) -> ImageF32 {
    pipeline::render_via_proxy(img, s, PROXY_LONG_EDGE)
}

fn save_jpeg_sheet(path: &Path, sheet: &ImageF32) -> Result<()> {
    azo_io::save(
        path,
        sheet,
        SaveOptions {
            bit_depth: 8,
            jpeg_quality: 90,
            dpi: None,
            ..Default::default()
        },
    )
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Apply {
            input,
            output,
            look,
            depth,
            quality,
        } => {
            let s = look.settings()?;
            let t0 = Instant::now();
            let src = azo_io::load(&input)?;
            let t1 = Instant::now();
            let out = render_like_gui(&src.image, &s);
            let t2 = Instant::now();
            azo_io::save_with_meta(
                &output,
                &out,
                SaveOptions {
                    bit_depth: depth,
                    jpeg_quality: quality,
                    dpi: None,
                    ..Default::default()
                },
                &src.meta,
            )?;
            eprintln!(
                "{}×{}: load {:.0} ms, render {:.0} ms, save {:.0} ms → {}",
                src.image.w,
                src.image.h,
                (t1 - t0).as_secs_f64() * 1e3,
                (t2 - t1).as_secs_f64() * 1e3,
                t2.elapsed().as_secs_f64() * 1e3,
                output.display()
            );
        }
        Cmd::Sheet {
            input,
            output,
            tile,
            look,
        } => {
            let base = look.settings()?;
            let src = azo_io::load(&input)?.image.downscale_to(tile);
            let mut tiles = vec![src.clone()];
            for preset in ColorFilterPreset::ALL {
                let mut s = base.clone();
                s.color_filter = ColorFilter::with(preset, preset.strength());
                tiles.push(pipeline::render(&src, &s, &RenderCtx::default()));
            }
            save_jpeg_sheet(&output, &grid(&tiles, 4, 8))?;
            eprintln!(
                "wrote {} (row 1: original, Neutral, Red, Orange; row 2: Yellow, Green, Blue)",
                output.display()
            );
        }
        Cmd::Presets {
            input,
            output,
            presets,
            tile,
            crop,
        } => {
            let full = azo_io::load(&input)?.image;
            let full_w = full.w;
            let src = match crop {
                Some(c) => centre_crop(&full, c),
                None => full.downscale_to(tile),
            };
            // Grain and fine structure are sized for the full image, as in the preview.
            let scale_w = if crop.is_some() { src.w } else { full_w };
            drop(full);
            let mut tiles = vec![src.clone()];
            let mut names = vec!["original".to_string()];
            for q in &presets {
                let p = builtin::find(q).with_context(|| format!("unknown preset '{q}'"))?;
                let ctx = RenderCtx::proxy(src.w, scale_w);
                tiles.push(pipeline::render(&src, &p.settings(), &ctx));
                names.push(p.full_name());
            }
            save_jpeg_sheet(&output, &grid(&tiles, 4, 8))?;
            eprintln!("wrote {}: {}", output.display(), names.join(" | "));
        }
        Cmd::Films {
            input,
            output,
            tile,
            look,
        } => {
            let base = look.settings()?;
            let src = azo_io::load(&input)?.image.downscale_to(tile);
            let mut tiles = vec![src.clone()];
            for f in FILMS {
                let mut s = base.clone();
                s.film.select(f);
                tiles.push(render_like_gui(&src, &s));
            }
            save_jpeg_sheet(&output, &grid(&tiles, 4, 8))?;
            let names: Vec<&str> = FILMS.iter().map(|f| f.name).collect();
            eprintln!(
                "wrote {}: original | {}",
                output.display(),
                names.join(" | ")
            );
        }
        Cmd::Lite {
            input,
            output,
            look,
            params,
            depth,
            quality,
        } => {
            let mut p: lite::LiteParams = match &params {
                Some(j) => serde_json::from_str(j).context("cannot read --params")?,
                None => lite::LiteParams::default(),
            };
            if let Some(l) = look {
                p.look = l;
            }
            let src = azo_io::load(&input)?;
            let (w, h) = (src.image.w, src.image.h);
            // The plug-in receives the stored (encoded) values, so encode, render, decode.
            let mut buf: Vec<f32> = src
                .image
                .data
                .iter()
                .flat_map(|px| px.map(linear_to_srgb))
                .collect();
            let t = Instant::now();
            lite::render_tile(&mut buf, 3, true, &lite::Tile::whole(w, h), &p)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let mut out = ImageF32::new(w, h);
            for (px, c) in out.data.iter_mut().zip(buf.as_chunks::<3>().0) {
                *px = c.map(srgb_to_linear);
            }
            azo_io::save_with_meta(
                &output,
                &out,
                SaveOptions {
                    bit_depth: depth,
                    jpeg_quality: quality,
                    dpi: None,
                    ..Default::default()
                },
                &src.meta,
            )?;
            eprintln!("{w}×{h}: lite render {ms:.0} ms → {}", output.display());
        }
        Cmd::List => {
            println!("Presets:");
            for p in builtin::BUILTIN {
                println!("  {}", p.full_name());
            }
            println!("Films:");
            for f in FILMS {
                println!("  {:<10} {}", f.id, f.name);
            }
        }
        Cmd::Bench { megapixels, runs } => bench(megapixels, runs),
    }
    Ok(())
}
/// Lays out tiles of equal size in a grid with a white gap.
fn grid(tiles: &[ImageF32], cols: usize, gap: u32) -> ImageF32 {
    let (tw, th) = (tiles[0].w, tiles[0].h);
    let rows = tiles.len().div_ceil(cols);
    let w = cols as u32 * tw + (cols as u32 + 1) * gap;
    let h = rows as u32 * th + (rows as u32 + 1) * gap;
    let mut out = ImageF32::new(w, h);
    out.data.fill([1.0; 3]);
    for (k, t) in tiles.iter().enumerate() {
        let ox = gap + (k % cols) as u32 * (tw + gap);
        let oy = gap + (k / cols) as u32 * (th + gap);
        for y in 0..th {
            let dst = ((oy + y) * w + ox) as usize;
            let src = (y * tw) as usize;
            out.data[dst..dst + tw as usize].copy_from_slice(&t.data[src..src + tw as usize]);
        }
    }
    out
}

fn bench(megapixels: f32, runs: u32) {
    // 3:2 synthetic photo-like image with colour gradients and noise.
    let w = (megapixels * 1e6 * 1.5).sqrt() as u32;
    let h = (w as f32 / 1.5) as u32;
    let mut img = ImageF32::new(w, h);
    let mut seed = 12345u32;
    for (i, p) in img.data.iter_mut().enumerate() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let n = (seed >> 24) as f32 / 255.0 * 0.05;
        let x = (i as u32 % w) as f32 / w as f32;
        let y = (i as u32 / w) as f32 / h as f32;
        *p = [x * 0.9 + n, y * 0.8 + n, (1.0 - x) * 0.7 + n];
    }
    let t = Instant::now();
    let proxy = img.downscale_to(PROXY_LONG_EDGE);
    let t_proxy = t.elapsed();
    println!(
        "source {w}×{h} ({:.1} MP), proxy {}×{}, threads {}",
        (w * h) as f32 / 1e6,
        proxy.w,
        proxy.h,
        std::thread::available_parallelism().map_or(1, |n| n.get())
    );
    println!(
        "proxy creation (once per image): {:.0} ms",
        t_proxy.as_secs_f64() * 1e3
    );
    for (label, s) in [
        ("pilot look", Settings::pilot()),
        ("every tone tool on", every_tool_on()),
        ("every tool + finishing", every_tool_and_finishing()),
    ] {
        let mut times = Vec::new();
        let ctx = RenderCtx::proxy(proxy.w, img.w);
        for _ in 0..runs {
            let t = Instant::now();
            let (out, _) = pipeline::render_output(&proxy, &s, &ctx);
            let _display = out.to_display_bytes();
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
        times.sort_by(f64::total_cmp);
        // The editor renders this smaller proxy while a slider is being dragged.
        let small = img.downscale_to(DRAG_LONG_EDGE);
        let sctx = RenderCtx::proxy(small.w, img.w);
        let mut drag: Vec<f64> = (0..runs)
            .map(|_| {
                let t = Instant::now();
                let (out, _) = pipeline::render_output(&small, &s, &sctx);
                let _display = out.to_display_bytes();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        drag.sort_by(f64::total_cmp);
        // Dragging a tone slider: the editor reuses the cached colour conversion.
        let mut c = sctx.clone();
        let conv = pipeline::convert(&small, &s, &mut c);
        let mut tone_drag: Vec<f64> = (0..runs)
            .map(|_| {
                let t = Instant::now();
                let mut c2 = c.clone();
                let mut l = conv.clone();
                pipeline::tone(&mut l, &small, &s, &mut c2);
                let out = pipeline::finish(l, &small, &s, &c2);
                let _display = out.to_display_bytes();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        tone_drag.sort_by(f64::total_cmp);
        let fps = |v: &[f64]| 1000.0 / v[v.len() / 2];
        println!(
            "{label}: drag preview ({DRAG_LONG_EDGE} px) median {:.1} ms = {:.0} fps (film/colour sliders); {:.1} ms = {:.0} fps (other sliders, conversion cached)",
            drag[drag.len() / 2],
            fps(&drag),
            tone_drag[tone_drag.len() / 2],
            fps(&tone_drag)
        );
        let t = Instant::now();
        let _full = pipeline::render(&img, &s, &RenderCtx::default());
        let t_full = t.elapsed();
        println!(
            "{label}: proxy render median {:.1} ms (min {:.1}, max {:.1}, {runs} runs); full resolution {:.0} ms",
            times[times.len() / 2],
            times[0],
            times[times.len() - 1],
            t_full.as_secs_f64() * 1e3
        );
    }
}

/// Worst case for speed: every implemented tool active at a non-zero value.
fn every_tool_on() -> Settings {
    let mut s = Settings::pilot();
    s.film.select(&FILMS[4]);
    let b = &mut s.basic;
    b.brightness = 10.0;
    b.highlights = 10.0;
    b.midtones = 10.0;
    b.shadows = 10.0;
    b.dynamic_brightness = 20.0;
    b.soft_contrast = 20.0;
    b.amplify_whites = 20.0;
    b.amplify_blacks = 20.0;
    b.structure = 30.0;
    b.structure_highlights = 10.0;
    b.fine_structure = 20.0;
    b.protect_shadows = 20.0;
    b.protect_highlights = 20.0;
    s.selective_tones.present = true;
    s.selective_tones.blacks = 10.0;
    s.selective_tones.midtones = 10.0;
    s.haze.present = true;
    s.haze.intensity = 30.0;
    s
}

/// Worst case including Phase 3: grain (both), toning, vignette, burn edges and a border.
fn every_tool_and_finishing() -> Settings {
    let mut s = every_tool_on();
    s.film_grain.present = true;
    s.film_grain.profile_id = "classic_400".into();
    s.toning.present = true;
    s.toning.strength = 70.0;
    s.toning.silver_toning = 60.0;
    s.toning.paper_toning = 40.0;
    s.vignette.present = true;
    s.vignette.amount = -40.0;
    s.burn_edges.present = true;
    s.burn_edges.edges = [silverazo_core::settings::BurnEdge {
        strength: 40.0,
        size: 25.0,
        transition: 60.0,
    }; 4];
    s.borders.present = true;
    s.borders.border_id = "type_4".into();
    s
}

/// Square of `size` pixels (or less, for small images) from the centre of `img`.
fn centre_crop(img: &ImageF32, size: u32) -> ImageF32 {
    let (w, h) = (size.min(img.w), size.min(img.h));
    let (x0, y0) = ((img.w - w) / 2, (img.h - h) / 2);
    let mut out = ImageF32::new(w, h);
    for y in 0..h {
        let row = ((y0 + y) * img.w + x0) as usize;
        out.data[(y * w) as usize..((y + 1) * w) as usize]
            .copy_from_slice(&img.data[row..row + w as usize]);
    }
    out
}
