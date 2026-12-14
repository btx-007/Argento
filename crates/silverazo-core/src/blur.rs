//! Spatial filters on gray images (BUILD_PLAN §3).
//!
//! * [`gaussian_blur`]: three box-blur passes per axis with box sizes from σ (Kovesi), O(n) per pixel.
//! * [`box_mean`]: exact mean over a (2r+1)² window.
//! * [`min_filter`]: minimum over a (2r+1)² window, van Herk / Gil-Werman (3 comparisons per pixel).
//! * [`guided_filter`]: edge-aware smoothing (He et al.), used for edge-aware base layers.
//!
//! All filters are separable: rows are processed in parallel, then the image is transposed and the
//! rows are processed again. At the image border, samples are clamped to the nearest edge pixel
//! (the min filter ignores samples outside the image instead).
//!
//! Radii given in "% of the short side" are turned into pixels with [`radius_px`], so the proxy and the
//! full-resolution render look the same (§3).

use crate::image::GrayF32;
use crate::math::{floorf, roundf, sqrtf};
use crate::par;
use alloc::vec;
use alloc::vec::Vec;

/// A radius given as a percentage of the short image side → pixels (`r% · min(w, h) / 100`).
pub fn radius_px(percent: f32, w: u32, h: u32) -> f32 {
    percent * w.min(h) as f32 / 100.0
}

/// Transposes a `w × h` row-major buffer into `h × w`.
pub fn transpose(src: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; src.len()];
    // out has `h` columns and `w` rows: out[x * h + y] = src[y * w + x].
    par::for_each_row_mut(&mut out, h, |x, row| {
        for (y, v) in row.iter_mut().enumerate() {
            *v = src[y * w + x];
        }
    });
    out
}

/// Runs `f` on every row, then on every column (via transposition).
fn separable<F>(img: &mut GrayF32, f: F)
where
    F: Fn(&mut [f32], &mut Vec<f32>) + Sync + Send,
{
    let (w, h) = (img.w as usize, img.h as usize);
    if w == 0 || h == 0 {
        return;
    }
    let pass = |data: &mut [f32], width: usize| {
        par::for_each_row_mut(data, width, |_, row| {
            let mut scratch = Vec::new();
            f(row, &mut scratch);
        });
    };
    pass(&mut img.data, w);
    let mut t = transpose(&img.data, w, h);
    pass(&mut t, h);
    img.data = transpose(&t, h, w);
}

/// Box sizes (odd) for `n` passes approximating a gaussian of `sigma` (Kovesi, "Fast almost-gaussian
/// filtering").
pub fn box_sizes(sigma: f32, n: usize) -> Vec<usize> {
    let nf = n as f32;
    let w_ideal = sqrtf(12.0 * sigma * sigma / nf + 1.0);
    let mut wl = floorf(w_ideal) as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wl = wl.max(1);
    let wu = wl + 2;
    let wlf = wl as f32;
    let m = roundf(
        (12.0 * sigma * sigma - nf * wlf * wlf - 4.0 * nf * wlf - 3.0 * nf) / (-4.0 * wlf - 4.0),
    );
    (0..n)
        .map(|i| {
            if (i as f32) < m {
                wl as usize
            } else {
                wu as usize
            }
        })
        .collect()
}

/// Mean over a window of `2r+1` samples along a row, edge samples clamped. O(len).
fn box_row(row: &mut [f32], r: usize, scratch: &mut Vec<f32>) {
    let n = row.len();
    if r == 0 || n == 0 {
        return;
    }
    scratch.clear();
    scratch.extend_from_slice(row);
    let src = &scratch[..];
    let at = |i: isize| src[i.clamp(0, n as isize - 1) as usize];
    let inv = 1.0 / (2 * r + 1) as f32;
    let r = r as isize;
    // f64 running sum avoids drift on long rows.
    let mut acc: f64 = (-r..=r).map(|i| at(i) as f64).sum();
    for (x, v) in row.iter_mut().enumerate() {
        *v = acc as f32 * inv;
        let x = x as isize;
        acc += at(x + r + 1) as f64 - at(x - r) as f64;
    }
}

/// Gaussian blur. σ < 0.3 px returns the image unchanged.
///
/// Wide blurs (σ ≥ 8 px) are computed on a copy reduced by `f = ⌊σ/4⌋` and scaled back up bilinearly;
/// the coarse σ is corrected for the extra spread of the reduction and enlargement, so the result matches
/// the full-size blur closely at a fraction of the cost (see `docs/tuning.md`). Narrower blurs use
/// [`gaussian_blur_exact`].
pub fn gaussian_blur(img: &GrayF32, sigma: f32) -> GrayF32 {
    let f = if sigma.is_finite() {
        (sigma / 4.0) as usize
    } else {
        0
    };
    if f < 2 || img.w as usize <= 4 * f || img.h as usize <= 4 * f {
        return gaussian_blur_exact(img, sigma);
    }
    let ff = f as f32;
    // Box reduction and bilinear enlargement each add a variance of about f²/12 (in full-size pixels).
    let sigma_c = sqrtf((sigma * sigma - ff * ff / 6.0).max(1.0)) / ff;
    let small = gaussian_blur_exact(&downsample(img, f), sigma_c);
    upsample(&small, f, img.w, img.h)
}

/// How far (in pixels) one [`gaussian_blur`] of `sigma` reaches: a pixel this far away or further has no
/// influence on the result. Used to size the tile border of the filter plug-in (`lite`).
///
/// Narrow blurs: the three box radii add up. Wide blurs: the coarse box radii times the reduction
/// factor `f`, plus `f` for the area reduction and `f` for the bilinear enlargement. Small images use the
/// narrow path even for wide blurs, so the larger of the two is returned.
pub fn gaussian_reach(sigma: f32) -> f32 {
    fn boxes(sigma: f32) -> f32 {
        if sigma.is_nan() || sigma < 0.3 {
            return 0.0;
        }
        box_sizes(sigma, 3)
            .iter()
            .map(|s| (s - 1) / 2)
            .sum::<usize>() as f32
    }
    if !sigma.is_finite() {
        return f32::INFINITY;
    }
    let exact = boxes(sigma);
    let f = (sigma / 4.0) as usize;
    if f < 2 {
        return exact;
    }
    let ff = f as f32;
    let sigma_c = sqrtf((sigma * sigma - ff * ff / 6.0).max(1.0)) / ff;
    exact.max(ff * boxes(sigma_c) + 2.0 * ff)
}

/// Area-average reduction by an integer factor `f` (edge blocks average only the pixels they cover).
pub fn downsample(img: &GrayF32, f: usize) -> GrayF32 {
    let (w, h) = (img.w as usize, img.h as usize);
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    let mut out = GrayF32::new(sw as u32, sh as u32);
    par::for_each_row_mut(&mut out.data, sw, |sy, row| {
        let y0 = sy * f;
        let y1 = (y0 + f).min(h);
        for (sx, v) in row.iter_mut().enumerate() {
            let x0 = sx * f;
            let x1 = (x0 + f).min(w);
            let mut acc = 0.0f32;
            for y in y0..y1 {
                acc += img.data[y * w + x0..y * w + x1].iter().sum::<f32>();
            }
            *v = acc / ((x1 - x0) * (y1 - y0)) as f32;
        }
    });
    out
}

/// Bilinear enlargement of a [`downsample`]d image (factor `f`) back to `w × h`. Coarse pixel `i` covers
/// fine pixels `[i·f, (i+1)·f)`, so its centre sits at fine position `i·f + (f−1)/2`.
pub fn upsample(small: &GrayF32, f: usize, w: u32, h: u32) -> GrayF32 {
    let (sw, sh) = (small.w as usize, small.h as usize);
    let ff = f as f32;
    let off = (ff - 1.0) / 2.0;
    // Per column: left coarse index and weight (shared by every row).
    let xs: Vec<(usize, usize, f32)> = (0..w as usize)
        .map(|x| {
            let c = ((x as f32 - off) / ff).clamp(0.0, (sw - 1) as f32);
            let i0 = c as usize;
            (i0, (i0 + 1).min(sw - 1), c - i0 as f32)
        })
        .collect();
    let mut out = GrayF32::new(w, h);
    par::for_each_row_mut(&mut out.data, w as usize, |y, row| {
        let c = ((y as f32 - off) / ff).clamp(0.0, (sh - 1) as f32);
        let j0 = c as usize;
        let j1 = (j0 + 1).min(sh - 1);
        let fy = c - j0 as f32;
        let (r0, r1) = (
            &small.data[j0 * sw..(j0 + 1) * sw],
            &small.data[j1 * sw..(j1 + 1) * sw],
        );
        for (v, &(i0, i1, fx)) in row.iter_mut().zip(&xs) {
            let top = r0[i0] + (r0[i1] - r0[i0]) * fx;
            let bot = r1[i0] + (r1[i1] - r1[i0]) * fx;
            *v = top + (bot - top) * fy;
        }
    });
    out
}

/// Gaussian blur at full size: three box passes per axis. σ < 0.3 px returns the image unchanged.
pub fn gaussian_blur_exact(img: &GrayF32, sigma: f32) -> GrayF32 {
    let mut out = img.clone();
    if sigma.is_nan() || sigma < 0.3 {
        return out;
    }
    let radii: Vec<usize> = box_sizes(sigma, 3).iter().map(|s| (s - 1) / 2).collect();
    separable(&mut out, |row, scratch| {
        for &r in &radii {
            box_row(row, r, scratch);
        }
    });
    out
}

/// Exact mean over a `(2r+1) × (2r+1)` window (edge samples clamped).
pub fn box_mean(img: &GrayF32, r: usize) -> GrayF32 {
    let mut out = img.clone();
    if r > 0 {
        separable(&mut out, |row, scratch| box_row(row, r, scratch));
    }
    out
}

/// Minimum over a window of `2r+1` samples along a row (van Herk / Gil-Werman). Samples outside the row
/// are ignored.
fn min_row(row: &mut [f32], r: usize, scratch: &mut Vec<f32>) {
    let n = row.len();
    if r == 0 || n == 0 {
        return;
    }
    let k = 2 * r + 1;
    // Padded input: r × +inf, row, r × +inf (rounded up to whole blocks of k).
    let len = (n + 2 * r).div_ceil(k) * k;
    scratch.clear();
    scratch.resize(3 * len, f32::INFINITY);
    let (x, rest) = scratch.split_at_mut(len);
    let (g, hh) = rest.split_at_mut(len);
    x[r..r + n].copy_from_slice(row);
    for i in 0..len {
        g[i] = if i % k == 0 { x[i] } else { g[i - 1].min(x[i]) };
    }
    for i in (0..len).rev() {
        hh[i] = if i % k == k - 1 {
            x[i]
        } else {
            hh[i + 1].min(x[i])
        };
    }
    // Window [j, j + k − 1] in padded coordinates is centred on output pixel j.
    for (j, v) in row.iter_mut().enumerate() {
        *v = hh[j].min(g[j + k - 1]);
    }
}

/// Minimum over a `(2r+1) × (2r+1)` window.
pub fn min_filter(img: &GrayF32, r: usize) -> GrayF32 {
    let mut out = img.clone();
    if r > 0 {
        separable(&mut out, |row, scratch| min_row(row, r, scratch));
    }
    out
}

fn zip_map(a: &GrayF32, b: &GrayF32, f: impl Fn(f32, f32) -> f32 + Sync + Send) -> GrayF32 {
    let mut out = GrayF32::new(a.w, a.h);
    par::for_each_chunk_mut(&mut out.data, |start, chunk| {
        for (j, v) in chunk.iter_mut().enumerate() {
            *v = f(a.data[start + j], b.data[start + j]);
        }
    });
    out
}

/// Guided filter (He, Sun, Tang 2010) with gray guide `guide`, input `p`, window radius `r` px and
/// regularisation `eps`. With `guide == p` it is an edge-preserving smoother.
///
/// For `r ≥ 8` this is the "fast guided filter" (He & Sun 2015): the linear coefficients are computed on
/// copies reduced by `s = ⌊r/4⌋` (radius `r/s`), enlarged bilinearly and applied to the full-size guide,
/// so edges stay full-resolution. Smaller radii use [`guided_filter_exact`].
pub fn guided_filter(guide: &GrayF32, p: &GrayF32, r: usize, eps: f32) -> GrayF32 {
    assert_eq!((guide.w, guide.h), (p.w, p.h));
    let s = r / 4;
    if s < 2 || guide.w as usize <= 4 * s || guide.h as usize <= 4 * s {
        return guided_filter_exact(guide, p, r, eps);
    }
    let gi = downsample(guide, s);
    let gp = if core::ptr::eq(guide, p) {
        gi.clone()
    } else {
        downsample(p, s)
    };
    let (mean_a, mean_b) = guided_coefficients(&gi, &gp, (r / s).max(1), eps);
    let mean_a = upsample(&mean_a, s, guide.w, guide.h);
    let mean_b = upsample(&mean_b, s, guide.w, guide.h);
    let mut q = GrayF32::new(p.w, p.h);
    par::for_each_chunk_mut(&mut q.data, |start, chunk| {
        for (j, v) in chunk.iter_mut().enumerate() {
            let i = start + j;
            *v = mean_a.data[i] * guide.data[i] + mean_b.data[i];
        }
    });
    q
}

/// Guided filter computed entirely at full size.
pub fn guided_filter_exact(guide: &GrayF32, p: &GrayF32, r: usize, eps: f32) -> GrayF32 {
    assert_eq!((guide.w, guide.h), (p.w, p.h));
    let (mean_a, mean_b) = guided_coefficients(guide, p, r, eps);
    let mut q = GrayF32::new(p.w, p.h);
    par::for_each_chunk_mut(&mut q.data, |start, chunk| {
        for (j, v) in chunk.iter_mut().enumerate() {
            let i = start + j;
            *v = mean_a.data[i] * guide.data[i] + mean_b.data[i];
        }
    });
    q
}

/// Window means of the guided filter's linear coefficients `a` and `b`.
fn guided_coefficients(guide: &GrayF32, p: &GrayF32, r: usize, eps: f32) -> (GrayF32, GrayF32) {
    let same = core::ptr::eq(guide, p) || guide == p;
    let mean_i = box_mean(guide, r);
    let mean_p = if same { mean_i.clone() } else { box_mean(p, r) };
    let corr_ii = box_mean(&zip_map(guide, guide, |a, b| a * b), r);
    let corr_ip = if same {
        corr_ii.clone()
    } else {
        box_mean(&zip_map(guide, p, |a, b| a * b), r)
    };
    // a = cov(I, p) / (var(I) + eps); b = mean_p − a · mean_I.
    let a = zip_map(&corr_ii, &mean_i, |cii, mi| cii - mi * mi);
    let a = zip_map(
        &a,
        &zip_map(
            &corr_ip,
            &zip_map(&mean_i, &mean_p, |mi, mp| mi * mp),
            |c, m| c - m,
        ),
        |var, cov| cov / (var + eps),
    );
    let b = zip_map(&mean_p, &zip_map(&a, &mean_i, |a, mi| a * mi), |mp, ami| {
        mp - ami
    });
    (box_mean(&a, r), box_mean(&b, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: u32, h: u32, f: impl Fn(u32, u32) -> f32) -> GrayF32 {
        let mut g = GrayF32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                g.data[(y * w + x) as usize] = f(x, y);
            }
        }
        g
    }

    fn variance(v: &[f32]) -> f32 {
        let m = v.iter().sum::<f32>() / v.len() as f32;
        v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32
    }

    #[test]
    fn transpose_round_trip() {
        let g = img(7, 3, |x, y| (x * 10 + y) as f32);
        let t = transpose(&g.data, 7, 3);
        assert_eq!(t[3 * 3 + 2], g.data[2 * 7 + 3]);
        assert_eq!(transpose(&t, 3, 7), g.data);
    }

    #[test]
    fn nothing_beyond_the_reach_changes() {
        // One bright pixel; every pixel further away than the reported reach must stay exactly 0,
        // for narrow and wide (reduced) blurs, at several positions of the pixel against the grid.
        for sigma in [0.8f32, 2.5, 7.9, 8.0, 13.0, 30.0, 60.0] {
            let reach = gaussian_reach(sigma);
            assert!(reach >= sigma, "σ {sigma}: reach {reach} too small");
            assert!(
                reach <= 4.5 * sigma + 4.0,
                "σ {sigma}: reach {reach} too large"
            );
            for px in [300usize, 301, 303] {
                // Tall enough that wide blurs take the reduced path (it needs h > 4f).
                let mut g = GrayF32::new(700, 300);
                g.data[150 * 700 + px] = 1.0;
                let b = gaussian_blur(&g, sigma);
                for x in 0..700usize {
                    if (x as f32 - px as f32).abs() > reach {
                        assert_eq!(
                            b.data[150 * 700 + x],
                            0.0,
                            "σ {sigma} px {px} x {x} reach {reach}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn box_sizes_match_sigma() {
        for sigma in [0.8f32, 2.0, 5.0, 17.3] {
            let s = box_sizes(sigma, 3);
            assert!(s.iter().all(|w| w % 2 == 1));
            // Variance of n boxes of width w is Σ (w² − 1) / 12.
            let var: f32 = s.iter().map(|&w| ((w * w) as f32 - 1.0) / 12.0).sum();
            assert!((sqrtf(var) - sigma).abs() < 0.6, "{sigma}: {s:?}");
        }
    }

    #[test]
    fn gaussian_keeps_constant_and_mean_and_spreads_an_impulse() {
        let c = img(40, 30, |_, _| 0.37);
        let b = gaussian_blur(&c, 3.0);
        assert!(b.data.iter().all(|v| (v - 0.37).abs() < 1e-5));

        let (w, h) = (101u32, 101u32);
        let mut imp = GrayF32::new(w, h);
        imp.data[(50 * w + 50) as usize] = 1.0;
        let sigma = 4.0;
        let b = gaussian_blur(&imp, sigma);
        let total: f32 = b.data.iter().sum();
        assert!((total - 1.0).abs() < 1e-4);
        // Measured σ of the spread along the centre row ≈ requested σ.
        let row = &b.data[(50 * w) as usize..(51 * w) as usize];
        let s: f32 = row.iter().sum();
        let var: f32 = row
            .iter()
            .enumerate()
            .map(|(x, v)| v / s * (x as f32 - 50.0).powi(2))
            .sum();
        assert!((sqrtf(var) - sigma).abs() < 0.3, "σ = {}", sqrtf(var));
        // Symmetric.
        assert!((b.data[(50 * w + 45) as usize] - b.data[(50 * w + 55) as usize]).abs() < 1e-6);
    }

    #[test]
    fn box_mean_is_exact_inside() {
        let g = img(20, 20, |x, y| (x + 2 * y) as f32);
        let m = box_mean(&g, 2);
        // A linear function's window mean equals its centre value away from the edges.
        assert!((m.data[10 * 20 + 10] - g.data[10 * 20 + 10]).abs() < 1e-4);
    }

    #[test]
    fn min_filter_matches_brute_force() {
        let g = img(23, 17, |x, y| ((x * 7919 + y * 104_729) % 97) as f32 / 97.0);
        for r in [1usize, 2, 5] {
            let m = min_filter(&g, r);
            for y in 0..17i32 {
                for x in 0..23i32 {
                    let mut want = f32::INFINITY;
                    for yy in (y - r as i32).max(0)..=(y + r as i32).min(16) {
                        for xx in (x - r as i32).max(0)..=(x + r as i32).min(22) {
                            want = want.min(g.data[(yy * 23 + xx) as usize]);
                        }
                    }
                    assert_eq!(m.data[(y * 23 + x) as usize], want, "r={r} ({x},{y})");
                }
            }
        }
    }

    fn max_diff(a: &GrayF32, b: &GrayF32) -> f32 {
        a.data
            .iter()
            .zip(&b.data)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    }

    /// A photo-like test image: smooth shapes plus fine texture.
    fn scene(w: u32, h: u32) -> GrayF32 {
        img(w, h, |x, y| {
            let shape = if (x as i32 - 150).pow(2) + (y as i32 - 100).pow(2) < 60 * 60 {
                0.8
            } else {
                0.2
            };
            let tex = ((x * 7919 + y * 104_729) % 97) as f32 / 97.0 * 0.1;
            shape + tex + x as f32 / w as f32 * 0.1
        })
    }

    #[test]
    fn downsample_upsample_keep_a_smooth_image() {
        let g = img(103, 61, |x, y| x as f32 / 103.0 + y as f32 / 61.0 * 0.5);
        let back = upsample(&downsample(&g, 4), 4, 103, 61);
        assert_eq!((back.w, back.h), (103, 61));
        // Exact for a linear ramp away from the borders.
        assert!((back.data[30 * 103 + 50] - g.data[30 * 103 + 50]).abs() < 1e-4);
    }

    #[test]
    fn fast_gaussian_matches_exact() {
        let g = scene(400, 300);
        for sigma in [8.0f32, 20.0, 45.0] {
            let d = max_diff(&gaussian_blur(&g, sigma), &gaussian_blur_exact(&g, sigma));
            assert!(d < 0.02, "σ {sigma}: max diff {d}");
        }
    }

    #[test]
    fn fast_guided_matches_exact() {
        let g = scene(400, 300);
        let fast = guided_filter(&g, &g, 16, 0.01);
        let exact = guided_filter_exact(&g, &g, 16, 0.01);
        let mean_diff: f32 = fast
            .data
            .iter()
            .zip(&exact.data)
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / fast.data.len() as f32;
        assert!(mean_diff < 0.01, "mean diff {mean_diff}");
        // The disc's edge stays sharp.
        assert!(fast.data[100 * 400 + 85] < 0.45 && fast.data[100 * 400 + 95] > 0.65);
    }

    #[test]
    fn guided_filter_smooths_noise_but_keeps_edges() {
        // Step edge plus small noise.
        let g = img(64, 32, |x, y| {
            let n = (((x * 31 + y * 17) % 13) as f32 / 13.0 - 0.5) * 0.04;
            if x < 32 {
                0.2 + n
            } else {
                0.8 + n
            }
        });
        let q = guided_filter(&g, &g, 4, 0.01);
        let left: Vec<f32> = (0..32)
            .flat_map(|y| (4..28).map(move |x| (x, y)))
            .map(|(x, y)| q.data[y * 64 + x])
            .collect();
        let left_in: Vec<f32> = (0..32)
            .flat_map(|y| (4..28).map(move |x| (x, y)))
            .map(|(x, y)| g.data[y * 64 + x])
            .collect();
        assert!(variance(&left) < variance(&left_in) * 0.5);
        // The edge stays sharp: pixels right next to it keep (almost) their level.
        assert!(q.data[16 * 64 + 30] < 0.3);
        assert!(q.data[16 * 64 + 33] > 0.7);
    }
}
