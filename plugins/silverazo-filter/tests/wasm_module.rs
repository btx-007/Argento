//! Tests on the real `silverazo_filter.wasm`, run in `wasmi` (the interpreter PhotoCraft uses) the way
//! PhotoCraft 0.24.6 runs it: a fresh instance per tile, pixels and parameters placed with `pc_alloc`,
//! `pc_filter` called once (see `docs/photocraft-api-findings.md`).
//!
//! The module is built by the test itself (`cargo build --target wasm32-unknown-unknown`, into
//! `target/plugin-test`), so `cargo test --workspace` checks exactly what would be installed.

use silverazo_core::lite::{self, LiteParams, Tile, OVERLAP};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use wasmi::{Config, Engine, Linker, Module, Store};

/// PhotoCraft's tile size (interior, without the border).
const TILE_W: usize = 1024;
const TILE_H: usize = 256;
/// PhotoCraft's instruction budget per call: 50 M plus 4,000 per sample (BUILD_PLAN §11.4). A sample is
/// one channel value: tiles of "013 Push Process" at ~4,650 instructions per pixel ran in PhotoCraft.
const BUDGET_BASE: u64 = 50_000_000;
const BUDGET_PER_SAMPLE: u64 = 4_000;
/// Our own speed guard, per pixel. The time limit (60 s for the whole image) is what really binds:
/// the slowest looks (~4,700) take ~35 s on a 26 MP photo with 12 cores (docs/tuning.md, Phase 9).
const SPEED_GUARD_PER_PIXEL: f64 = 6_000.0;

fn wasm_bytes() -> &'static [u8] {
    static WASM: OnceLock<Vec<u8>> = OnceLock::new();
    WASM.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let target_dir = root.join("target/plugin-test");
        let status = Command::new(env!("CARGO"))
            .current_dir(&root)
            .args([
                "build",
                "-p",
                "silverazo-filter",
                "--release",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
            ])
            .arg(&target_dir)
            .status()
            .expect("cargo runs");
        assert!(
            status.success(),
            "wasm build failed (is the wasm32-unknown-unknown target installed?)"
        );
        std::fs::read(target_dir.join("wasm32-unknown-unknown/release/silverazo_filter.wasm"))
            .expect("module built")
    })
}

struct Plugin {
    engine: Engine,
    module: Module,
}

struct Run {
    code: i32,
    pixels: Vec<f32>,
    fuel: u64,
}

fn plugin() -> Plugin {
    let mut config = Config::default();
    config.consume_fuel(true);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, wasm_bytes()).expect("valid module");
    Plugin { engine, module }
}

impl Plugin {
    /// Calls `pc_filter` on one tile in a fresh instance, as PhotoCraft does.
    fn filter(
        &self,
        pixels: &[f32],
        w: usize,
        h: usize,
        channels: usize,
        format: i32,
        params: &str,
    ) -> Run {
        let mut store = Store::new(&self.engine, ());
        store.set_fuel(u64::MAX / 2).unwrap();
        let start = store.get_fuel().unwrap();
        let inst = Linker::<()>::new(&self.engine)
            .instantiate_and_start(&mut store, &self.module)
            .unwrap();
        let memory = inst.get_memory(&store, "memory").unwrap();
        let alloc = inst.get_typed_func::<i32, i32>(&store, "pc_alloc").unwrap();
        let filter = inst
            .get_typed_func::<(i32, i32, i32, i32, i32, i32, i32, i32), i32>(&store, "pc_filter")
            .unwrap();
        let bytes: Vec<u8> = pixels.iter().flat_map(|v| v.to_le_bytes()).collect();
        let buf = alloc.call(&mut store, bytes.len() as i32).unwrap();
        let par = alloc.call(&mut store, params.len() as i32).unwrap();
        assert!(buf != 0 && par != 0);
        memory.write(&mut store, buf as usize, &bytes).unwrap();
        memory
            .write(&mut store, par as usize, params.as_bytes())
            .unwrap();
        let code = filter
            .call(
                &mut store,
                (
                    buf,
                    bytes.len() as i32,
                    w as i32,
                    h as i32,
                    channels as i32,
                    format,
                    par,
                    params.len() as i32,
                ),
            )
            .unwrap();
        let mut out = vec![0u8; bytes.len()];
        memory.read(&store, buf as usize, &mut out).unwrap();
        let pixels = out
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        Run {
            code,
            pixels,
            fuel: start - store.get_fuel().unwrap(),
        }
    }

    fn manifest(&self) -> String {
        let mut store = Store::new(&self.engine, ());
        store.set_fuel(u64::MAX / 2).unwrap();
        let inst = Linker::<()>::new(&self.engine)
            .instantiate_and_start(&mut store, &self.module)
            .unwrap();
        let abi = inst
            .get_typed_func::<(), i32>(&store, "pc_abi_version")
            .unwrap()
            .call(&mut store, ())
            .unwrap();
        assert_eq!(abi, 1);
        let m = inst
            .get_typed_func::<(), i64>(&store, "pc_manifest")
            .unwrap()
            .call(&mut store, ())
            .unwrap();
        let (len, ptr) = ((m >> 32) as usize, (m & 0xffff_ffff) as usize);
        let mut b = vec![0u8; len];
        inst.get_memory(&store, "memory")
            .unwrap()
            .read(&store, ptr, &mut b)
            .unwrap();
        String::from_utf8(b).unwrap()
    }
}

/// An 8-bit-like RGBA picture (values k/255) with colour, gradients and texture.
fn picture(w: usize, h: usize) -> Vec<f32> {
    let mut v = vec![0.0f32; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let tex = if (x / 2 + y / 3) % 2 == 0 {
                20.0
            } else {
                -20.0
            };
            let q = |f: f32| (f.clamp(0.0, 255.0)).round() / 255.0;
            v[i] = q(x as f32 / w as f32 * 255.0 + tex);
            v[i + 1] = q(y as f32 / h as f32 * 200.0 + 25.0 - tex);
            v[i + 2] = q(128.0 + 100.0 * ((x + 2 * y) as f32 * 0.05).sin());
            v[i + 3] = 1.0;
        }
    }
    v
}

const RGBA8: i32 = 8 | 1 << 8 | 3 << 16;

fn params_json(look: &str, tile: &Tile) -> String {
    format!(
        r#"{{"_image":{{"alpha":true,"canvasHeight":{},"canvasWidth":{},"channels":4,"depth":8,"height":{},"mode":"rgb","overlap":{},"width":{},"x":{},"y":{}}},"look":"{look}","strength":100.0,"color_filter":"Look","brightness":0.0,"contrast":0.0,"structure":0.0,"grain":"Look","toning":"Look","vignette":0.0}}"#,
        tile.canvas_height,
        tile.canvas_width,
        tile.height,
        tile.overlap,
        tile.width,
        tile.x,
        tile.y
    )
}

/// Runs the module over a `w × h` picture in PhotoCraft's tiles; returns the result and the largest
/// instruction count of one tile divided by that tile's pixel count.
fn run_tiled(p: &Plugin, img: &[f32], w: usize, h: usize, look: &str) -> (Vec<f32>, f64) {
    let ov = OVERLAP as usize;
    let mut out = img.to_vec();
    let mut worst = 0.0f64;
    for ty in (0..h).step_by(TILE_H) {
        for tx in (0..w).step_by(TILE_W) {
            let (x, y) = (tx as i64 - ov as i64, ty as i64 - ov as i64);
            let (bw, bh) = (TILE_W.min(w - tx) + 2 * ov, TILE_H.min(h - ty) + 2 * ov);
            // Outside the canvas PhotoCraft passes something; the plug-in must not depend on it.
            let mut buf = vec![0.7f32; bw * bh * 4];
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
                overlap: OVERLAP,
            };
            let r = p.filter(&buf, bw, bh, 4, RGBA8, &params_json(look, &tile));
            assert_eq!(r.code, 0, "{look}: pc_filter failed");
            let pixels = (bw * bh) as u64;
            assert!(
                r.fuel <= BUDGET_BASE + BUDGET_PER_SAMPLE * pixels * 4,
                "{look}: {} instructions for {pixels} pixels",
                r.fuel
            );
            let per_px = r.fuel as f64 / pixels as f64;
            assert!(
                per_px <= SPEED_GUARD_PER_PIXEL,
                "{look}: {per_px:.0} instructions per pixel"
            );
            worst = worst.max(per_px);
            for j in ov..bh - ov {
                for i in ov..bw - ov {
                    let d = ((ty + j - ov) * w + tx + i - ov) * 4;
                    out[d..d + 4].copy_from_slice(&r.pixels[(j * bw + i) * 4..][..4]);
                }
            }
        }
    }
    (out, worst)
}

#[test]
fn module_has_no_imports_and_the_abi_exports() {
    let p = plugin();
    assert_eq!(
        p.module.imports().len(),
        0,
        "PhotoCraft plug-ins get no host imports"
    );
    let exports: Vec<&str> = p.module.exports().map(|e| e.name()).collect();
    for name in [
        "memory",
        "pc_abi_version",
        "pc_manifest",
        "pc_alloc",
        "pc_filter",
    ] {
        assert!(
            exports.contains(&name),
            "missing export {name}: {exports:?}"
        );
    }
}

#[test]
fn manifest_from_the_module() {
    let m = plugin().manifest();
    assert_eq!(m, silverazo_filter::manifest());
    assert!(m.len() <= 64 * 1024);
}

#[test]
fn tiles_match_the_cli_lite_render() {
    // Wider than one tile and taller than two, so tiles meet in both directions.
    let (w, h) = (1300usize, 600usize);
    let img = picture(w, h);
    let p = plugin();
    for look in [
        "027 Glowing Skin",
        "018 Antique Plate 1",
        "014 Push Process (N+2)",
    ] {
        let (tiled, per_px) = run_tiled(&p, &img, w, h, look);
        let mut whole = img.clone();
        let params = LiteParams {
            look: look.to_string(),
            ..LiteParams::default()
        };
        lite::render_tile(
            &mut whole,
            4,
            true,
            &Tile::whole(w as u32, h as u32),
            &params,
        )
        .unwrap();
        let d = whole
            .iter()
            .zip(&tiled)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        println!(
            "{look}: max difference {:.5} ({:.2}/255), {per_px:.0} instructions per pixel",
            d,
            d * 255.0
        );
        assert!(
            d < 1.0 / 255.0,
            "{look}: plug-in differs from the CLI by {d}"
        );
    }
}

/// Cost of single features, for tuning: `cargo test -p silverazo-filter --release -- --ignored --nocapture`.
#[test]
#[ignore]
fn profile_cost() {
    let (w, h) = (512usize, 256usize);
    let img = picture(w, h);
    let p = plugin();
    let tile = Tile::whole(w as u32, h as u32);
    let base = params_json("000 Neutral", &tile);
    for (label, from, to) in [
        ("neutral", "", ""),
        ("contrast", r#""contrast":0.0"#, r#""contrast":30.0"#),
        ("structure", r#""structure":0.0"#, r#""structure":30.0"#),
        (
            "filter red",
            r#""color_filter":"Look""#,
            r#""color_filter":"Red""#,
        ),
        ("grain", r#""grain":"Look""#, r#""grain":"Classic 400""#),
        ("toning", r#""toning":"Look""#, r#""toning":"Sepia 1""#),
        ("vignette", r#""vignette":0.0"#, r#""vignette":-40.0"#),
    ] {
        let params = if from.is_empty() {
            base.clone()
        } else {
            assert!(base.contains(from));
            base.replace(from, to)
        };
        let r = p.filter(&img, w, h, 4, RGBA8, &params);
        assert_eq!(r.code, 0);
        println!(
            "{label:>10}: {:6.0} instructions per pixel",
            r.fuel as f64 / (w * h) as f64
        );
    }
    let mut all: Vec<(f64, String)> = lite::look_choices()
        .into_iter()
        .map(|look| {
            let r = p.filter(&img, w, h, 4, RGBA8, &params_json(&look, &tile));
            assert_eq!(r.code, 0);
            (r.fuel as f64 / (w * h) as f64, look)
        })
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mean = all.iter().map(|a| a.0).sum::<f64>() / all.len() as f64;
    println!("all 64 looks: mean {mean:.0} instructions per pixel; most expensive:");
    for (cost, look) in all.iter().take(8) {
        println!("  {look}: {cost:.0}");
    }
}

#[test]
fn gray_and_unsupported_modes() {
    let p = plugin();
    let tile = Tile::whole(3, 2);
    let params = params_json("005 Low Contrast", &tile);
    let gray = [
        0.1f32, 1.0, 0.2, 1.0, 0.5, 1.0, 0.9, 1.0, 0.95, 1.0, 0.0, 1.0,
    ];
    let r = p.filter(&gray, 3, 2, 2, 8 | 1 << 8 | 1 << 16, &params);
    assert_eq!(r.code, 0);
    assert!(r.pixels[0] > 0.1 && r.pixels[6] < 0.9, "{:?}", r.pixels);
    assert!(
        r.pixels.iter().skip(1).step_by(2).all(|&a| a == 1.0),
        "alpha kept"
    );
    let lab = p.filter(&gray, 3, 2, 2, 8 | 5 << 16, &params);
    assert_eq!(lab.code, silverazo_filter::ERR_MODE);
}

/// The Dodge & Burn slider adds two blurs and one exponential per pixel: it must stay well inside the
/// speed guard on top of a look.
#[test]
fn dodge_burn_slider_cost() {
    let (w, h) = (512usize, 256usize);
    let img = picture(w, h);
    let tile = Tile::whole(w as u32, h as u32);
    let p = plugin();
    let cost = |params: &str| {
        let r = p.filter(&img, w, h, 4, RGBA8, params);
        assert_eq!(r.code, 0, "{params}");
        r.fuel as f64 / (w * h) as f64
    };
    let base = params_json("000 Neutral", &tile);
    let with = base.replacen(
        "\"vignette\":0.0}",
        "\"vignette\":0.0,\"dodge_burn\":70.0}",
        1,
    );
    assert_ne!(base, with);
    let (a, b) = (cost(&base), cost(&with));
    println!("neutral {a:.0}, with dodge & burn {b:.0} instructions per pixel");
    assert!(b - a < 3_000.0, "dodge & burn costs {:.0} per pixel", b - a);
}
