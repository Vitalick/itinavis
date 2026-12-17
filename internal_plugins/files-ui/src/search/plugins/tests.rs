use super::{
    Criteria, Entry, Field, Kind, Location, Op, PaneOptions, Query, Rule, Scan, Spec, Test, walk,
};
use itinavis_files::LocalFiles;
use std::sync::Arc;

fn field(key: &str) -> Field {
    Field {
        name: key.into(),
        ..Default::default()
    }
}

fn rule(name: &str, op: Op, value: &str) -> Rule {
    Rule {
        field: field(name),
        op,
        value: value.into(),
    }
}

fn rules(any: bool, rules: Vec<Rule>) -> Spec {
    Spec {
        enabled: true,
        any,
        rules,
        ..Default::default()
    }
}

#[test]
fn literal_regex_case_and_missing_values_are_distinct() {
    let name = "Отчёт-5.TXT";
    for (op, value, expected) in [
        (Op::Contains, "отчёт", true),
        (Op::ContainsCase, "отчёт", false),
        (Op::Contains, ".*", false),
        (Op::NotContains, "TXT", false),
        (Op::NotContainsCase, "txt", true),
        (Op::Equal, "отчёт-5.txt", true),
        (Op::EqualCase, "отчёт-5.txt", false),
        (Op::NotEqual, "отчёт", true),
        (Op::NotEqualCase, name, false),
        (Op::Regex, r"^Отчёт-\d[.]TXT$", true),
        (Op::NotRegex, r"(?i)\.txt$", false),
    ] {
        let test = Test::compile(op, value).unwrap();
        assert_eq!(test.accepts(Some(name)), expected, "{op:?} {value}");
        assert!(!test.accepts(None));
    }
    assert!(
        Test::compile(Op::Greater, "10")
            .unwrap()
            .accepts(Some("100"))
    );
    assert!(!Test::compile(Op::Less, "10").unwrap().accepts(Some("100")));
    assert!(
        Test::compile(Op::LessEqual, "10")
            .unwrap()
            .accepts(Some("10"))
    );
    assert!(Test::compile(Op::GreaterEqual, "NaN").is_err());
    assert!(Test::compile(Op::Regex, "[").is_err());
    assert!(Test::compile(Op::Contains, "").is_err());
}

#[test]
fn mixed_fields_roundtrip_in_presets_and_apply_and_or() {
    let entry = Entry::posix("folder/report.csv".into(), Kind::File, Some(99));
    for any in [true, false] {
        let spec = rules(
            any,
            vec![
                rule("name", Op::Equal, "report"),
                rule("extension", Op::Equal, "CSV"),
                rule("size", Op::GreaterEqual, "100"),
            ],
        );
        let data = Criteria {
            plugins: spec,
            ..Default::default()
        };
        let saved = serde_json::to_string(&data).unwrap();
        let loaded: Criteria = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded, data);
        assert_eq!(
            loaded
                .plugins
                .compile(false, false)
                .unwrap()
                .accepts(&entry),
            any
        );
    }
    let old: Criteria = serde_json::from_str("{}").unwrap();
    assert!(old.plugins.compile(false, false).unwrap().accepts(&entry));
}

#[test]
fn external_and_native_metadata_never_run_for_remote_or_archive_entries() {
    let mut spec = rules(false, vec![rule("created", Op::Contains, "2024")]);
    assert!(spec.clone().compile(false, false).is_err());
    spec.rules[0].field.provider = "wdx-demo".into();
    assert_eq!(
        spec.clone().compile(false, false).err(),
        Some("search.plugin.error.local")
    );
    spec.enabled = false;
    spec.duplicate = spec.rules[0].field.clone();
    assert!(spec.clone().compile(false, false).is_ok());
    assert!(spec.compile(false, true).is_err());
}

#[test]
fn paired_extension_stays_in_the_same_directory_and_never_matches_itself() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("photo.final.jpg");
    std::fs::write(&source, []).unwrap();
    let entry = Entry::posix(source.clone(), Kind::File, Some(0));
    let query = |op, extension| rules(false, vec![rule("paired_extension", op, extension)]);
    let matches = |op, extension| {
        query(op, extension)
            .compile(true, false)
            .unwrap()
            .accepts(&entry)
    };
    assert!(!matches(Op::Equal, "jpg"));
    assert!(matches(Op::NotEqual, "xmp"));
    std::fs::write(source.with_extension("xmp"), []).unwrap();
    assert!(matches(Op::Equal, ".xmp"));
    assert!(!matches(Op::NotEqual, "xmp"));
    assert!(query(Op::Equal, "xmp").compile(false, false).is_err());
    for bad in ["", ":", "a/b", r"a\b", "..", "*.xmp", "x:secret"] {
        assert!(query(Op::Equal, bad).compile(true, false).is_err());
    }
    let len = source.to_string_lossy().chars().count().to_string();
    assert_eq!(super::fields::value(&entry, "length"), Some(len));
}

#[cfg(windows)]
#[test]
fn download_properties_use_a_bounded_local_zone_stream() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("photo.jpg");
    std::fs::write(&source, [7]).unwrap();
    let mut stream = source.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let origin = "[Other]\r\nZoneId=9\r\n[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.test/a?b=c\r\nReferrerUrl=https://example.test/\r\n";
    if std::fs::write(&stream, origin).is_err() {
        // A temporary drive can use a filesystem without named streams.
        return;
    }
    let entry = Entry::posix(source.clone(), Kind::File, Some(1));
    let value = |key| super::fields::value(&entry, key);
    assert!(value("short_name").is_some());
    assert_eq!(value("zone").as_deref(), Some("3"));
    assert_eq!(
        value("download_url").as_deref(),
        Some("https://example.test/a?b=c")
    );
    assert_eq!(
        value("referrer_url").as_deref(),
        Some("https://example.test/")
    );
    let spec = rules(false, vec![rule("zone", Op::Equal, "3")]);
    assert!(spec.compile(false, false).is_err());
    let padded = format!("{origin}{}", "x".repeat(8192));
    std::fs::write(&stream, padded).unwrap();
    assert_eq!(value("zone"), None);
    assert_eq!(std::fs::read(&source).unwrap(), [7]);
}

#[test]
fn plugin_duplicate_field_is_applied_after_name_and_size_filters() {
    let dir = tempfile::tempdir().unwrap();
    for file in ["a.txt", "b.TXT", "c.csv", "d.csv"] {
        std::fs::write(dir.path().join(file), [1]).unwrap();
    }
    let mut q = Query::new(["", "", "", ""], true, false).unwrap();
    q.rules.dup_plugin = true;
    q.rules.dup_size = true;
    let mut spec = rules(false, vec![rule("full_name", Op::NotRegex, r"^c\.")]);
    spec.duplicate = field("extension");
    q.plugins = spec.compile(true, true).unwrap();
    let (tx, rx) = async_channel::unbounded();
    let root = Location {
        path: dir.path().to_owned(),
        source: Arc::new(LocalFiles),
    };
    walk(root, PaneOptions::default(), q, Scan::default(), tx);
    let mut hits = Vec::new();
    while let Ok(batch) = rx.try_recv() {
        assert!(batch.problem.is_none());
        hits.extend(batch.hits);
    }
    assert_eq!(hits.len(), 2);
    assert!(hits.contains(&dir.path().join("a.txt")));
    assert!(hits.contains(&dir.path().join("b.TXT")));
}
