use std::collections::BTreeSet;
use std::fs;

#[test]
fn each_module_translates_the_same_keys_in_both_languages() {
    let mut keys = BTreeSet::new();
    for entry in fs::read_dir("locales").unwrap() {
        let path = entry.unwrap().path();
        let module = path.to_str().unwrap();
        for file in ["en.yml", "ru.yml"] {
            assert!(path.join(file).is_file(), "missing {file} in {module}");
        }
        // Check the source messages before fallback can hide a missing translation.
        let locales = rust_i18n::try_load_locales(module, |_| false, true).unwrap();
        let en = &locales["en"];
        let ru = &locales["ru"];
        assert!(!en.is_empty(), "{module}");
        assert_eq!(en.len(), ru.len(), "{module}");
        for (key, text) in en {
            assert!(key.contains('.'), "ungrouped key {key} in {module}");
            assert!(keys.insert(key.clone()), "duplicate key {key} in {module}");
            assert!(!text.trim().is_empty(), "empty English text for {key}");
            assert!(
                ru.get(key).is_some_and(|s| !s.trim().is_empty()),
                "missing Russian text for {key} in {module}"
            );
            assert_eq!(
                text.matches("{enter_key}").count(),
                ru[key].matches("{enter_key}").count(),
                "inconsistent Enter key placeholders in {key}"
            );
        }
    }
    assert!(!keys.is_empty());
}

#[test]
fn lookups_resolve_nested_messages_across_modules() {
    let catalogs = rust_i18n::try_load_locales("locales", |_| false, true).unwrap();
    for lang in ["ru", "en"] {
        rust_i18n::set_locale(lang);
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
