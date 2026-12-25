use super::{Choice, Kind, Row, cell_columns};
use gpui_kit::{TextRun, UnderlineStyle, font, rgb};

mod sessions;
#[cfg(windows)]
mod windows;

#[test]
fn powerline_fallback_preserves_columns_and_supported_glyphs() {
    let line = "界e\u{301}\u{e0a0}\u{e0b0}\u{e0b1}\u{e0b2}\u{e0b3}\u{e0b4}X";
    let mut parser = vt100::Parser::new(1, 16, 0);
    parser.process(line.as_bytes());
    let columns = cell_columns(parser.screen(), 0, line);
    let mut row = Row::default();
    row.reset(line);
    let start = line.find('\u{e0a0}').unwrap();
    row.push_with(
        TextRun {
            len: start,
            ..Default::default()
        },
        &columns,
        |_, _, _| unreachable!(),
    );
    row.push_with(
        TextRun {
            len: line.len() - start,
            color: rgb(0x123456).into(),
            ..Default::default()
        },
        &columns,
        |cell, _, _| match cell {
            "\u{e0b1}" | "\u{e0b4}" => Choice::Original,
            _ => Choice::Draw(cell.chars().next().unwrap()),
        },
    );
    assert_eq!(
        row.text,
        "界e\u{301}\u{2007}\u{2007}\u{e0b1}\u{2007}\u{2007}\u{e0b4}X"
    );
    assert_eq!(row.text.find('X'), line.find('X'));
    let cells: Vec<_> = row
        .icons
        .iter()
        .map(|s| (columns[s.byte], s.symbol, s.color))
        .collect();
    assert_eq!(
        cells,
        [
            (3, '\u{e0a0}', 0x123456),
            (4, '\u{e0b0}', 0x123456),
            (6, '\u{e0b2}', 0x123456),
            (7, '\u{e0b3}', 0x123456),
        ]
    );
    assert_eq!(parser.screen().contents(), line);
}

#[test]
fn missing_glyphs_use_whole_cells_and_preserve_styles() {
    let line = "A\u{e0a0}🙂👩‍💻→B";
    let mut parser = vt100::Parser::new(1, 16, 0);
    parser.process(line.as_bytes());
    let columns = cell_columns(parser.screen(), 0, line);
    let mut row = Row::default();
    row.reset(line);
    let primary = TextRun {
        font: font("Primary").bold(),
        len: line.len(),
        color: rgb(0x123456).into(),
        background_color: Some(rgb(0x345678).into()),
        underline: Some(UnderlineStyle::default()),
        ..Default::default()
    };
    row.push_with(primary.clone(), &columns, |cell, kind, _| {
        Choice::Installed(font(match (cell, kind) {
            ("\u{e0a0}", Kind::Icon) => "Powerline",
            ("🙂" | "👩‍💻", Kind::Emoji) => "Emoji",
            ("→", Kind::Symbol) => "Symbols",
            _ => panic!("unexpected cluster {cell:?}"),
        }))
    });
    assert_eq!(row.text, line);
    assert!(row.icons.is_empty());
    let mut byte = 0;
    let mut fields = Vec::new();
    for run in &row.runs {
        assert_eq!(run.color, primary.color);
        assert_eq!(run.background_color, primary.background_color);
        assert_eq!(run.underline, primary.underline);
        fields.push((
            columns[byte],
            &line[byte..byte + run.len],
            run.font.family.as_ref(),
        ));
        byte += run.len;
    }
    assert_eq!(
        fields,
        [
            (0, "A", "Primary"),
            (1, "\u{e0a0}", "Powerline"),
            (2, "🙂", "Emoji"),
            (4, "👩‍💻", "Emoji"),
            (6, "→", "Symbols"),
            (7, "B", "Primary"),
        ]
    );
}
