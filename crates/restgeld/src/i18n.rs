//! Interface language (app-shell: Interface language).
//!
//! Texts live in `locales/de.yml` and `locales/en.yml` (flat `key: value` lines) and are looked
//! up with `rust_i18n::t!`. German is the reference catalogue.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    De,
    En,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Language::De => "de",
            Language::En => "en",
        }
    }

    /// German for locales starting with "de", English otherwise.
    pub fn from_locale(locale: &str) -> Self {
        if locale.trim().to_ascii_lowercase().starts_with("de") { Language::De } else { Language::En }
    }

    /// Reads the POSIX locale variables in their order of precedence.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Self {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|k| get(k).filter(|v| !v.is_empty()))
            .map_or(Language::En, |v| Self::from_locale(&v))
    }

    /// Makes this the language of all `t!` lookups.
    pub fn activate(self) {
        rust_i18n::set_locale(self.code());
    }
}

/// The `t!` locale is process-global; tests that switch or read it hold this lock.
#[cfg(test)]
pub(crate) fn locale_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn keys(file: &str) -> BTreeSet<String> {
        file.lines()
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
            .map(|l| l.split_once(':').expect("flat `key: value` lines").0.trim().to_owned())
            .collect()
    }

    /// Every `<part>.de.yml` / `de.yml` has an English twin with the same keys, and no key is
    /// defined in two parts.
    #[test]
    fn catalogues_have_identical_keys() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
        let mut all_de = BTreeSet::new();
        let mut parts = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            let Some(stem) = name.strip_suffix("de.yml") else { continue };
            parts += 1;
            let de = keys(&std::fs::read_to_string(&path).unwrap());
            let en = keys(&std::fs::read_to_string(dir.join(format!("{stem}en.yml"))).unwrap());
            let only_de: Vec<_> = de.difference(&en).collect();
            let only_en: Vec<_> = en.difference(&de).collect();
            assert!(
                only_de.is_empty() && only_en.is_empty(),
                "{name}: only in de: {only_de:?}, only in en: {only_en:?}"
            );
            for k in de {
                assert!(all_de.insert(k.clone()), "key {k} is defined in two files");
            }
        }
        assert!(parts >= 1);
    }

    #[test]
    fn locale_detection() {
        assert_eq!(Language::from_locale("de_DE.UTF-8"), Language::De);
        assert_eq!(Language::from_locale("de_AT"), Language::De);
        assert_eq!(Language::from_locale("en_GB.UTF-8"), Language::En);
        assert_eq!(Language::from_locale("C"), Language::En);
    }

    #[test]
    fn env_precedence() {
        let env = |k: &str| match k {
            "LC_ALL" => Some(String::new()),
            "LC_MESSAGES" => Some("de_DE.UTF-8".into()),
            "LANG" => Some("en_US.UTF-8".into()),
            _ => None,
        };
        assert_eq!(Language::from_env(env), Language::De);
        assert_eq!(Language::from_env(|_| None), Language::En);
    }

    #[test]
    fn lookup_switches_language() {
        let _lock = locale_lock();
        Language::En.activate();
        assert_eq!(rust_i18n::t!("nav.overview"), "Overview");
        Language::De.activate();
        assert_eq!(rust_i18n::t!("nav.overview"), "Übersicht");
    }
}
