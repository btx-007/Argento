//! Image Borders (BUILD_PLAN §6.12).
//!
//! * Thickness `T = (0.005 + 0.06·size/100)·S` (S = short side).
//! * Perturbation `P = fbm(position·base_freq, seed)·style/100·T·(1 + 3·spread/100)`.
//! * A pixel at distance `d` from the frame edge is border where `d < T + P`, with a 1.5 px anti-aliased edge.
//! * Spread also adds a second, faint layer reaching `T·(1 + spread/100) + P₂` (own noise), at 35 % · spread.
//! * Rounded corners, an optional thin inner line and fine edge texture come from the border type.
//!
//! Interpretations (see `docs/tuning.md`): the noise is evaluated at the pixel's 2-D canvas position
//! (in units of S) rather than at a 1-D perimeter coordinate, which keeps the edge continuous around the
//! corners and makes it independent of tiling and proxy size. Noise is only computed near the frame.

use super::{Canvas, Target};
use crate::math::{clamp01, hypotf};
use crate::noise::{fbm, value_noise};
use crate::presets::borders::BorderType;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderParams {
    pub kind: BorderType,
    /// Border type number (1..15), mixed into the seed so types differ for the same seed.
    pub type_number: u32,
    pub size: f32,
    pub spread: f32,
    pub style: f32,
    pub seed: u32,
    /// Border colour (0 black, 1 white) instead of the type's own; `None` = the type's colour.
    /// Colorazo offers Black / White (its BUILD_PLAN §6.37); Silverazo uses the type's colour.
    pub colour: Option<f32>,
}

pub fn apply(target: &mut Target, p: &BorderParams, canvas: &Canvas) {
    let s = canvas.short();
    if s <= 0.0 {
        return;
    }
    let k = &p.kind;
    let t = (0.005 + 0.06 * p.size / 100.0) * s;
    let mult = 1.0 + 3.0 * p.spread / 100.0;
    let pert = p.style / 100.0 * t * mult;
    let t2 = t * (1.0 + p.spread / 100.0);
    let a2 = 0.35 * p.spread / 100.0;
    let radius = k.corner_radius * s;
    let line_w = (0.0015 * s).max(1.5);
    let line_d = t + pert + 0.004 * s + line_w;
    // Beyond this depth nothing is drawn.
    let reach = (t + pert)
        .max(t2 + pert)
        .max(if k.inner_line { line_d + line_w } else { 0.0 })
        + 2.0;
    let seed = p.seed.wrapping_mul(0x9E37_79B9) ^ p.type_number.wrapping_mul(0x85EB_CA6B);
    let colour = p.colour.unwrap_or(if k.white { 1.0 } else { 0.0 });
    let (w, h) = (canvas.w, canvas.h);
    let f = k.base_freq;
    let octaves = k.octaves;
    let texture = k.edge_texture;
    target.blend(|x, y| {
        let (cx, cy) = (canvas.x(x), canvas.y(y));
        let dx = cx.min(w - cx);
        let dy = cy.min(h - cy);
        let d = if dx < radius && dy < radius {
            radius - hypotf(radius - dx, radius - dy)
        } else {
            dx.min(dy)
        };
        if d > reach {
            return (0.0, colour);
        }
        let (u, v) = (cx / s * f, cy / s * f);
        let mut p1 = fbm(u, v, octaves, seed) * pert;
        if texture > 0.0 {
            p1 += texture * 0.25 * t * (value_noise(u * 12.0, v * 12.0, seed ^ 0x7E57) - 0.5);
        }
        let edge = |depth: f32| clamp01((depth - d) / 1.5 + 0.5);
        let mut alpha = edge(t + p1);
        if a2 > 0.0 {
            let p2 = fbm(u + 31.7, v + 17.3, octaves, seed ^ 0x5EC0) * pert;
            alpha = alpha.max(a2 * edge(t2 + p2));
        }
        if k.inner_line {
            alpha = alpha.max(0.9 * clamp01(line_w / 2.0 - (d - line_d).abs() + 0.5));
        }
        (alpha, colour)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::GrayF32;
    use crate::presets::borders::border_type;

    fn flat() -> GrayF32 {
        GrayF32 {
            w: 120,
            h: 80,
            data: alloc::vec![0.5; 9600],
        }
    }

    fn params(id: &str, seed: u32) -> BorderParams {
        let (n, kind) = border_type(id).unwrap();
        BorderParams {
            kind: *kind,
            type_number: n as u32,
            size: 40.0,
            spread: 25.0,
            style: 60.0,
            seed,
            colour: None,
        }
    }

    fn run(p: &BorderParams) -> GrayF32 {
        let mut g = flat();
        apply(&mut Target::Gray(&mut g), p, &Canvas::whole(120, 80));
        g
    }

    #[test]
    fn border_colour_at_the_edge_and_centre_untouched() {
        let g = run(&params("type_3", 1));
        assert_eq!(g.data[0], 0.0);
        assert_eq!(g.data[40 * 120 + 60], 0.5);
        let g = run(&params("type_12", 1));
        assert_eq!(g.data[0], 1.0);
    }

    #[test]
    fn seed_reproduces_and_varies() {
        assert_eq!(run(&params("type_4", 77)), run(&params("type_4", 77)));
        assert_ne!(run(&params("type_4", 77)), run(&params("type_4", 78)));
    }
}
