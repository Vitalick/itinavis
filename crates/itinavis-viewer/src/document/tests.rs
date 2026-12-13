use super::*;

#[test]
fn markdown_limits_apply_to_quotes_and_inline_formatting() {
    let quotes = format!("{}body", "> ".repeat(4096));
    let emphasis = format!("{0}body{0}", "*".repeat(256));
    for input in [quotes, emphasis] {
        assert_eq!(
            Document::parse(Kind::Markdown, &input).unwrap_err(),
            "limit"
        );
    }
}

#[test]
fn markdown_preserves_lists_code_and_reference_link_locations() {
    let doc = Document::parse(
        Kind::Markdown,
        "3. First\n   - Nested\n4. [**Second**][target]\n\n```rs\nlet a = 1;\n```\n\n[target]: https://example.org",
    ).unwrap();
    assert_eq!(doc.rows[0].title, "3.");
    assert_eq!(doc.rows[1].depth, 2);
    assert_eq!(doc.rows[2].title, "4.");
    assert_eq!(doc.rows[2].line, 3);
    assert_eq!(
        doc.rows[2].links,
        [("Second".into(), "https://example.org".into())]
    );
    assert_eq!(doc.rows[3].style, Style::Code);
    assert_eq!(doc.rows[3].title, "rs");
    assert_eq!((doc.rows[3].line, doc.rows[3].end_line), (5, Some(7)));
}

#[test]
fn json_positions_follow_tokens_instead_of_reserialized_text() {
    let doc = Document::parse(
        Kind::Json,
        r#"
[
  {"ключ": 1.50e+03},
  {"\u0061": "key",
   "key":
     123456789012345678901234567890,
   "key": 2},
  []
]"#,
    )
    .unwrap();
    assert_eq!(
        doc.rows.iter().map(|r| r.line).collect::<Vec<_>>(),
        [2, 3, 3, 4, 4, 5, 7, 8]
    );
    assert_eq!(doc.rows[2].text, "1.50e+03");
    assert_eq!(doc.rows[4].path, "$[1].a");
    assert_eq!(doc.rows[5].text, "123456789012345678901234567890");
    assert_eq!(doc.rows[5].end_line, Some(6));
    assert_eq!(doc.rows[6].text, "2");
    assert_eq!(doc.rows[0].end_line, Some(9));
    let deep = format!("{}1{}", "[".repeat(4096), "]".repeat(4096));
    assert_eq!(Document::parse(Kind::Json, &deep).unwrap_err(), "limit");
}

#[test]
fn toml_preserves_special_values_real_keys_and_original_lines() {
    let doc = Document::parse(
        Kind::Toml,
        r#"# port
[service]
name = "port"
port = 0xff
"$__toml_private_datetime" = "user data"
enabled = true
values = [
   -inf,
   nan,
   { start = 2026-12-13 }
]

[[worker]]
name = "first"
[[worker]]
name = "second"
"#,
    )
    .unwrap();
    let row = |path: &str| doc.rows.iter().find(|r| r.path == path).unwrap();
    assert_eq!(row("$.service.port").line, 4);
    assert_eq!(row("$.service.port").text, "0xff");
    assert_eq!(row("$.service.enabled").text, "true");
    assert_eq!(row("$.service.values[0]").text, "-inf");
    assert_eq!(row("$.service.values[1]").text, "nan");
    assert_eq!(row("$.service.values[2].start").text, "2026-12-13");
    assert_eq!(row("$.service.values[2].start").line, 10);
    assert_eq!(row("$.service.values").end_line, Some(11));
    assert_eq!(row("$.worker[1]").line, 15);
    assert_eq!(row("$.worker[1].name").line, 16);
}

#[test]
fn heading_tables_tasks_and_web_links_are_inert_by_default() {
    let doc=Document::parse(Kind::Markdown,"# Test\n\n- [x] Done\n\n[one](https://example.org) [two](file:///bad) ![pic](https://example.org/bad.png)\n\nA | B\n--|--\nx | y\n\n> note").unwrap();
    assert_eq!(doc.rows[0].style, Style::Heading(1));
    assert!(doc.rows.iter().any(|r| r.title == "☑"));
    assert!(doc.rows.iter().any(|r| r.style == Style::Table));
    assert!(doc.rows.iter().any(|r| r.style == Style::Quote));
    assert_eq!(doc.rows.iter().map(|r| r.links.len()).sum::<usize>(), 1);
}

#[test]
fn json_tree_and_search_retain_source_order_and_line() {
    let input = "{\n  \"z\": [true, {\"key\": 4}],\n  \"a\": null\n}";
    let doc = Document::parse(Kind::Json, input).unwrap();
    assert_eq!(doc.rows[1].title, "z");
    assert_eq!(doc.rows[4].path, "$.z[1].key");
    assert_eq!(doc.rows[5].line, 3);
    let hidden = [1].into_iter().collect();
    assert_eq!(doc.matching("", &hidden), [0, 1, 5]);
    assert_eq!(doc.matching("KEY", &hidden), [4]);
    assert!(Document::parse(Kind::Json, "{]").is_err());
}

#[test]
fn dates_arrays_multidoc_yaml_and_aliases() {
    let toml = Document::parse(Kind::Toml, "# test\n[[person]]\ndate = 2026-12-13").unwrap();
    assert!(
        toml.rows
            .iter()
            .any(|r| r.path == "$.person[0].date" && r.text.contains("2026-12-13"))
    );
    let yaml = Document::parse(
        Kind::Yaml,
        "---\nx: &x [1, 2]\ny: *x\n---\nx: |\n  hello\n  world",
    )
    .unwrap();
    assert_eq!(yaml.rows.iter().filter(|r| r.depth == 0).count(), 2);
    assert!(yaml.rows.iter().any(|r| r.text.starts_with('*')));
    assert!(yaml.rows.iter().any(|r| r.text.contains("hello\nworld")));
    assert!(
        Document::parse(
            Kind::Yaml,
            &format!("{}a{}", "[".repeat(55), "]".repeat(55))
        )
        .is_err()
    );
}

#[test]
fn associations_apply_only_within_scope_and_concrete_rules_win() {
    let mut rules = Rules::default();
    rules.formats[0].patterns = "*, README".into();
    assert_eq!(
        rules.choose(Path::new("x.JSON"), true).unwrap().kind,
        Kind::Json
    );
    rules.formats[1].scope = Scope::Local;
    assert_eq!(
        rules.choose(Path::new("x.json"), true).unwrap().kind,
        Kind::Markdown
    );
    rules.formats[0].enabled = false;
    assert!(rules.choose(Path::new("README"), false).is_none());
    assert!(crate::text_fragment(b"hello\0", false).is_none());
}
