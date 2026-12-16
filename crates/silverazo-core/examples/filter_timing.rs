//! Times the building blocks on a preview-sized image (1600×1067).
//! `cargo run --release -p silverazo-core --example filter_timing`

use silverazo_core::blur::{
    box_mean, gaussian_blur, gaussian_blur_exact, guided_filter, guided_filter_exact, min_filter,
    transpose,
};
use silverazo_core::filters::haze;
use silverazo_core::{GrayF32, ImageF32};
use std::time::Instant;

fn time<T>(label: &str, runs: u32, mut f: impl FnMut() -> T) {
    let _ = f();
    let t = Instant::now();
    for _ in 0..runs {
        std::hint::black_box(f());
    }
    println!(
        "{label:<32} {:7.2} ms",
        t.elapsed().as_secs_f64() * 1e3 / runs as f64
    );
}

fn main() {
    let (w, h) = (1600u32, 1067u32);
    let mut g = GrayF32::new(w, h);
    let mut img = ImageF32::new(w, h);
    for (i, v) in g.data.iter_mut().enumerate() {
        *v = ((i * 7919) % 1000) as f32 / 1000.0;
        img.data[i] = [*v, 1.0 - *v, 0.5 * *v];
    }
    let s = w.min(h) as f32;
    time("transpose", 20, || {
        transpose(&g.data, w as usize, h as usize)
    });
    time("box_mean r=21", 20, || box_mean(&g, 21));
    time("gaussian σ=6.4 (0.6 %)", 20, || {
        gaussian_blur(&g, 0.006 * s)
    });
    time("gaussian σ=42.7 (4 %)", 20, || gaussian_blur(&g, 0.04 * s));
    time("gaussian σ=42.7 exact", 20, || {
        gaussian_blur_exact(&g, 0.04 * s)
    });
    time("guided r=21 exact", 10, || {
        guided_filter_exact(&g, &g, 21, 0.01)
    });
    time("min_filter r=7", 20, || min_filter(&g, 7));
    time("guided r=21 (fast)", 10, || guided_filter(&g, &g, 21, 0.01));
    time("haze light", 5, || haze::atmospheric_light(&img));
    time("haze apply (light given)", 5, || {
        haze::apply(&img, 0.3, Some(0.8), None)
    });
    // Finishing tools.
    use silverazo_core::filters::{borders, burn, grain, toning, vignette, Canvas, Target};
    use silverazo_core::presets::borders::border_type;
    use silverazo_core::settings::{BurnEdge, Toning};
    let cv = Canvas::whole(w, h);
    time("grain noise σ=0 (white)", 5, || {
        grain::noise_field(w, h, &cv, 1.0, 0.0, 1)
    });
    time("grain noise σ=1", 5, || {
        grain::noise_field(w, h, &cv, 1.0, 1.0, 1)
    });
    time("grain noise σ=4", 5, || {
        grain::noise_field(w, h, &cv, 1.0, 4.0, 1)
    });
    let tp = toning::ToningParams::from_settings(&Toning {
        strength: 70.0,
        silver_toning: 60.0,
        paper_toning: 40.0,
        ..Toning::default()
    });
    time("toning", 5, || toning::apply(&g, &tp));
    let vp = vignette::VignetteParams {
        amount: -0.4,
        shape: 0.0,
        size: 50.0,
        center: [0.5, 0.5],
    };
    time("vignette gray", 5, || {
        let mut x = g.clone();
        vignette::apply(&mut Target::Gray(&mut x), &vp, &cv);
        x
    });
    time("vignette rgb", 5, || {
        let mut x = img.clone();
        vignette::apply(&mut Target::Rgb(&mut x), &vp, &cv);
        x
    });
    let edges = [BurnEdge {
        strength: 40.0,
        size: 25.0,
        transition: 60.0,
    }; 4];
    time("burn rgb", 5, || {
        let mut x = img.clone();
        burn::apply(&mut Target::Rgb(&mut x), &edges, &cv);
        x
    });
    let (n, kind) = border_type("type_4").unwrap();
    let bp = borders::BorderParams {
        kind: *kind,
        type_number: n as u32,
        size: 20.0,
        spread: 25.0,
        style: 50.0,
        seed: 0,
        colour: None,
    };
    time("border rgb", 5, || {
        let mut x = img.clone();
        borders::apply(&mut Target::Rgb(&mut x), &bp, &cv);
        x
    });
    time("clone rgb (baseline)", 5, || img.clone());
}
