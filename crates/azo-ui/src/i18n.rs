//! Translations (Silverazo BUILD_PLAN §9 "i18n"): every UI string is looked up by key. Two layers:
//! the app's own string files (registered with [`init`]) and the shared strings of this crate
//! (`assets/i18n/{en,es,de}.json`, the texts of the shared widgets). Lookup order: app in the chosen
//! language, shared in the chosen language, app in English, shared in English, then the key itself.
//! The language is chosen once at start (a change applies on the next launch).

use std::collections::HashMap;
use std::sync::OnceLock;

/// Languages offered in Preferences: (code, name in that language).
pub const LANGUAGES: &[(&str, &str)] = &[("en", "English"), ("es", "Español"), ("de", "Deutsch")];

/// The shared strings.
pub const SHARED: Strings = Strings {
    en: include_str!("../assets/i18n/en.json"),
    es: include_str!("../assets/i18n/es.json"),
    de: include_str!("../assets/i18n/de.json"),
};

/// One app's string files (JSON objects `key → text`), usually `include_str!`ed.
#[derive(Clone, Copy, Debug)]
pub struct Strings {
    pub en: &'static str,
    pub es: &'static str,
    pub de: &'static str,
}

impl Strings {
    /// No strings.
    pub const EMPTY: Strings = Strings {
        en: "{}",
        es: "{}",
        de: "{}",
    };

    fn get(&self, code: &str) -> &'static str {
        match code {
            "es" => self.es,
            "de" => self.de,
            _ => self.en,
        }
    }
}

struct Tables {
    /// Chosen language first, then English.
    layers: Vec<HashMap<String, String>>,
}

impl Tables {
    fn new(code: &str, s: Strings) -> Self {
        let mut layers = Vec::new();
        if code != "en" {
            layers.push(parse(s.get(code)));
        }
        layers.push(parse(s.en));
        Self { layers }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.layers
            .iter()
            .find_map(|l| l.get(key))
            .map(String::as_str)
    }
}

static LANG: OnceLock<String> = OnceLock::new();
static APP: OnceLock<Tables> = OnceLock::new();
static SHARED_TABLES: OnceLock<Tables> = OnceLock::new();

/// Parses one string file (an empty table when it does not parse; a test checks every file).
pub fn parse(json: &str) -> HashMap<String, String> {
    serde_json::from_str(json).unwrap_or_default()
}

/// Selects the language (`en`, `es`, `de`) and registers the app's strings. Call once at start, before
/// the first [`tr`]; later calls change nothing. Returns false when the app's strings were already set.
pub fn init(code: &str, app: Strings) -> bool {
    let _ = LANG.set(code.to_string());
    let code = LANG.get().map(String::as_str).unwrap_or("en");
    APP.set(Tables::new(code, app)).is_ok()
}

fn lang() -> &'static str {
    LANG.get().map(String::as_str).unwrap_or("en")
}

/// The text for `key` in the current language: the app's strings first, then the shared ones (no key is
/// in both: [`check_strings`]). Before [`init`]: English, shared strings only.
pub fn tr(key: &str) -> &str {
    APP.get()
        .and_then(|t| t.get(key))
        .or_else(|| {
            SHARED_TABLES
                .get_or_init(|| Tables::new(lang(), SHARED))
                .get(key)
        })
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

/// Keys used as `tr("…")` / `trf("…"` in the `.rs` files of `dir` (only real keys `group.name`).
/// For each app's "every key is translated" test.
pub fn keys_used_in(dir: &std::path::Path) -> std::collections::BTreeSet<String> {
    let mut used = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(src) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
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
    used
}

/// Checks an app's string files: every key used in `src_dir` exists in English (app or shared), the
/// three languages have the same keys, and no app key repeats a shared one. Returns the problems.
pub fn check_strings(app: Strings, src_dir: &std::path::Path) -> Vec<String> {
    let mut problems = Vec::new();
    let (en, shared) = (parse(app.en), parse(SHARED.en));
    if en.is_empty() && app.en.trim() != "{}" {
        problems.push("en.json does not parse".into());
    }
    for k in keys_used_in(src_dir) {
        if !en.contains_key(&k) && !shared.contains_key(&k) {
            problems.push(format!("key `{k}` missing in en.json"));
        }
    }
    for k in en.keys() {
        if shared.contains_key(k) {
            problems.push(format!("key `{k}` is also a shared key"));
        }
    }
    for (name, json) in [("es", app.es), ("de", app.de)] {
        let table = parse(json);
        for k in en.keys() {
            if !table.contains_key(k) {
                problems.push(format!("key `{k}` missing in {name}.json"));
            }
        }
        for k in table.keys() {
            if !en.contains_key(k) {
                problems.push(format!("{name}.json has unknown key `{k}`"));
            }
        }
    }
    problems.sort();
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shared files cover the keys used in this crate and agree with each other.
    #[test]
    fn shared_keys_are_translated() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        // Checked as if they were an app's files, against an empty shared layer.
        let used = keys_used_in(dir);
        let en = parse(SHARED.en);
        assert!(!en.is_empty());
        for k in &used {
            assert!(en.contains_key(k), "key `{k}` missing in shared en.json");
        }
        for (name, json) in [("es", SHARED.es), ("de", SHARED.de)] {
            let t = parse(json);
            assert_eq!(
                t.keys().collect::<std::collections::BTreeSet<_>>(),
                en.keys().collect(),
                "{name}.json"
            );
        }
    }

    #[test]
    fn layers_fall_back_in_order() {
        let app = Strings {
            en: r#"{"a.x": "app en", "a.only_en": "only en"}"#,
            es: r#"{"a.x": "app es"}"#,
            de: "{}",
        };
        let t = Tables::new("es", app);
        assert_eq!(t.get("a.x"), Some("app es"));
        assert_eq!(t.get("a.only_en"), Some("only en"));
        assert_eq!(t.get("nope"), None);
        assert!(Tables::new("de", SHARED).get("zoom.fit").is_some());
    }
}
