//! Preset file format (BUILD_PLAN §8.1): the JSON written by Save Preset / Export and read by Import.
//!
//! ```json
//! { "format": "silverazo-preset", "version": 1, "id": "u-1a2b", "name": "My Look",
//!   "categories": ["custom"], "include_local": true, "settings": { ... } }
//! ```

use crate::settings::Settings;
use alloc::string::String;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Value of the `format` field.
pub const PRESET_FORMAT: &str = "silverazo-preset";
/// Current `version`.
pub const PRESET_VERSION: u32 = 1;

/// Personal category every new preset goes to.
pub const CUSTOM: &str = "custom";
/// Personal category for imported presets.
pub const IMPORTED: &str = "imported";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresetFile {
    pub format: String,
    pub version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub categories: Vec<String>,
    /// Whether the preset restores local adjustments (Phase 6) when applied.
    #[serde(default = "yes")]
    pub include_local: bool,
    pub settings: Settings,
}

fn yes() -> bool {
    true
}

impl PresetFile {
    pub fn new(id: String, name: String, categories: Vec<String>, settings: Settings) -> Self {
        Self {
            format: PRESET_FORMAT.into(),
            version: PRESET_VERSION,
            id,
            name,
            categories,
            include_local: true,
            settings,
        }
    }

    /// True if the format tag is right and the version is one this build understands.
    pub fn is_supported(&self) -> bool {
        self.format == PRESET_FORMAT && self.version >= 1 && self.version <= PRESET_VERSION
    }

    /// The preset's settings, clamped. Use [`apply_preset`] to combine them with the current image's
    /// local adjustments.
    pub fn settings_to_apply(&self) -> Settings {
        let mut s = self.settings.clone();
        s.clamp();
        s
    }
}

/// What applying a preset gives (BUILD_PLAN §7, Phase 6): the preset's settings, with the preset's local
/// adjustments when it was saved with `include_local`, otherwise with the image's current ones (so a
/// look can be tried without losing the control points already placed). Built-in presets have no local
/// adjustments: pass `include_local = false`.
pub fn apply_preset(preset: &Settings, include_local: bool, current: &Settings) -> Settings {
    let mut s = preset.clone();
    if !include_local {
        s.local = current.local.clone();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{LocalAdj, LocalShape};

    #[test]
    fn presets_with_include_local_restore_adjustments() {
        // Phase 6 acceptance.
        let mut saved = Settings::pilot();
        saved.local.present = true;
        let mut a = LocalAdj::new("Control Point 1".into(), LocalShape::point([0.3, 0.4]));
        a.values.brightness = 40.0;
        saved.local.list.push(a);
        let mut file = PresetFile::new(
            "u1".into(),
            "Mine".into(),
            vec![CUSTOM.into()],
            saved.clone(),
        );
        let json = serde_json::to_string(&file).unwrap();
        let back: PresetFile = serde_json::from_str(&json).unwrap();

        let mut current = Settings::neutral();
        current.local.present = true;
        current
            .local
            .list
            .push(LocalAdj::new("Other".into(), LocalShape::line([0.5, 0.5])));

        let applied = apply_preset(&back.settings_to_apply(), back.include_local, &current);
        assert_eq!(applied.local, saved.local);
        file.include_local = false;
        let applied = apply_preset(&file.settings_to_apply(), file.include_local, &current);
        assert_eq!(applied.local, current.local);
        assert_eq!(applied.basic, saved.basic);
    }
    use crate::presets::builtin::find;

    #[test]
    fn json_round_trip_keeps_settings() {
        let s = find("018").unwrap().settings();
        let p = PresetFile::new("u-1".into(), "Mine".into(), vec![CUSTOM.into()], s.clone());
        let j = serde_json::to_string_pretty(&p).unwrap();
        assert!(j.contains("\"format\": \"silverazo-preset\""));
        let back: PresetFile = serde_json::from_str(&j).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.settings, s);
        assert!(back.is_supported());
    }

    #[test]
    fn foreign_files_are_rejected() {
        let mut p = PresetFile::new("x".into(), "x".into(), Vec::new(), Settings::default());
        p.format = "something-else".into();
        assert!(!p.is_supported());
        p.format = PRESET_FORMAT.into();
        p.version = 99;
        assert!(!p.is_supported());
    }
}
