use std::collections::BTreeSet;
use std::fs;

#[test]
fn each_module_translates_the_same_keys_and_placeholders() {
    let mut keys = BTreeSet::new();
    for entry in fs::read_dir("locales").unwrap() {
        let path = entry.unwrap().path();
        let module = path.to_str().unwrap();
        for file in ["en.yml", "ru.yml", "zh.yml"] {
            assert!(path.join(file).is_file(), "missing {file} in {module}");
        }
        // Check the source messages before fallback can hide a missing translation.
        let locales = rust_i18n::try_load_locales(module, |_| false, true).unwrap();
        let en = &locales["en"];
        assert!(!en.is_empty(), "{module}");
        for lang in ["ru", "zh"] {
            assert_eq!(en.len(), locales[lang].len(), "{module} in {lang}");
        }
        for (key, text) in en {
            assert!(key.contains('.'), "ungrouped key {key} in {module}");
            assert!(keys.insert(key.clone()), "duplicate key {key} in {module}");
            assert!(!text.trim().is_empty(), "empty English text for {key}");
            for lang in ["ru", "zh"] {
                let translated = locales[lang]
                    .get(key)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| panic!("missing {lang} text for {key} in {module}"));
                assert_eq!(
                    placeholders(text),
                    placeholders(translated),
                    "inconsistent placeholders in {lang} for {key}"
                );
            }
        }
    }
    assert!(!keys.is_empty());
}

fn placeholders(text: &str) -> Vec<&str> {
    let mut names: Vec<_> = text
        .split('{')
        .skip(1)
        .filter_map(|s| s.split_once('}').map(|(name, _)| name))
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn lookups_resolve_nested_messages_across_modules() {
    let catalogs = rust_i18n::try_load_locales("locales", |_| false, true).unwrap();
    for (locale, lang) in [("ru", "ru"), ("zh-CN", "zh"), ("en", "en")] {
        rust_i18n::set_locale(locale);
        for (key, text) in &catalogs[lang] {
            let actual = itinavis::label(key);
            // macOS rewrites inline keyboard shortcuts after translation.
            if cfg!(target_os = "macos") && text.contains('+') {
                assert_ne!(actual, *key, "{lang}: {key}");
            } else {
                let expected = text.replace("{enter_key}", &itinavis::shortcut("Enter"));
                assert_eq!(actual, expected, "{lang}: {key}");
            }
        }
    }
}
