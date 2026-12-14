//! Burn-edges presets (BUILD_PLAN §6.11): per edge (strength, size, transition); `None` = edge off.

use crate::settings::{BurnEdge, BurnEdges};
use alloc::string::ToString;

#[derive(Clone, Copy, Debug)]
pub struct BurnPreset {
    pub id: &'static str,
    pub name: &'static str,
    /// Top, right, bottom, left: (strength, size, transition).
    pub edges: [Option<(f32, f32, f32)>; 4],
}

const ALL_40: Option<(f32, f32, f32)> = Some((40., 25., 70.));
const B2: Option<(f32, f32, f32)> = Some((60., 30., 60.));
const ALL_80: Option<(f32, f32, f32)> = Some((80., 35., 40.));
const B4: Option<(f32, f32, f32)> = Some((60., 25., 60.));

pub const BURNS: &[BurnPreset] = &[
    BurnPreset {
        id: "off",
        name: "Off",
        edges: [None; 4],
    },
    BurnPreset {
        id: "burn1",
        name: "Burn 1",
        edges: [ALL_40; 4],
    },
    BurnPreset {
        id: "burn2",
        name: "Burn 2",
        edges: [B2, None, B2, None],
    },
    BurnPreset {
        id: "burn3",
        name: "Burn 3",
        edges: [ALL_80; 4],
    },
    BurnPreset {
        id: "burn4",
        name: "Burn 4",
        edges: [None, B4, None, B4],
    },
];

/// Burn preset by id or UI name (case-insensitive).
pub fn burn_by_name(s: &str) -> Option<&'static BurnPreset> {
    BURNS
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(s) || p.name.eq_ignore_ascii_case(s))
}

impl BurnPreset {
    /// Writes this preset into `b` (flags and the selected edge are kept). Off edges get strength 0.
    pub fn apply_to(&self, b: &mut BurnEdges) {
        b.burn_id = self.id.to_string();
        for (dst, src) in b.edges.iter_mut().zip(self.edges) {
            *dst = match src {
                Some((strength, size, transition)) => BurnEdge {
                    strength,
                    size,
                    transition,
                },
                None => BurnEdge::default(),
            };
        }
    }
}
