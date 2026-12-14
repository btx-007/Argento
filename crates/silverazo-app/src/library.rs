//! The user's preset library (BUILD_PLAN §8.2): custom and imported presets, personal categories,
//! favourites, recently used presets and Last Edits. Saved as `library.json` next to `prefs.json`.
//!
//! Keys used throughout the UI:
//! - presets: `b:021` (built-in, by number) and `u:<id>` (custom or imported);
//! - categories: `b:all`, `b:classic` … (built-in), `p:custom`, `p:imported`, `p:<id>` (personal).

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use silverazo_core::presets::builtin::{Category, BUILTIN};
use silverazo_core::presets::file::{PresetFile, CUSTOM, IMPORTED};
use silverazo_core::settings::Settings;
use std::path::{Path, PathBuf};

/// Number of entries kept in Last Edits.
pub const MAX_LAST_EDITS: usize = 15;
/// Number of presets remembered for the "Recently used" filter.
pub const MAX_RECENT: usize = 20;

/// A custom or imported preset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserPreset {
    pub file: PresetFile,
    /// Came from Import (lands in "Imported"; can't be updated).
    pub imported: bool,
}

/// A personal category made by the user. Members are preset keys (built-in or user).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserCategory {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
}

/// One Last Edits entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastEdit {
    /// Local date and time, "2026-12-10 21:40".
    pub when: String,
    pub settings: Settings,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub presets: Vec<UserPreset>,
    pub categories: Vec<UserCategory>,
    pub favorite_presets: Vec<String>,
    pub favorite_categories: Vec<String>,
    /// Category keys hidden from the Categories tiles (Workspace).
    pub hidden_categories: Vec<String>,
    /// Most recent first.
    pub recent: Vec<String>,
    /// Most recent first.
    pub last_edits: Vec<LastEdit>,
    /// "Don't show again" was ticked in the delete-preset confirmation.
    pub skip_delete_confirm: bool,
    /// Counter for new ids (keeps ids unique even within the same millisecond).
    next_id: u64,
}

/// What typing a name in the Save Preset dialog means (§8.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameStatus {
    Empty,
    New,
    /// A custom preset has this name: saving updates it (yellow warning).
    UpdatesExisting,
    /// A built-in preset has this name: can't save (red warning).
    Builtin,
}

/// A category as shown in the left panel.
#[derive(Clone, Debug, PartialEq)]
pub struct CategoryInfo {
    pub key: String,
    pub name: String,
    pub builtin: bool,
    /// Personal category the user made (can be renamed or deleted).
    pub editable: bool,
}

impl Library {
    pub fn path() -> PathBuf {
        crate::prefs::Prefs::path().with_file_name("library.json")
    }

    /// Loads the library; a missing or damaged file gives an empty one.
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(p: &Path) -> Self {
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, p: &Path) -> Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        // Write to a temporary file first so a crash can't leave a half-written library.
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, p)?;
        Ok(())
    }

    fn new_id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("{prefix}-{t:x}-{:x}", self.next_id)
    }

    // ---- presets ------------------------------------------------------------------------------

    pub fn user(&self, id: &str) -> Option<&UserPreset> {
        self.presets.iter().find(|p| p.file.id == id)
    }

    fn user_mut(&mut self, id: &str) -> Option<&mut UserPreset> {
        self.presets.iter_mut().find(|p| p.file.id == id)
    }

    /// Display name and settings of any preset key.
    pub fn resolve(&self, key: &str) -> Option<(String, Settings)> {
        if let Some(n) = key.strip_prefix("b:") {
            let p = BUILTIN.iter().find(|p| p.number == n)?;
            Some((p.full_name(), p.settings()))
        } else {
            let p = self.user(key.strip_prefix("u:")?)?;
            Some((p.file.name.clone(), p.file.settings_to_apply()))
        }
    }

    /// The settings that applying preset `key` gives on top of `current`: the preset's local
    /// adjustments only when it was saved with them, otherwise the current ones.
    pub fn with_locals(&self, key: &str, preset: &Settings, current: &Settings) -> Settings {
        let include = key
            .strip_prefix("u:")
            .and_then(|id| self.user(id))
            .is_some_and(|p| p.file.include_local);
        silverazo_core::presets::file::apply_preset(preset, include, current)
    }

    pub fn name_status(&self, name: &str) -> NameStatus {
        let n = name.trim();
        if n.is_empty() {
            return NameStatus::Empty;
        }
        let builtin = BUILTIN
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(n) || p.full_name().eq_ignore_ascii_case(n));
        if builtin {
            NameStatus::Builtin
        } else if self
            .presets
            .iter()
            .any(|p| !p.imported && p.file.name.eq_ignore_ascii_case(n))
        {
            NameStatus::UpdatesExisting
        } else {
            NameStatus::New
        }
    }

    /// Save Preset: creates a custom preset, or updates the custom preset with that name.
    /// Returns the preset id.
    pub fn save_preset(
        &mut self,
        name: &str,
        settings: &Settings,
        include_local: bool,
    ) -> Result<String> {
        let n = name.trim();
        match self.name_status(n) {
            NameStatus::Empty => bail!("empty name"),
            NameStatus::Builtin => bail!("built-in presets can't be modified"),
            NameStatus::UpdatesExisting => {
                let p = self
                    .presets
                    .iter_mut()
                    .find(|p| !p.imported && p.file.name.eq_ignore_ascii_case(n))
                    .expect("checked above");
                p.file.settings = settings.clone();
                p.file.include_local = include_local;
                Ok(p.file.id.clone())
            }
            NameStatus::New => {
                let id = self.new_id("u");
                let mut file = PresetFile::new(
                    id.clone(),
                    n.to_string(),
                    vec![CUSTOM.into()],
                    settings.clone(),
                );
                file.include_local = include_local;
                self.presets.push(UserPreset {
                    file,
                    imported: false,
                });
                Ok(id)
            }
        }
    }

    /// Overwrites a custom preset with the current settings (the curved-arrow button).
    pub fn update(&mut self, id: &str, settings: &Settings) -> bool {
        match self.user_mut(id) {
            Some(p) if !p.imported => {
                p.file.settings = settings.clone();
                true
            }
            _ => false,
        }
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        let n = name.trim();
        if n.is_empty() {
            bail!("empty name");
        }
        if self.name_status(n) == NameStatus::Builtin {
            bail!("built-in presets can't be modified");
        }
        let p = self.user_mut(id).context("unknown preset")?;
        p.file.name = n.to_string();
        Ok(())
    }

    pub fn delete(&mut self, id: &str) {
        self.presets.retain(|p| p.file.id != id);
        let key = format!("u:{id}");
        self.favorite_presets.retain(|k| *k != key);
        self.recent.retain(|k| *k != key);
        for c in &mut self.categories {
            c.members.retain(|k| *k != key);
        }
    }

    pub fn is_favorite(&self, key: &str) -> bool {
        self.favorite_presets.iter().any(|k| k == key)
    }

    pub fn toggle_favorite(&mut self, key: &str) {
        toggle(&mut self.favorite_presets, key);
    }

    pub fn mark_used(&mut self, key: &str) {
        self.recent.retain(|k| k != key);
        self.recent.insert(0, key.to_string());
        self.recent.truncate(MAX_RECENT);
    }

    // ---- categories ---------------------------------------------------------------------------

    /// All categories in display order: All Built-in, the 8 built-in ones, Custom, Imported, then the
    /// user's own.
    pub fn all_categories(&self) -> Vec<CategoryInfo> {
        let mut v = vec![CategoryInfo {
            key: "b:all".into(),
            name: crate::i18n::tr("cat.all").into(),
            builtin: true,
            editable: false,
        }];
        for c in Category::ALL {
            v.push(CategoryInfo {
                key: format!("b:{}", c.id()),
                name: crate::i18n::tr(&format!("cat.{}", c.id())).into(),
                builtin: true,
                editable: false,
            });
        }
        for (id, key) in [(CUSTOM, "cat.custom"), (IMPORTED, "cat.imported")] {
            v.push(CategoryInfo {
                key: format!("p:{id}"),
                name: crate::i18n::tr(key).into(),
                builtin: false,
                editable: false,
            });
        }
        for c in &self.categories {
            v.push(CategoryInfo {
                key: format!("p:{}", c.id),
                name: c.name.clone(),
                builtin: false,
                editable: true,
            });
        }
        v
    }

    /// Preset keys in a category, in display order.
    pub fn members(&self, cat: &str) -> Vec<String> {
        match cat {
            "b:all" => BUILTIN.iter().map(|p| format!("b:{}", p.number)).collect(),
            "p:custom" => self.user_keys(false),
            "p:imported" => self.user_keys(true),
            _ => {
                if let Some(id) = cat.strip_prefix("b:") {
                    let Some(c) = Category::ALL.into_iter().find(|c| c.id() == id) else {
                        return Vec::new();
                    };
                    BUILTIN
                        .iter()
                        .filter(|p| p.categories.contains(&c))
                        .map(|p| format!("b:{}", p.number))
                        .collect()
                } else {
                    let id = cat.strip_prefix("p:").unwrap_or(cat);
                    self.categories
                        .iter()
                        .find(|c| c.id == id)
                        .map(|c| {
                            c.members
                                .iter()
                                .filter(|k| self.resolve(k).is_some())
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default()
                }
            }
        }
    }

    fn user_keys(&self, imported: bool) -> Vec<String> {
        self.presets
            .iter()
            .filter(|p| p.imported == imported)
            .map(|p| format!("u:{}", p.file.id))
            .collect()
    }

    pub fn create_category(&mut self, name: &str, favorite: bool) -> Result<String> {
        let n = name.trim();
        if n.is_empty() {
            bail!("empty name");
        }
        if self
            .all_categories()
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(n))
        {
            bail!("a category with this name exists");
        }
        let id = self.new_id("c");
        self.categories.push(UserCategory {
            id: id.clone(),
            name: n.to_string(),
            members: Vec::new(),
        });
        let key = format!("p:{id}");
        if favorite {
            self.favorite_categories.push(key.clone());
        }
        Ok(key)
    }

    pub fn rename_category(&mut self, key: &str, name: &str) -> Result<()> {
        let n = name.trim();
        if n.is_empty() {
            bail!("empty name");
        }
        let id = key.strip_prefix("p:").context("not a personal category")?;
        let c = self
            .categories
            .iter_mut()
            .find(|c| c.id == id)
            .context("this category can't be renamed")?;
        c.name = n.to_string();
        Ok(())
    }

    /// Deletes a personal category (its presets stay in Custom / Imported).
    pub fn delete_category(&mut self, key: &str) {
        if let Some(id) = key.strip_prefix("p:") {
            self.categories.retain(|c| c.id != id);
        }
        self.favorite_categories.retain(|k| k != key);
        self.hidden_categories.retain(|k| k != key);
    }

    /// Adds presets to a personal category ("Add to category", "Make a copy to…").
    pub fn add_to_category(&mut self, cat_key: &str, preset_keys: &[String]) -> bool {
        let Some(id) = cat_key.strip_prefix("p:") else {
            return false;
        };
        let Some(c) = self.categories.iter_mut().find(|c| c.id == id) else {
            return false;
        };
        for k in preset_keys {
            if !c.members.contains(k) {
                c.members.push(k.clone());
            }
        }
        true
    }

    pub fn toggle_category_favorite(&mut self, key: &str) {
        toggle(&mut self.favorite_categories, key);
    }

    pub fn set_category_hidden(&mut self, key: &str, hidden: bool) {
        self.hidden_categories.retain(|k| k != key);
        if hidden {
            self.hidden_categories.push(key.to_string());
        }
    }

    // ---- import / export ----------------------------------------------------------------------

    /// Writes one user preset as a `.json` preset file.
    pub fn export(&self, id: &str, path: &Path) -> Result<()> {
        let p = self.user(id).context("unknown preset")?;
        std::fs::write(path, serde_json::to_string_pretty(&p.file)?)
            .with_context(|| format!("cannot write {}", path.display()))
    }

    /// Exports all custom (or all imported) presets into a folder; returns the number written.
    pub fn export_all(&self, imported: bool, dir: &Path) -> Result<usize> {
        let mut n = 0;
        for p in self.presets.iter().filter(|p| p.imported == imported) {
            let path = unique_path(dir, &safe_file_name(&p.file.name), "json");
            self.export(&p.file.id, &path)?;
            n += 1;
        }
        Ok(n)
    }

    /// Imports preset files into "Imported". Returns the number imported and one message per failure.
    pub fn import(&mut self, paths: &[PathBuf]) -> (usize, Vec<String>) {
        let mut ok = 0;
        let mut errors = Vec::new();
        for path in paths {
            let read = std::fs::read_to_string(path)
                .map_err(anyhow::Error::from)
                .and_then(|s| Ok(serde_json::from_str::<PresetFile>(&s)?));
            match read {
                Ok(mut f) if f.is_supported() => {
                    f.id = self.new_id("u");
                    f.categories = vec![IMPORTED.into()];
                    f.settings.clamp();
                    self.presets.push(UserPreset {
                        file: f,
                        imported: true,
                    });
                    ok += 1;
                }
                Ok(_) => errors.push(format!("{}: not an Silverazo preset", path.display())),
                Err(e) => errors.push(format!("{}: {e:#}", path.display())),
            }
        }
        (ok, errors)
    }

    // ---- last edits ---------------------------------------------------------------------------

    /// Remembers settings applied to an image (on Save, Export or Apply).
    pub fn record_last_edit(&mut self, s: &Settings) {
        self.last_edits.retain(|e| e.settings != *s);
        self.last_edits.insert(
            0,
            LastEdit {
                when: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
                settings: s.clone(),
            },
        );
        self.last_edits.truncate(MAX_LAST_EDITS);
    }

    pub fn remove_last_edit(&mut self, i: usize) {
        if i < self.last_edits.len() {
            self.last_edits.remove(i);
        }
    }
}

fn toggle(v: &mut Vec<String>, key: &str) {
    if let Some(i) = v.iter().position(|k| k == key) {
        v.remove(i);
    } else {
        v.push(key.to_string());
    }
}

/// A file name made from a preset name (letters, digits, space, - and _ only).
pub fn safe_file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        "preset".into()
    } else {
        s
    }
}

/// `dir/stem.ext`, or `dir/stem_2.ext`, `_3`… if that exists.
pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{stem}_{n}.{ext}")))
        .find(|p| !p.exists())
        .expect("unbounded")
}

#[cfg(test)]
mod tests {
    use super::*;
    use silverazo_core::presets::builtin::find;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("silverazo-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn export_import_round_trip_gives_identical_settings() {
        let dir = temp_dir("roundtrip");
        let mut lib = Library::default();
        let mut s = find("044").unwrap().settings();
        s.basic.present = true;
        s.basic.structure = 37.0;
        s.film.curves.rgb = vec![[0.0, 0.05], [0.4, 0.5], [1.0, 1.0]];
        let id = lib.save_preset("Copper Mine", &s, true).unwrap();
        let path = dir.join("copper.json");
        lib.export(&id, &path).unwrap();

        let mut other = Library::default();
        let (n, errors) = other.import(&[path, dir.join("missing.json")]);
        assert_eq!(n, 1);
        assert_eq!(errors.len(), 1);
        let p = &other.presets[0];
        assert!(p.imported);
        assert_eq!(p.file.name, "Copper Mine");
        assert_eq!(p.file.settings, s);
        assert_eq!(other.members("p:imported").len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_preset_name_rules() {
        let mut lib = Library::default();
        let s = Settings::default();
        assert_eq!(lib.name_status("  "), NameStatus::Empty);
        assert_eq!(lib.name_status("dark sky"), NameStatus::Builtin);
        assert_eq!(lib.name_status("021 Dark Sky"), NameStatus::Builtin);
        assert!(lib.save_preset("Dark Sky", &s, true).is_err());
        assert_eq!(lib.name_status("Mine"), NameStatus::New);
        let id = lib.save_preset("Mine", &s, true).unwrap();
        assert_eq!(lib.name_status("MINE"), NameStatus::UpdatesExisting);
        let mut s2 = s.clone();
        s2.basic.contrast = 12.0;
        assert_eq!(lib.save_preset("mine", &s2, false).unwrap(), id);
        assert_eq!(lib.presets.len(), 1);
        assert_eq!(lib.user(&id).unwrap().file.settings, s2);
        assert_eq!(lib.members("p:custom"), vec![format!("u:{id}")]);
    }

    #[test]
    fn categories_favourites_and_deletion() {
        let mut lib = Library::default();
        let id = lib.save_preset("A", &Settings::default(), true).unwrap();
        let key = format!("u:{id}");
        let cat = lib.create_category("Weddings", true).unwrap();
        assert!(lib.create_category("weddings", false).is_err());
        assert!(lib.add_to_category(&cat, &[key.clone(), "b:021".into()]));
        assert_eq!(lib.members(&cat), vec![key.clone(), "b:021".to_string()]);
        assert!(!lib.add_to_category("b:classic", std::slice::from_ref(&key)));
        lib.toggle_favorite(&key);
        assert!(lib.is_favorite(&key));
        lib.delete(&id);
        assert_eq!(lib.members(&cat), vec!["b:021".to_string()]);
        assert!(!lib.is_favorite(&key));
        lib.rename_category(&cat, "Events").unwrap();
        assert!(lib.rename_category("b:classic", "X").is_err());
        lib.delete_category(&cat);
        assert!(lib.members(&cat).is_empty());
        assert_eq!(lib.members("b:all").len(), 64);
        assert_eq!(lib.members("b:vintage").len(), 18);
    }

    #[test]
    fn last_edits_are_capped_and_deduplicated() {
        let mut lib = Library::default();
        for i in 0..20 {
            let mut s = Settings::default();
            s.basic.contrast = i as f32;
            lib.record_last_edit(&s);
        }
        assert_eq!(lib.last_edits.len(), MAX_LAST_EDITS);
        assert_eq!(lib.last_edits[0].settings.basic.contrast, 19.0);
        let again = lib.last_edits[3].settings.clone();
        lib.record_last_edit(&again);
        assert_eq!(lib.last_edits.len(), MAX_LAST_EDITS);
        assert_eq!(lib.last_edits[0].settings, again);
    }

    #[test]
    fn library_file_round_trip() {
        let dir = temp_dir("libfile");
        let mut lib = Library::default();
        lib.save_preset("X", &find("040").unwrap().settings(), true)
            .unwrap();
        lib.record_last_edit(&Settings::default());
        let p = dir.join("library.json");
        lib.save_to(&p).unwrap();
        assert_eq!(Library::load_from(&p), lib);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
