//! Translations (BUILD_PLAN §9 "i18n"): every UI string is looked up by key in
//! `assets/i18n/{en,es,de}.json`. English is the default and the fallback for a missing key; a key missing
//! everywhere is shown as is. The language is chosen once at start (a change applies on the next launch).

use std::collections::HashMap;
use std::sync::OnceLock;

/// Languages offered in Preferences: (code, name in that language).
pub const LANGUAGES: &[(&str, &str)] = &[("en", "English"), ("es", "Español"), ("de", "Deutsch")];

const EN: &str = include_str!("../../../assets/i18n/en.json");
const ES: &str = include_str!("../../../assets/i18n/es.json");
const DE: &str = include_str!("../../../assets/i18n/de.json");

struct Tables {
    lang: HashMap<String, String>,
    en: HashMap<String, String>,
}

static TABLES: OnceLock<Tables> = OnceLock::new();

fn parse(json: &str) -> HashMap<String, String> {
    serde_json::from_str(json).unwrap_or_default()
}

/// Selects the language (`en`, `es`, `de`). Call once before the first [`tr`]; later calls are ignored.
pub fn init(code: &str) {
    let lang = match code {
        "es" => parse(ES),
        "de" => parse(DE),
        _ => HashMap::new(),
    };
    let _ = TABLES.set(Tables {
        lang,
        en: parse(EN),
    });
}

/// The text for `key` in the current language.
pub fn tr(key: &str) -> &str {
    let t = TABLES.get_or_init(|| Tables {
        lang: HashMap::new(),
        en: parse(EN),
    });
    t.lang
        .get(key)
        .or_else(|| t.en.get(key))
        .map(String::as_str)
        .unwrap_or(key)
}

/// `tr(key)` with `{0}`, `{1}`, … replaced by `args`.
pub fn trf(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = tr(key).to_string();
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("{{{i}}}"), &a.to_string());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Every `tr("…")` / `trf("…"` key used in the source exists in every language file, and the files
    /// have the same keys.
    #[test]
    fn all_keys_are_translated() {
        let en = parse(EN);
        let es = parse(ES);
        let de = parse(DE);
        assert!(!en.is_empty(), "en.json does not parse");
        let mut used = BTreeSet::new();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        for entry in std::fs::read_dir(dir).unwrap() {
            let src = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            for marker in ["tr(\"", "trf(\""] {
                for part in src.split(marker).skip(1) {
                    if let Some(end) = part.find('"') {
                        used.insert(part[..end].to_string());
                    }
                }
            }
        }
        // Only real keys (`group.name`); this skips the examples in doc comments.
        used.retain(|k| {
            k.contains('.')
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
        });
        for k in &used {
            assert!(en.contains_key(k), "key `{k}` missing in en.json");
        }
        for (name, table) in [("es", &es), ("de", &de)] {
            for k in en.keys() {
                assert!(table.contains_key(k), "key `{k}` missing in {name}.json");
            }
            for k in table.keys() {
                assert!(en.contains_key(k), "{name}.json has unknown key `{k}`");
            }
        }
    }

    #[test]
    fn placeholders() {
        init("en");
        assert_eq!(trf("toast.exported", &[&"a.tif"]), "Exported a.tif");
    }
}
