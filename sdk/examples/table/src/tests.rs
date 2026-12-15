use super::preview;
use itinavis_viewer_sdk::{LIMIT, OUTPUT_LIMIT, VERSION, decode};

#[test]
fn headers_escaped_fields_and_line_breaks_survive() {
    let source = "\u{FEFF}id,name,comment\r\n1,\"Женя, Б.\",\"first\r\nsecond \"\"line\"\"\"\r\n";
    let (label, body) = preview(source.as_bytes(), false).unwrap();
    assert_eq!(label, "CSV");
    assert!(
        body.contains("id") && body.contains("Женя, Б.") && body.contains("first↵second \"line\"")
    );
    let (label, body) = preview(b"a;b\n1;3,5\n2;4,2\n", false).unwrap();
    assert_eq!(label, "CSV (;)");
    assert!(body.contains("3,5"));
    let (label, body) = preview(b"a\tb\n1\t\"a,b\"\n", false).unwrap();
    assert_eq!(label, "TSV");
    assert!(body.contains("a,b"));
}

#[test]
fn skips_a_cut_record_including_quoted_newlines_and_partial_unicode() {
    let mut bytes = b"id,value\n1,good\n2,\"first\npartial\n".to_vec();
    let (label, body) = preview(&bytes, true).unwrap();
    assert_eq!(label, "CSV");
    assert!(body.contains("good") && !body.contains("partial"));
    bytes.push(0xd0);
    let (_, body) = preview(&bytes, true).unwrap();
    assert!(!body.contains("first"));
    assert!(preview(&bytes, false).is_err());
}

#[test]
fn json_lines_merge_sparse_keys_preserve_numbers_and_escape_controls() {
    let mut bytes = br#"{"user":"a","value":1234567890123456789012345}
{"value":3,"extra":"x\nz\u0001"}
{"extra":{"nested":true}}
"#
    .to_vec();
    bytes.extend_from_slice(b"{\"never\":");
    let (label, body) = preview(&bytes, true).unwrap();
    assert_eq!(label, "JSONL");
    for expected in [
        "user",
        "value",
        "extra",
        "1234567890123456789012345",
        "x↵z�",
        r#"{"nested":true}"#,
    ] {
        assert!(body.contains(expected), "{body}");
    }
    assert!(!body.contains("never"));
    assert!(preview(&bytes, false).is_err());
}

#[test]
fn wide_and_dense_sources_fit_the_sdk_limit() {
    for s in [
        "a,".repeat(8000),
        "0,1,2,3\n".repeat(2000),
        "\u{200d},".repeat(4000),
        "\0,\0\n".repeat(4000),
    ] {
        assert!(s.len() <= LIMIT);
        let (label, body) = preview(s.as_bytes(), false).unwrap();
        let reply = format!("{VERSION}\n{label}\n{body}");
        assert!(reply.len() <= OUTPUT_LIMIT);
        decode(reply.as_bytes()).unwrap();
    }
}
