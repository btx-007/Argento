//! Golden test for the shared-crate split (Colorazo BUILD_PLAN §12, phase 0).
//!
//! Renders every built-in preset plus five local-adjustment cases on three synthetic test images and
//! compares a hash of the exact output bits with `tests/golden_hashes.txt`. Moving code into the shared
//! `azo-*` crates must not change a single bit.
//!
//! To record new hashes (only after a deliberate change of the look): run with `GOLDEN_UPDATE=1`.

use silverazo_core::image::ImageF32;
use silverazo_core::pipeline::{render, render_via_proxy, RenderCtx};
use silverazo_core::presets::builtin::BUILTIN;
use silverazo_core::settings::{LocalAdj, LocalShape, Settings};
use std::fmt::Write as _;

/// Deterministic test images: a colour sweep, a portrait-like soft image, and a hard-edged chart.
fn images() -> Vec<(&'static str, ImageF32)> {
    let mut out = Vec::new();
    // 1: hue × lightness sweep with a gray ramp at the bottom.
    let (w, h) = (96u32, 64u32);
    let mut a = ImageF32::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / (w - 1) as f32;
            let fy = y as f32 / (h - 1) as f32;
            let px = if y >= h - 8 {
                [fx; 3]
            } else {
                let hue = fx * 6.0;
                let c = |o: f32| {
                    let d = ((hue - o).rem_euclid(6.0) - 3.0).abs();
                    (d - 1.0).clamp(0.0, 1.0)
                };
                [c(0.0), c(2.0), c(4.0)]
                    .map(|v| (v * (1.0 - fy) + fy * 0.5) * (0.2 + 0.8 * (1.0 - fy)))
            };
            a.data[(y * w + x) as usize] = px;
        }
    }
    out.push(("sweep", a));
    // 2: soft blobs (skin / sky / foliage tones), portrait orientation.
    let (w, h) = (60u32, 90u32);
    let mut b = ImageF32::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let blob = |cx: f32, cy: f32, r: f32| {
                let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
                (1.0 - d / r).clamp(0.0, 1.0)
            };
            let sky = [0.25, 0.45, 0.85];
            let skin = [0.8, 0.5, 0.35];
            let leaf = [0.15, 0.45, 0.1];
            let (s, k, l) = (1.0 - fy, blob(0.5, 0.45, 0.35), blob(0.2, 0.85, 0.3));
            let mut p = [0.0f32; 3];
            for i in 0..3 {
                p[i] = (sky[i] * s * 0.6 + skin[i] * k + leaf[i] * l + 0.03).min(1.0);
            }
            b.data[(y * w + x) as usize] = p;
        }
    }
    out.push(("portrait", b));
    // 3: hard-edged chart with pseudo-random patches (tests structure, borders, edges).
    let (w, h) = (80u32, 80u32);
    let mut c = ImageF32::new(w, h);
    let mut seed = 12345u32;
    let mut patches = [[0.0f32; 3]; 64];
    for p in patches.iter_mut() {
        for v in p.iter_mut() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *v = (seed >> 8) as f32 / (1u32 << 24) as f32;
        }
    }
    for y in 0..h {
        for x in 0..w {
            c.data[(y * w + x) as usize] = patches[((y / 10) * 8 + x / 10) as usize];
        }
    }
    out.push(("chart", c));
    out
}

/// FNV-1a over the exact f32 bits.
fn hash(img: &ImageF32) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |b: u32| {
        for byte in b.to_le_bytes() {
            h ^= byte as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(img.w);
    feed(img.h);
    for p in &img.data {
        for v in p {
            feed(v.to_bits());
        }
    }
    h
}

fn local_cases() -> Vec<(&'static str, Settings)> {
    let base = BUILTIN[1].settings();
    let with = |adjs: Vec<LocalAdj>| {
        let mut s = base.clone();
        s.local.present = true;
        s.local.list = adjs;
        s
    };
    let mut point = LocalAdj::new("p".into(), LocalShape::point([0.4, 0.5]));
    point.values.brightness = 40.0;
    point.values.structure = 30.0;
    let mut neutral = LocalAdj::new("n".into(), LocalShape::point([0.6, 0.4]));
    neutral.neutral = true;
    neutral.values.contrast = -50.0;
    let mut line = LocalAdj::new(
        "l".into(),
        LocalShape::Line {
            center: [0.5, 0.3],
            handle: [0.5, 0.6],
        },
    );
    line.values.brightness = -60.0;
    let mut poly = LocalAdj::new(
        "g".into(),
        LocalShape::Polygon {
            points: vec![[0.1, 0.1], [0.7, 0.2], [0.5, 0.8]],
            feather: 30.0,
        },
    );
    poly.values.colorize = 80.0;
    poly.values.contrast = 25.0;
    let mut lum = LocalAdj::new(
        "m".into(),
        LocalShape::Luminosity {
            trap: [0.0, 0.1, 0.4, 0.6],
            chain: false,
        },
    );
    lum.values.st_shadows = 50.0;
    let mut col = LocalAdj::new(
        "c".into(),
        LocalShape::Color {
            trap: [180.0, 200.0, 240.0, 260.0],
            chain: false,
        },
    );
    col.values.brightness = -40.0;
    col.invert = true;
    vec![
        ("local_point", with(vec![point.clone()])),
        ("local_point_neutral", with(vec![point, neutral])),
        ("local_line", with(vec![line])),
        ("local_polygon_colorize", with(vec![poly])),
        ("local_lum_color", with(vec![lum, col])),
    ]
}

#[test]
fn golden_hashes_unchanged() {
    let mut report = String::new();
    let imgs = images();
    let mut cases: Vec<(String, Settings)> = BUILTIN
        .iter()
        .map(|p| (p.full_name(), p.settings()))
        .collect();
    cases.extend(local_cases().into_iter().map(|(n, s)| (n.to_string(), s)));
    for (iname, img) in &imgs {
        for (cname, s) in &cases {
            let out = render(img, s, &RenderCtx::default());
            writeln!(report, "{iname} | {cname} | {:016x}", hash(&out)).unwrap();
        }
        // Proxy + full-resolution path (measurements carried over).
        let s = &cases[5].1;
        let out = render_via_proxy(img, s, 40);
        writeln!(
            report,
            "{iname} | proxy {} | {:016x}",
            cases[5].0,
            hash(&out)
        )
        .unwrap();
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden_hashes.txt");
    if std::env::var_os("GOLDEN_UPDATE").is_some() || !std::path::Path::new(path).exists() {
        std::fs::write(path, &report).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    if want != report {
        let diff: Vec<_> = want
            .lines()
            .zip(report.lines())
            .filter(|(a, b)| a != b)
            .map(|(a, b)| format!("  want {a}\n  got  {b}"))
            .take(20)
            .collect();
        panic!(
            "golden hashes changed ({} lines differ):\n{}",
            diff.len(),
            diff.join("\n")
        );
    }
}
