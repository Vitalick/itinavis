use crate::{Scheme, Selection};
use vt100::Parser;

#[test]
fn streamed_prompt_symbols_preserve_grid_cursor_and_copy() {
    let palette = Scheme::Dark.palette(0, 0, true);
    for (symbol, width) in [
        ("\u{e0a0}", 1),
        ("\u{e0b0}", 1),
        ("\u{f126}", 1),
        ("→", 1),
        ("🙂", 2),
        ("👩‍💻", 2),
        ("👩🏾‍💻", 2),
        ("👨‍👩‍👧‍👦", 2),
        ("🇨🇦", 2),
        ("❤️", 2),
        ("e\u{301}", 1),
    ] {
        let line = format!("A{symbol}B");
        let mut p = Parser::new(2, 12, 0);
        for byte in line.as_bytes() {
            p.process(std::slice::from_ref(byte));
        }
        let screen = p.screen();
        assert_eq!(screen.cursor_position(), (0, width + 2), "{line}");
        assert_eq!(screen.cell(0, 1).unwrap().contents(), symbol);
        assert_eq!(screen.cell(0, 1 + width).unwrap().contents(), "B");
        assert_eq!(
            palette
                .render_selected(screen, false, None)
                .0
                .lines()
                .next(),
            Some(line.as_str())
        );
        for block in [false, true] {
            let all = Selection::new((0, 0), (0, width + 1), block);
            assert_eq!(all.text(screen), line);
            let end = Selection::new((0, width), (0, width), block);
            assert_eq!(end.text(screen), symbol);
        }
    }
}

#[test]
fn emoji_stay_together_at_the_margin_and_through_reflow() {
    for emoji in ["👩‍💻", "✌🏾", "❤️", "🇨🇦"] {
        for cols in [2, 3] {
            let mut p = Parser::new(4, cols, 10);
            p.process(format!("A\x1b[31m{emoji}\x1b[mB").as_bytes());
            let (row, col) = if cols == 2 { (1, 0) } else { (0, 1) };
            let cell = p.screen().cell(row, col).unwrap();
            assert_eq!(cell.contents(), emoji);
            assert_eq!(cell.fgcolor(), vt100::Color::Idx(1));
            let selection = Selection::new((row, col + 1), (row, col + 1), false);
            let resized = Selection::resize_screen(p.screen_mut(), 4, 12, Some(selection)).unwrap();
            assert_eq!(resized.text(p.screen()), emoji);
            assert_eq!(p.screen().contents(), format!("A{emoji}B"));
            assert_eq!(p.screen().cursor_position(), (0, 4));
        }
    }
}

#[test]
fn adjacent_symbols_and_text_after_a_joiner_keep_their_own_cells() {
    let mut p = Parser::new(2, 20, 0);
    p.process("🙂🙂👩‍A🇺🇸🇨🇦B".as_bytes());
    assert_eq!(p.screen().cursor_position(), (0, 12));
    assert_eq!(p.screen().cell(0, 6).unwrap().contents(), "A");
    assert_eq!(p.screen().cell(0, 9).unwrap().contents(), "🇨🇦");
    p.process(b"\r\x1b[10GXY");
    assert_eq!(p.screen().contents(), "🙂🙂👩‍A🇺🇸XYB");
}

#[test]
fn emoji_expanding_at_the_last_column_can_scroll_a_single_row() {
    let mut p = Parser::new(1, 2, 4);
    p.process("A❤️".as_bytes());
    assert_eq!(p.screen().contents(), "❤️");
    assert_eq!(p.screen().cursor_position(), (0, 2));
    p.screen_mut().set_scrollback(1);
    assert_eq!(p.screen().contents(), "A");
}
