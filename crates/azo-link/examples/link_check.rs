//! Phase 8 acceptance run against a real PhotoCraft (BUILD_PLAN §12):
//!
//! `cargo run --release -p azo-link --example link_check`
//!
//! 1. Starts a linked PhotoCraft (`--new-instance`, so a PhotoCraft the user has open is not touched).
//! 2. For an 8-bit and a 16-bit 24-megapixel test image: opens it in PhotoCraft, then times the fetch the
//!    way Silverazo does it (export + load + preview proxy; target ≤ 3 s), sends a result back and checks
//!    that exactly one layer named "Silverazo B&W" and one history step were added, and that one undo
//!    removes it. Then closes the test document without saving.
//!
//! Prints the PhotoCraft process id at the start so the caller can stop exactly that process afterwards.
//! Note: the drop step briefly moves the mouse pointer onto PhotoCraft's canvas and back.

use anyhow::{ensure, Context, Result};
use azo_core::ImageF32;
use azo_link::client::{self, PcClient};
use azo_link::SILVERAZO;
use serde_json::json;
const LAYER_NAME: &str = SILVERAZO.layer_name;
use azo_link::launch;
use azo_link::LinkConfig;
use std::time::Instant;

fn main() -> Result<()> {
    let mut cfg = LinkConfig::load();
    let started = launch::start_linked(&mut cfg)?;
    println!("linked PhotoCraft: {started:?} on port {}", cfg.port);
    let mut c = PcClient::connect(&cfg)?;
    let app = c.call("app.version", json!({})).ok();
    println!("app.version: {app:?}");

    for depth in [8u8, 16] {
        println!("\n=== {depth}-bit, 6000×4000 ===");
        let src = test_image(6000, 4000);
        let path = cfg
            .exchange_dir
            .join(format!("silverazo_check_{depth}.tif"));
        azo_io::save(
            &path,
            &src,
            azo_io::SaveOptions {
                bit_depth: depth,
                dpi: Some(300.0),
                ..Default::default()
            },
        )?;
        c.call("app.open", json!({ "path": path.to_string_lossy() }))
            .context("app.open")?;
        let doc = c.exec("document.inspect", json!({}))?;
        println!(
            "opened: {} {}×{} depth {}",
            doc["name"], doc["width"], doc["height"], doc["depth"]
        );
        let history_before = history_len(&doc["history"]);

        // Fetch, as Silverazo does after Ctrl+Alt+A.
        let t = Instant::now();
        let f = client::fetch_active(&cfg, &SILVERAZO)?;
        let t_export = t.elapsed();
        let loaded = azo_io::load(&f.path)?;
        let proxy = loaded.image.downscale_to(1600);
        let t_total = t.elapsed();
        println!(
            "fetch: export {:.2} s, total with load + proxy {:.2} s (target ≤ 3 s) → {}",
            t_export.as_secs_f64(),
            t_total.as_secs_f64(),
            if t_total.as_secs_f64() <= 3.0 {
                "OK"
            } else {
                "TOO SLOW"
            }
        );
        println!(
            "fetched: depth {} → loaded as {}-bit, {}×{}, proxy {}×{}",
            f.depth, loaded.bit_depth, loaded.image.w, loaded.image.h, proxy.w, proxy.h
        );

        // Apply: a grey result written the way the app writes it.
        let mut out = loaded.image.clone();
        for p in out.data.iter_mut() {
            let y = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
            *p = [y, y, y];
        }
        let rp = client::result_path(&cfg, &SILVERAZO);
        azo_io::save(
            &rp,
            &out,
            azo_io::SaveOptions {
                bit_depth: if f.depth >= 16 { 16 } else { 8 },
                dpi: Some(f.dpi),
                ..Default::default()
            },
        )?;
        let layers_before = layer_names(&mut c)?;
        let t = Instant::now();
        client::send_back(&cfg, &rp, &f)?;
        println!("apply: {:.2} s", t.elapsed().as_secs_f64());
        let layers_after = layer_names(&mut c)?;
        let doc = c.exec("document.inspect", json!({}))?;
        let history_after = history_len(&doc["history"]);
        println!("layers {layers_before:?} → {layers_after:?}");
        println!(
            "active layer {}, history {history_before} → {history_after}, depth {}",
            doc["activeLayer"], doc["depth"]
        );
        ensure!(
            layers_after.len() == layers_before.len() + 1
                && layers_after.iter().any(|n| n == LAYER_NAME),
            "expected one new layer named {LAYER_NAME}"
        );
        ensure!(
            history_after == history_before + 1,
            "expected one history step"
        );

        c.exec("history.undo", json!({}))?;
        let undone = layer_names(&mut c)?;
        println!("after one undo: {undone:?}");
        ensure!(undone == layers_before, "one undo should remove the layer");

        // Close the test document without saving.
        let s = c.session()?;
        let idx = s["active"].clone();
        c.exec("file.close", json!({ "document": idx, "save": "discard" }))?;
        let _ = std::fs::remove_file(&path);
    }
    println!("\nALL OK");
    Ok(())
}

fn layer_names(c: &mut PcClient) -> Result<Vec<String>> {
    let l = c.exec("layer.list", json!({ "flat": true }))?;
    Ok(l["layers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| x["name"].as_str().unwrap_or("").to_string())
        .collect())
}

/// A colourful, detailed test picture (gradients plus fine stripes), so compression has real work.
fn test_image(w: u32, h: u32) -> ImageF32 {
    let mut img = ImageF32::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let stripe = ((x / 3 + y / 5) % 2) as f32 * 0.08;
            img.data[(y * w + x) as usize] = [
                (fx * 0.9 + stripe).min(1.0),
                (fy * 0.8 + stripe).min(1.0),
                ((1.0 - fx) * fy + stripe).min(1.0),
            ];
        }
    }
    img
}

/// `document.inspect` → `history`: a list of steps or a count, depending on the version.
fn history_len(v: &serde_json::Value) -> usize {
    v.as_array()
        .map(Vec::len)
        .or_else(|| v.as_u64().map(|n| n as usize))
        .or_else(|| v["steps"].as_array().map(Vec::len))
        .or_else(|| v["count"].as_u64().map(|n| n as usize))
        .unwrap_or(0)
}
