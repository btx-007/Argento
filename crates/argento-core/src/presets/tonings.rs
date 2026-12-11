//! Toning presets (BUILD_PLAN §6.9). Each sets strength, silver hue/toning, paper hue/toning and balance.

use crate::settings::Toning;
use alloc::string::ToString;

#[derive(Clone, Copy, Debug)]
pub struct ToningPreset {
    pub id: &'static str,
    pub name: &'static str,
    /// Strength %.
    pub strength: f32,
    pub silver_hue: f32,
    pub silver_toning: f32,
    pub paper_hue: f32,
    pub paper_toning: f32,
    /// −1..1 (stored ×100 in the settings).
    pub balance: f32,
}

/// Table-row constructor; one argument per column of the plan's table.
#[allow(clippy::too_many_arguments)]
const fn t(
    id: &'static str,
    name: &'static str,
    k: f32,
    hs: f32,
    ts: f32,
    hp: f32,
    tp: f32,
    b: f32,
) -> ToningPreset {
    ToningPreset {
        id,
        name,
        strength: k,
        silver_hue: hs,
        silver_toning: ts,
        paper_hue: hp,
        paper_toning: tp,
        balance: b,
    }
}

pub const TONINGS: &[ToningPreset] = &[
    t("neutral", "Neutral", 0., 30., 0., 50., 0., 0.),
    t("sepia1", "Sepia 1", 60., 30., 60., 40., 30., 0.),
    t("sepia2", "Sepia 2", 80., 25., 80., 35., 50., 0.2),
    t("warm_paper", "Warm Paper", 40., 35., 10., 45., 60., 0.5),
    t("selenium1", "Selenium 1", 50., 300., 40., 30., 10., -0.3),
    t("selenium2", "Selenium 2", 70., 280., 60., 40., 20., -0.2),
    t("cyanotype", "Cyanotype", 80., 205., 80., 200., 60., 0.),
    t("gold", "Gold", 50., 220., 50., 45., 30., -0.2),
    t("copper", "Copper", 70., 15., 70., 30., 40., 0.),
    t("platinum", "Platinum", 40., 35., 30., 50., 20., 0.1),
    t("coffee", "Coffee", 70., 25., 70., 30., 70., 0.),
    t(
        "split_cool_warm",
        "Split Cool/Warm",
        70.,
        215.,
        60.,
        40.,
        50.,
        0.,
    ),
    t(
        "split_warm_cool",
        "Split Warm/Cool",
        70.,
        30.,
        60.,
        210.,
        40.,
        0.,
    ),
    t("antique", "Antique", 60., 40., 50., 50., 50., 0.3),
    t("tea", "Tea", 50., 45., 50., 50., 40., 0.1),
    t("blue_steel", "Blue Steel", 50., 220., 40., 220., 20., -0.2),
    t("rose", "Rose", 40., 340., 40., 20., 30., 0.),
    t("olive", "Olive", 40., 70., 40., 60., 30., 0.),
];

/// Toning preset by id or UI name (case-insensitive).
pub fn toning_by_name(s: &str) -> Option<&'static ToningPreset> {
    TONINGS
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(s) || p.name.eq_ignore_ascii_case(s))
}

impl ToningPreset {
    /// Writes this preset into `t` (flags are kept).
    pub fn apply_to(&self, t: &mut Toning) {
        t.toning_id = self.id.to_string();
        t.strength = self.strength;
        t.silver_hue = self.silver_hue;
        t.silver_toning = self.silver_toning;
        t.paper_hue = self.paper_hue;
        t.paper_toning = self.paper_toning;
        t.balance = self.balance * 100.0;
    }
}
