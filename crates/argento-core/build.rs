//! Generates lookup tables for functions the per-pixel code calls often (see `src/tables.rs`).
//! Computed in f64 here, so the tables are exact to f32 rounding at their sample points.

use std::fmt::Write as _;

/// Steps of the sRGB tables over 0..1 (decode: by value; encode: by square root of the value).
const SRGB_STEPS: usize = 4096;
/// Cosine table: degrees 0..360 in quarter degrees.
const COS_STEPS: usize = 1440;
/// tanh table over −TANH_MAX..TANH_MAX.
const TANH_STEPS: usize = 4096;
const TANH_MAX: f64 = 9.0;

fn decode(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn table(out: &mut String, name: &str, n: usize, f: impl Fn(usize) -> f64) {
    writeln!(out, "pub(crate) static {name}: [f32; {}] = [", n + 1).unwrap();
    for i in 0..=n {
        writeln!(out, "    {:?},", f(i) as f32).unwrap();
    }
    out.push_str("];\n");
}

fn main() {
    let mut s = String::new();
    writeln!(s, "pub(crate) const SRGB_STEPS: usize = {SRGB_STEPS};").unwrap();
    writeln!(s, "pub(crate) const COS_STEPS: usize = {COS_STEPS};").unwrap();
    writeln!(s, "pub(crate) const TANH_STEPS: usize = {TANH_STEPS};").unwrap();
    writeln!(s, "pub(crate) const TANH_MAX: f32 = {TANH_MAX:?};").unwrap();
    table(&mut s, "SRGB_DECODE", SRGB_STEPS, |i| {
        decode(i as f64 / SRGB_STEPS as f64)
    });
    table(&mut s, "SRGB_ENCODE_SQRT", SRGB_STEPS, |i| {
        let u = i as f64 / SRGB_STEPS as f64;
        encode(u * u)
    });
    table(&mut s, "COS_DEG", COS_STEPS, |i| {
        (i as f64 * 360.0 / COS_STEPS as f64).to_radians().cos()
    });
    table(&mut s, "TANH", TANH_STEPS, |i| {
        (-TANH_MAX + 2.0 * TANH_MAX * i as f64 / TANH_STEPS as f64).tanh()
    });
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("tables.rs");
    std::fs::write(out, s).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
