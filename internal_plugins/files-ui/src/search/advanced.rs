use super::query::{Attr, Encoding, ObjectKind, Units};
use super::{BLOCK, Batch, FIELDS, Query, Rules, Scan, contains, walk};
use crate::PaneOptions;
use itinavis_files::LocalFiles;
use itinavis_files::{Entry, Kind, Location};
use std::{collections::HashSet, path::Path, sync::Arc};

fn compile(fields: &[(usize, &str)], rules: Rules) -> Query {
    let mut values = [""; FIELDS.len()];
    for &(i, text) in fields {
        values[i] = text;
    }
    Query::compile(values, rules, HashSet::new()).unwrap()
}

fn run(folder: &Path, query: Query) -> Batch {
    let root = Location {
        source: Arc::new(LocalFiles),
        path: folder.to_owned(),
    };
    let (tx, rx) = async_channel::unbounded();
    walk(root, PaneOptions::default(), query, Scan::default(), tx);
    let mut result = Batch::default();
    while let Ok(batch) = rx.try_recv() {
        result.hits.extend(batch.hits);
        result.skipped += batch.skipped;
        result.problem = result.problem.or(batch.problem);
    }
    assert!(result.problem.is_none(), "{:?}", result.problem);
    result
}

#[test]
fn comparison_age_and_disabling_content_apply_to_the_compiled_query() {
    use super::query::SizeComparison;
    let rules = Rules {
        comparison: SizeComparison::Greater,
        unit: Units::KiB,
        without_text: true,
        text_regex: true,
        ..Default::default()
    };
    let q = compile(
        &[
            (1, "["),
            (2, "1"),
            (3, "bad hidden bound"),
            (9, "10"),
            (10, "2"),
        ],
        rules,
    );
    assert!(q.text.is_none());
    let accepts = |size, days| {
        let mut item = Entry::posix("report".into(), Kind::File, Some(size));
        item.metadata.modified =
            Some(std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86400u64));
        q.accepts(&item)
    };
    assert!(!accepts(1024, 5));
    assert!(accepts(1025, 5));
    assert!(!accepts(2048, 1));
    assert!(!accepts(2048, 14));
}

#[test]
fn relative_masks_exclusions_and_regular_expressions() {
    let q = compile(
        &[(0, r#"\src\**\"new *".rs *.ts | vendor\ *.test.ts"#)],
        Rules::default(),
    );
    let accepts = |name: &str| q.accepts(&Entry::posix(name.into(), Kind::File, None));
    assert!(accepts("src/new report.rs"));
    assert!(accepts("src/dir/deep/new report.rs"));
    assert!(!accepts("other/src/new report.rs"));
    assert!(accepts("src/abc.ts"));
    assert!(!accepts("src/abc.test.ts"));
    assert!(!q.descend(Path::new("other/vendor")));
    let q = compile(
        &[(0, r"^(a|b)\d+\.log$"), (6, "a*")],
        Rules {
            name_regex: true,
            ..Rules::default()
        },
    );
    assert!(!q.accepts(&Entry::posix("a10.log".into(), Kind::File, None)));
    assert!(q.accepts(&Entry::posix("nested/B15.LOG".into(), Kind::File, None)));
    let mut fields = [""; FIELDS.len()];
    fields[0] = "[";
    assert!(Query::compile(fields, q.rules, HashSet::new()).is_err());
}

#[test]
fn streamed_text_handles_encodings_whole_words_regex_and_hex() {
    let find = |text: &str, bytes: &[u8], rules| {
        let q = compile(&[(1, text)], rules);
        contains(bytes, q.text.as_ref().unwrap(), &Scan::default()).unwrap()
    };
    let encoded = "данные СТРОКА 123".to_owned();
    for (encoding, codec) in [
        (Encoding::Windows1251, encoding_rs::WINDOWS_1251),
        (Encoding::Dos866, encoding_rs::IBM866),
        (Encoding::Koi8R, encoding_rs::KOI8_R),
    ] {
        let bytes = codec.encode(&encoded).0;
        assert!(find(
            "строка",
            &bytes,
            Rules {
                encoding,
                whole_word: true,
                ..Default::default()
            }
        ));
    }
    let bytes: Vec<u8> = std::iter::once(0xfeff)
        .chain(encoded.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    assert!(find(
        r"строка\s+\d+",
        &bytes,
        Rules {
            text_regex: true,
            ..Default::default()
        }
    ));
    assert!(find(
        "ff fe ?? 04",
        &bytes,
        Rules {
            hex: true,
            ..Default::default()
        }
    ));
    let words = Rules {
        whole_word: true,
        ..Default::default()
    };
    assert!(find("row", b"1 row 2", words));
    assert!(!find("row", b"rows", words));
    let mut data = vec![b' '; BLOCK - 3];
    data.extend_from_slice(b"rows");
    assert!(!find("row", &data, words));
    assert!(find(
        "row",
        &data,
        Rules {
            negative: true,
            ..words
        }
    ));
    assert!(find(
        r"one\ttwo",
        b"one\ttwo",
        Rules {
            escapes: true,
            ..Default::default()
        }
    ));
    let mut fields = [""; FIELDS.len()];
    fields[1] = "E ?";
    assert!(
        Query::compile(
            fields,
            Rules {
                hex: true,
                ..Default::default()
            },
            HashSet::new()
        )
        .is_err()
    );
}

#[test]
fn combines_dates_units_file_type_and_native_attributes() {
    let q = compile(
        &[(2, "1"), (3, "2"), (7, "2020-03-01"), (8, "01.03.2020")],
        Rules {
            unit: Units::KiB,
            readonly: Attr::Required,
            hidden: Attr::Required,
            system: Attr::Excluded,
            archive_bit: Attr::Required,
            kind: ObjectKind::Files,
            ..Default::default()
        },
    );
    let mut item = Entry::posix(".example".into(), Kind::File, Some(1024));
    item.metadata.modified = Some(
        chrono::DateTime::parse_from_rfc3339("2020-03-01T12:00:00+00:00")
            .unwrap()
            .into(),
    );
    item.metadata.attributes = Some(0x21);
    assert!(q.visible(&item, PaneOptions::default()));
    assert!(q.accepts(&item));
    item.size = Some(2049);
    assert!(!q.accepts(&item));
    item.size = Some(2048);
    item.metadata.attributes = Some(0x20);
    assert!(!q.accepts(&item));
    item.metadata.attributes = Some(0x21);
    item.metadata.modified = Some(std::time::UNIX_EPOCH);
    assert!(!q.accepts(&item));
    let mut fields = [""; FIELDS.len()];
    fields[7] = "2024-02-31";
    assert!(Query::compile(fields, Rules::default(), HashSet::new()).is_err());
}

#[test]
fn search_scopes_selection_depth_lists_and_combined_duplicate_rules() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for (name, data) in [
        ("one/a.txt", "abcd"),
        ("two/a.bin", "abcd"),
        ("two/b.txt", "xyzw"),
        ("one/sub/a.log", "xyz"),
        ("other/file.txt", "other"),
    ] {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }
    std::fs::write(dir.join("list.txt"), "one\ntwo/a.bin\n").unwrap();
    let rules = Rules {
        kind: ObjectKind::Files,
        ..Default::default()
    };
    let mut q = compile(&[(0, "*.txt"), (5, "1")], rules);
    q.rules.selected = true;
    q.selection.insert(dir.join("one"));
    q.selection.insert(dir.join("list.txt"));
    let found = run(dir, q);
    assert_eq!(found.hits.len(), 2);
    assert!(found.hits.contains(&dir.join("one/a.txt")));
    let shallow = run(dir, compile(&[(4, "one;two"), (5, "0")], rules));
    assert_eq!(shallow.hits.len(), 3);
    let by_name = run(
        dir,
        compile(
            &[(4, "one;two")],
            Rules {
                dup_name: true,
                ignore_extension: true,
                ..rules
            },
        ),
    );
    assert_eq!(by_name.hits.len(), 3);
    let by_size = run(
        dir,
        compile(
            &[(4, "one;two")],
            Rules {
                dup_size: true,
                ..rules
            },
        ),
    );
    assert_eq!(by_size.hits.len(), 3);
    let both = Rules {
        dup_name: true,
        ignore_extension: true,
        dup_content: true,
        dup_size: true,
        ..rules
    };
    for roots in ["one;two;one/sub", "@list.txt"] {
        let duplicates = run(dir, compile(&[(4, roots)], both));
        assert_eq!(
            duplicates.hits,
            [dir.join("one/a.txt"), dir.join("two/a.bin")]
        );
    }
}
