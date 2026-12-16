//! Image-border types `type_1` … `type_15` (BUILD_PLAN §6.12). Generic, made-up designs.

/// One border design.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderType {
    /// White border (otherwise black).
    pub white: bool,
    /// fBm octaves of the edge perturbation (more = rougher detail).
    pub octaves: u32,
    /// Base frequency of the perturbation, in waves per short side.
    pub base_freq: f32,
    /// Corner radius as a fraction of the short side.
    pub corner_radius: f32,
    /// Thin line of border colour just inside the edge (film-holder look).
    pub inner_line: bool,
    /// Extra fine texture on the edge (0..1).
    pub edge_texture: f32,
}

const fn b(
    white: bool,
    octaves: u32,
    base_freq: f32,
    corner_radius: f32,
    inner_line: bool,
    edge_texture: f32,
) -> BorderType {
    BorderType {
        white,
        octaves,
        base_freq,
        corner_radius,
        inner_line,
        edge_texture,
    }
}

/// Types 1–15 (index 0 = `type_1`). 1–10 black, 11–15 white.
pub const BORDER_TYPE_TABLE: [BorderType; 15] = [
    b(false, 1, 2.0, 0.0, false, 0.0),
    b(false, 3, 4.0, 0.0, false, 0.2),
    b(false, 4, 8.0, 0.0, false, 0.5),
    b(false, 5, 16.0, 0.0, false, 0.8),
    b(false, 2, 3.0, 0.02, false, 0.1),
    b(false, 3, 6.0, 0.04, true, 0.2),
    b(false, 4, 12.0, 0.0, true, 0.6),
    b(false, 6, 24.0, 0.0, false, 1.0),
    b(false, 3, 5.0, 0.01, true, 0.0),
    b(false, 5, 10.0, 0.03, false, 0.4),
    b(true, 1, 2.0, 0.0, false, 0.0),
    b(true, 3, 6.0, 0.0, false, 0.3),
    b(true, 4, 12.0, 0.02, false, 0.6),
    b(true, 3, 5.0, 0.0, true, 0.2),
    b(true, 5, 20.0, 0.04, false, 0.9),
];

/// Border type by id (`type_1` … `type_15`); `None` for `off` or unknown ids.
pub fn border_type(id: &str) -> Option<(usize, &'static BorderType)> {
    let n: usize = id.strip_prefix("type_")?.parse().ok()?;
    (1..=BORDER_TYPE_TABLE.len())
        .contains(&n)
        .then(|| (n, &BORDER_TYPE_TABLE[n - 1]))
}

/// UI name of a border id ("Type 7"), or `None`.
pub fn border_name(id: &str) -> Option<alloc::string::String> {
    border_type(id).map(|(n, _)| alloc::format!("Type {n}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(border_type("type_1").unwrap().0, 1);
        assert_eq!(border_type("type_15").unwrap().0, 15);
        assert!(border_type("type_16").is_none());
        assert!(border_type("off").is_none());
        assert_eq!(border_name("type_7").unwrap(), "Type 7");
    }
}
