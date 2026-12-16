//! Burn Edges (BUILD_PLAN §6.11).
//!
//! Per edge with distance `de` (0 at that edge, fraction of the perpendicular image size):
//! `bw = 0.5·size/100`, `tw = bw·(0.1 + 0.9·transition/100)`, `m = 1 − smooth(bw − tw, bw, de)`,
//! `L ← L·(1 − 0.9·strength/100·m)`. The four edges multiply. The factor separates into a per-column
//! (left·right) and a per-row (top·bottom) part.

use super::{smooth_safe, Canvas, Target};
use crate::settings::{BurnEdge, BurnEdges};
use alloc::vec::Vec;

/// Darkening factor of one edge at distance `de`.
fn edge_factor(e: &BurnEdge, de: f32) -> f32 {
    if e.strength <= 0.0 {
        return 1.0;
    }
    let bw = 0.5 * e.size / 100.0;
    let tw = bw * (0.1 + 0.9 * e.transition / 100.0);
    let m = 1.0 - smooth_safe(bw - tw, bw, de);
    1.0 - 0.9 * e.strength / 100.0 * m
}

/// True when no edge has strength.
pub fn is_identity(b: &BurnEdges) -> bool {
    b.edges.iter().all(|e| e.strength <= 0.0)
}

/// Precomputed burn factors for one image region: per column (left·right) and per row (top·bottom).
pub struct BurnMap {
    fx: Vec<f32>,
    fy: Vec<f32>,
}

impl BurnMap {
    /// `None` when no edge has strength (`edges` = top, right, bottom, left).
    pub fn new(
        edges: &[BurnEdge; 4],
        canvas: &Canvas,
        width: usize,
        height: usize,
    ) -> Option<Self> {
        if edges.iter().all(|e| e.strength <= 0.0) {
            return None;
        }
        let [top, right, bottom, left] = edges;
        Some(Self {
            fx: (0..width)
                .map(|x| {
                    let u = canvas.x(x) / canvas.w;
                    edge_factor(left, u) * edge_factor(right, 1.0 - u)
                })
                .collect(),
            fy: (0..height)
                .map(|y| {
                    let v = canvas.y(y) / canvas.h;
                    edge_factor(top, v) * edge_factor(bottom, 1.0 - v)
                })
                .collect(),
        })
    }

    #[inline]
    pub fn tone(&self, x: usize, y: usize, l: f32) -> f32 {
        l * self.fx[x] * self.fy[y]
    }
}

/// Applies the four edges (`edges` = top, right, bottom, left).
pub fn apply(target: &mut Target, edges: &[BurnEdge; 4], canvas: &Canvas) {
    if let Some(map) = BurnMap::new(edges, canvas, target.width(), target.height()) {
        target.map_tone(|x, y, l| map.tone(x, y, l));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::GrayF32;

    fn flat() -> GrayF32 {
        GrayF32 {
            w: 50,
            h: 50,
            data: alloc::vec![0.6; 2500],
        }
    }

    #[test]
    fn only_the_chosen_edge_darkens() {
        let mut edges = [BurnEdge::default(); 4];
        edges[0].strength = 80.0; // top
        let mut g = flat();
        apply(&mut Target::Gray(&mut g), &edges, &Canvas::whole(50, 50));
        assert!(g.data[25] < 0.3, "top edge {}", g.data[25]);
        assert_eq!(g.data[49 * 50 + 25], 0.6);
        assert_eq!(g.data[25 * 50], 0.6);
    }

    #[test]
    fn zero_strength_and_zero_size_are_safe() {
        let mut edges = [BurnEdge::default(); 4];
        let mut g = flat();
        apply(&mut Target::Gray(&mut g), &edges, &Canvas::whole(50, 50));
        assert_eq!(g, flat());
        edges[1].strength = 50.0;
        edges[1].size = 0.0;
        edges[1].transition = 0.0;
        apply(&mut Target::Gray(&mut g), &edges, &Canvas::whole(50, 50));
        assert!(g.data.iter().all(|v| v.is_finite()));
    }
}
