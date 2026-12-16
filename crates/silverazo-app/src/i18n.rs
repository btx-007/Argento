//! Translations (BUILD_PLAN §9 "i18n"): Silverazo's own strings in `assets/i18n/{en,es,de}.json`, on top
//! of the shared strings of `azo_ui::i18n` (the texts of the shared widgets). English is the default and
//! the fallback for a missing key; a key missing everywhere is shown as is.

pub use azo_ui::i18n::LANGUAGES;

/// Silverazo's string files.
pub const STRINGS: azo_ui::i18n::Strings = azo_ui::i18n::Strings {
    en: include_str!("../../../assets/i18n/en.json"),
    es: include_str!("../../../assets/i18n/es.json"),
    de: include_str!("../../../assets/i18n/de.json"),
};

/// Selects the language (`en`, `es`, `de`). Call once at start; later calls are ignored.
pub fn init(code: &str) {
    azo_ui::i18n::init(code, STRINGS);
}

/// The text for `key` in the current language. Before [`init`] (tests): English.
pub fn tr(key: &str) -> &str {
    azo_ui::i18n::init("en", STRINGS);
    azo_ui::i18n::tr(key)
}

/// `tr(key)` with `{0}`, `{1}`, … replaced by `args`.
pub fn trf(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    azo_ui::i18n::init("en", STRINGS);
    azo_ui::i18n::trf(key, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `tr("…")` / `trf("…"` key used in the source exists (in Silverazo's or the shared files),
    /// and the language files have the same keys.
    #[test]
    fn all_keys_are_translated() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        let problems = azo_ui::i18n::check_strings(STRINGS, dir);
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn placeholders() {
        init("en");
        assert_eq!(trf("toast.exported", &[&"a.tif"]), "Exported a.tif");
    }
}
