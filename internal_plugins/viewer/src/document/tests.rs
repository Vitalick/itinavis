use super::*;

#[test]
fn remembers_only_explicit_choices_for_the_same_file_type() {
    let mut rules = Rules::default();
    assert!(rules.remember);
    let key = |kind, name| Rules::mode_key(Some(kind), Path::new(name)).unwrap();
    let yaml = rules
        .formats
        .iter()
        .position(|f| f.kind == Kind::Yaml)
        .unwrap();
    assert_eq!(rules.formats[yaml].mode, Mode::Source);
    assert!(rules.record_mode(&key(Kind::Yaml, "settings.YML"), Some(Mode::Formatted)));
    assert!(rules.record_mode(&key(Kind::Json, "data.json"), Some(Mode::Both)));
    assert_eq!(
        rules.last_mode(&key(Kind::Yaml, "second.yaml")),
        Some(Mode::Formatted)
    );
    assert_eq!(
        rules.last_mode(&key(Kind::Json, "data.JSON")),
        Some(Mode::Both)
    );
    assert_eq!(rules.last_mode(&key(Kind::Toml, "data.toml")), None);
    assert_ne!(key(Kind::Web, "main.js"), key(Kind::Web, "main.css"));
    assert_ne!(key(Kind::Table, "data.csv"), key(Kind::Table, "data.jsonl"));
    assert_eq!(
        Rules::mode_key(None, Path::new("dir/sample.CUSTOM")).as_deref(),
        Some("extension.custom")
    );
    rules.remember = false;
    assert_eq!(rules.last_mode("json"), None);
    assert!(!rules.record_mode("json", Some(Mode::Source)));
    rules.remember = true;
    rules.set_default_mode(yaml, Mode::Source);
    assert_eq!(rules.last_mode("yaml"), None);
    assert_eq!(rules.last_mode("json"), Some(Mode::Both));
}

#[test]
fn document_plugins_follow_availability_without_losing_rules() {
    let mut rules = Rules::default();
    rules.formats[0].patterns.push_str(", *");
    for (index, (kind, file)) in [
        (Kind::Markdown, "README"),
        (Kind::Json, "items.json"),
        (Kind::Toml, "config.toml"),
        (Kind::Yaml, "settings.yml"),
        (Kind::Table, "data.ndjson"),
        (Kind::Web, "main.min.css"),
    ]
    .into_iter()
    .enumerate()
    {
        rules.formats[index].mode = Mode::Both;
        let expected = kind.available().then_some((kind, Mode::Both));
        for remote in [false, true] {
            let selected = rules.choose(Path::new(file), remote);
            assert_eq!(selected.map(|r| (r.kind, r.mode)), expected);
        }
        let result = Document::parse(kind, kind.sample());
        if kind.available() {
            let doc = result.unwrap();
            if kind == Kind::Table {
                assert_eq!(doc.title, "CSV");
                assert!(doc.table.is_some());
            } else {
                assert_eq!(doc.title, kind.name());
            }
            if kind == Kind::Web {
                assert!(doc.web.unwrap().formatted.unwrap().contains("sum("));
            } else {
                assert!(!doc.rows.is_empty());
            }
        } else {
            assert_eq!(result.unwrap_err(), "plugin_unavailable");
        }
        let rule = &rules.formats[index];
        assert!(rule.enabled);
        assert_eq!(rule.mode, Mode::Both);
        assert!(!rule.patterns.is_empty());
    }
}

#[test]
fn oversized_sources_never_reach_a_parser() {
    for rule in Rules::default().formats {
        let max = if rule.kind == Kind::Web {
            wire::web::MAX_SOURCE
        } else {
            MAX_BYTES
        };
        let large = " ".repeat(max + 1);
        assert_eq!(Document::parse(rule.kind, &large).unwrap_err(), "limit");
    }
}

#[test]
fn markdown_omits_incomplete_headings_in_a_partial_preview() {
    let doc = Document::preview(Kind::Markdown, "# One\n\n## Two\n# Thre", "md", true).unwrap();
    assert_eq!(doc.rows.len(), 2);
    assert_eq!(doc.rows[1].line, 3);
}

#[test]
fn markdown_grid_limits_extreme_width_even_with_tiny_cells() {
    let columns = 1801;
    let src = format!("{}|\n{}|\n", "|x".repeat(columns), "|---".repeat(columns));
    assert_eq!(
        Document::parse(Kind::Markdown, &src).err().as_deref(),
        Some("limit")
    );
}

#[test]
fn markdown_grid_keeps_source_rows_in_a_filtered_or_truncated_document() {
    let src = "# Тест\n\n|Field|Rate|\n|:--|--:|\n|**alpha**|10|\n|a\\|б|20|\n\n| Next |\n| -- |\n| data |\n| unfinished";
    let doc = Document::preview(Kind::Markdown, src, "md", true).unwrap();
    assert_eq!(doc.grid_widths[&1], [5, 4]);
    assert_eq!(doc.grid_widths[&4], [4]);
    assert_eq!(doc.rows.len(), 6);
    let row = &doc.rows[3];
    let grid = row.grid.as_ref().unwrap();
    assert_eq!(grid.header, 1);
    assert_eq!(row.line, 6);
    assert_eq!(grid.cells[1].align, wire::grid::Align::Right);
    assert_eq!(&row.text[grid.cells[0].range.clone()], "a|б");
    assert_eq!(doc.matching("A|Б", &Default::default()), [3]);
}

#[test]
fn csv_and_map_visitors_transfer_the_full_data_through_the_native_abi() {
    if Kind::Table.available() {
        let doc =
            Document::preview(Kind::Table, "id;name\n20;Яна\n3;Ева\n9;Par", "csv", true).unwrap();
        let table = doc.table.unwrap();
        assert_eq!(table.cells.len(), 2);
        assert_eq!(table.columns[1].title, "name");
        assert_eq!(table.visible("ева", None), [1]);
        assert_eq!(doc.rows[1].line, 3);
    }
    if Kind::Web.available() {
        let doc = Document::preview(Kind::Web, "p{color:red}", "CSS", false).unwrap();
        assert!(doc.web.unwrap().formatted.unwrap().contains("color: red"));
        let files =
            web::sources(r#"{"version":3,"sources":["x.ts"],"sourcesContent":["let n:number;"]}"#)
                .unwrap();
        assert_eq!(files[0].name, "x.ts");
        assert_eq!(files[0].text, "let n:number;");
    }
}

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
