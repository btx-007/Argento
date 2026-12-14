//! Development probe: runs the AI masks on a photo and writes overlays, with timings.
//!
//! `cargo run --release -p silverazo-ai --example ai_probe -- <models dir> <photo> <out prefix> [x,y ...]`
//! Points are fractions of the image (0..1); each point gives one Object and one Area mask.

use std::time::Instant;

use anyhow::{Context, Result};
use silverazo_ai::{DepthEstimator, Map, Pick, Prompt, Rgb8, Segmenter};

fn overlay(rgb: &image::RgbImage, m: &Map, out: &str) -> Result<()> {
    let mut o = rgb.clone();
    for (p, &w) in o.pixels_mut().zip(&m.data) {
        // Selected: unchanged; not selected: darkened and tinted.
        let k = 0.25 + 0.75 * w;
        p.0 = [
            (p.0[0] as f32 * k + 120.0 * (1.0 - w)) as u8,
            (p.0[1] as f32 * k) as u8,
            (p.0[2] as f32 * k) as u8,
        ];
    }
    image::DynamicImage::ImageRgb8(o)
        .resize(1200, 1200, image::imageops::FilterType::Triangle)
        .save(out)?;
    Ok(())
}

fn gray(m: &Map, out: &str) -> Result<()> {
    let g = image::GrayImage::from_raw(
        m.width as u32,
        m.height as u32,
        m.data.iter().map(|v| (v * 255.0) as u8).collect(),
    )
    .context("size")?;
    image::DynamicImage::ImageLuma8(g)
        .resize(1200, 1200, image::imageops::FilterType::Triangle)
        .save(out)?;
    Ok(())
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (models, photo, prefix) = (&a[0], &a[1], &a[2]);
    let img = image::open(photo)?.to_rgb8();
    let rgb = Rgb8 {
        width: img.width() as usize,
        height: img.height() as usize,
        data: img.as_raw(),
    };
    println!("photo {}x{}", rgb.width, rgb.height);

    let t = Instant::now();
    let depth = DepthEstimator::load(
        &std::path::Path::new(models).join("depth_anything_v2_vits.safetensors"),
    )?;
    println!("depth model loaded in {:.2?}", t.elapsed());
    let t = Instant::now();
    let d = depth.estimate(rgb)?;
    println!("depth map in {:.2?}", t.elapsed());
    gray(&d, &format!("{prefix}_depth.jpg"))?;
    drop(depth);

    let t = Instant::now();
    let sam =
        Segmenter::load(&std::path::Path::new(models).join("mobile_sam-tiny-vitt.safetensors"))?;
    println!("segment model loaded in {:.2?}", t.elapsed());
    let t = Instant::now();
    let e = sam.embed(rgb)?;
    println!("image encoded in {:.2?}", t.elapsed());
    for (i, pt) in a[3..].iter().enumerate() {
        let (x, y) = pt.split_once(',').context("x,y")?;
        let p = Prompt {
            x: x.parse()?,
            y: y.parse()?,
            include: true,
        };
        for (pick, name) in [(Pick::Object, "object"), (Pick::Area, "area")] {
            let t = Instant::now();
            let m = sam.mask(&e, &[p], pick)?;
            println!("point {i} ({pt}) {name} mask in {:.2?}", t.elapsed());
            overlay(&img, &m, &format!("{prefix}_p{i}_{name}.jpg"))?;
        }
    }
    Ok(())
}
