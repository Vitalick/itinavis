use super::*;
use vt100::Parser;

mod symbols;

#[test]
fn resize_keeps_the_prompt_at_the_bottom_and_restores_history() {
    let mut p = Parser::new(4, 20, 100);
    for i in 1..=12 {
        p.process(format!("{i:02} history line\r\n").as_bytes());
    }
    p.process(b"$ ");
    let original = history::History::capture(p.screen_mut()).text();
    p.screen_mut().set_size(7, 24);
    assert_eq!(p.screen().cursor_position(), (6, 2));
    assert!(p.screen().contents().starts_with("07 history line\n"));
    p.screen_mut().set_size(3, 10);
    assert_eq!(p.screen().contents(), "12 history line\n$ ");
    assert!(p.screen().row_wrapped(0));
    p.screen_mut().set_size(4, 20);
    assert_eq!(history::History::capture(p.screen_mut()).text(), original);
    assert_eq!(p.screen().cursor_position(), (3, 2));
}

#[test]
fn resize_uses_spare_rows_and_keeps_a_pending_wrap() {
    let mut p = Parser::new(4, 20, 2);
    p.process(b"12345678901234567890");
    p.screen_mut().set_size(4, 10);
    assert_eq!(p.screen().contents(), "12345678901234567890");
    assert_eq!(p.screen().cursor_position(), (1, 10));
    p.process(b"!");
    assert_eq!(p.screen().contents(), "12345678901234567890!");
    assert_eq!(p.screen().cursor_position(), (2, 1));
    p.process(b"\r\n1\r\n2\r\n3\r\n4\r\n5");
    p.screen_mut().set_size(2, 12);
    p.screen_mut().set_scrollback(usize::MAX);
    assert_eq!(p.screen().scrollback(), 2);
    assert_eq!(p.screen().contents(), "2\n3");
}

#[test]
fn resize_preserves_the_top_of_scrollback_and_the_hidden_shell() {
    let mut p = Parser::new(3, 20, 20);
    p.process(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\n$ ");
    p.screen_mut().set_scrollback(3);
    p.screen_mut().set_size(4, 14);
    assert_eq!(p.screen().contents(), "two\nthree\nfour\nfive");
    p.screen_mut().set_scrollback(0);
    p.process(b"\x1b[?1049h\x1b[?1000htop\x1b[3;1Hbottom");
    p.screen_mut().set_size(3, 10);
    assert!(p.screen().alternate_screen());
    assert_eq!(p.screen().contents(), "top\n\nbottom");
    p.process(b"\x1b[?1000l\x1b[?1049lcmd");
    assert_eq!(p.screen().contents(), "five\nsix\n$ cmd");
}

#[test]
fn resize_rejoins_soft_wraps_and_keeps_styled_wide_cells_and_pending_input() {
    let mut p = Parser::new(5, 12, 20);
    p.process("123456789\x1b[31m界a\u{301}bcdef\x1b[m\r\n$ \x1b[".as_bytes());
    p.screen_mut().set_size(5, 10);
    assert_eq!(p.screen().cell(1, 0).unwrap().contents(), "界");
    assert!(p.screen().cell(1, 1).unwrap().is_wide_continuation());
    assert_eq!(p.screen().cell(1, 2).unwrap().fgcolor(), Color::Idx(1));
    p.screen_mut().set_size(5, 24);
    p.process(b"32mok");
    assert_eq!(p.screen().contents(), "123456789界a\u{301}bcdef\n$ ok");
    assert_eq!(p.screen().cell(1, 2).unwrap().fgcolor(), Color::Idx(2));
    assert_eq!(p.screen().cursor_position(), (1, 4));
}

#[test]
fn history_prediction_is_dim_until_reset_or_repainted() {
    for scheme in [Scheme::Light, Scheme::Dark] {
        let palette = scheme.palette(0, 0, false);
        let mut parser = Parser::new(1, 80, 0);
        // PSReadLine 2.4.5 InlineView uses bright white, dim, italic.
        parser.process(b"echo itin\x1b[97;2;3mavis-history\x1b[22;23mX");
        let (text, runs) = palette.render(parser.screen(), false);
        assert_eq!(text, "echo itinavis-historyX");
        let (range, suffix) = &runs[0];
        assert_eq!(&text[range.clone()], "avis-history");
        assert!(suffix.is_italic());
        assert_legible(*suffix);
        let fill = luminance(suffix.background);
        assert!(
            contrast(luminance(suffix.foreground), fill)
                < contrast(luminance(palette.plain.foreground), fill)
        );
        let [_, r, g, b] = suffix.foreground.to_be_bytes();
        assert!(r.abs_diff(g) <= 8 && g.abs_diff(b) <= 8);
        let normal = palette.style(parser.screen().cell(0, 21).unwrap(), false);
        assert_eq!(normal.foreground, palette.ink[15]);
        assert!(!normal.is_italic());

        for line in ["echo itinavis-history", "echo other"] {
            parser.process(format!("\r\x1b[0m\x1b[K{line}").as_bytes());
            assert_eq!(
                palette.render(parser.screen(), false),
                (line.into(), vec![])
            );
        }
    }
}

#[test]
fn dim_tracks_sgr_intensity_without_overriding_explicit_colors_or_concealment() {
    let mut parser = Parser::new(1, 80, 0);
    parser.process(b"\x1b[2mD\x1b[22mN\x1b[38;2;255;64;32mA\x1b[2mB\x1b[22mC\x1b[0;2;31;41mH");
    for scheme in [Scheme::Light, Scheme::Dark] {
        let palette = scheme.palette(0, 0, false);
        let style = |col| palette.style(parser.screen().cell(0, col).unwrap(), false);
        assert_ne!(style(0), palette.plain);
        assert_legible(style(0));
        assert_eq!(style(1), palette.plain);
        assert_eq!(style(2), style(4));
        assert!(style(3).foreground >> 16 > style(3).foreground & 255);
        assert_legible(style(3));
        assert_eq!(style(5).foreground, style(5).background);
    }
}

#[test]
fn powerline_fills_keep_segment_colors_and_copy_as_original_characters() {
    let mut parser = Parser::new(1, 24, 0);
    parser.process(
        "\x1b[40mA\x1b[30;44m\u{e0b0}\x1b[39mB\x1b[34;40m\u{e0b0}\x1b[39mC\x1b[30;49m\u{e0b0}X\u{e0b2}".as_bytes(),
    );
    let screen = parser.screen();
    for scheme in [Scheme::Light, Scheme::Dark] {
        let palette = scheme.palette(0, 0, false);
        let style = |col| palette.style(screen.cell(0, col).unwrap(), false);
        for col in [1, 3, 5] {
            assert_eq!(style(col).foreground, style(col - 1).background);
            assert_eq!(style(col).background, style(col + 1).background);
        }
        assert_eq!(style(7).foreground, style(0).background);
        assert_legible(style(6));
        let selection = Selection::new((0, 0), (0, 7), false);
        let (text, runs) = palette.render_selected(screen, false, Some(selection));
        assert_eq!(text, "A\u{e0b0}B\u{e0b0}C\u{e0b0}X\u{e0b2}");
        assert_eq!(selection.text(screen), text);
        for (_, style) in runs {
            assert_legible(style);
        }
    }
}

#[test]
fn session_colors_override_builtins_and_repair_low_contrast_without_mutating_the_palette() {
    let mut ansi = DARK;
    ansi[1] = 0xffae77;
    ansi[9] = 0x121212;
    let palette = Scheme::Light.palette_with(
        0,
        0,
        false,
        PaletteOverrides {
            foreground: Some(0xabcdef),
            background: Some(0x121212),
            ansi: Some(ansi),
        },
    );
    let mut parser = Parser::new(1, 8, 0);
    parser.process(b"A\x1b[31mB\x1b[91mC\x1b[0;101mD");
    let style = |col| palette.style(parser.screen().cell(0, col).unwrap(), false);
    assert_eq!(style(0).foreground, 0xabcdef);
    assert_eq!(style(0).background, 0x121212);
    assert_eq!(style(1).foreground, ansi[1]);
    assert_legible(style(2));
    assert_eq!(style(3).background, ansi[9]);
    assert_legible(style(3));
    assert_eq!(palette.ansi_colors(), ansi);
    assert_eq!(Scheme::Light.palette(0, 0, false).ansi_colors(), LIGHT);
}

#[test]
fn psreadline_ansi_ink_and_default_text_on_ansi_fills_are_legible() {
    assert_eq!(Scheme::default(), Scheme::Dark);
    for scheme in Scheme::ALL.into_iter().chain([
        Scheme::custom("#271047", "FBF5FC").unwrap(),
        Scheme::custom("EDECF3", "19193C").unwrap(),
    ]) {
        for (text, canvas, dark) in [(0x1e2736, 0xffffff, false), (0xf2effa, 0x181d25, true)] {
            let palette = scheme.palette(text, canvas, dark);
            let mut parser = Parser::new(1, 80, 0);
            for i in 0..16 {
                parser.process(format!("\x1b[0;38;5;{i}mX\x1b[7mI\x1b[0;48;5;{i}mY").as_bytes());
            }
            for i in 0..48 {
                let cell = parser.screen().cell(0, i).unwrap();
                for cursor in [false, true] {
                    let style = palette.style(cell, cursor);
                    assert!(
                        contrast(luminance(style.foreground), luminance(style.background)) >= 4.5,
                        "{scheme:?}, cell {i}, cursor {cursor} rendered as {style:?}"
                    );
                }
            }
            let (_, runs) = palette.render_selected(
                parser.screen(),
                true,
                Some(Selection::new((0, 0), (0, 48), false)),
            );
            assert!(runs.iter().all(|(_, style)| contrast(
                luminance(style.foreground),
                luminance(style.background)
            ) >= 4.5));
        }
    }
}

#[test]
fn custom_scheme_preserves_legible_colors_and_repairs_bright_truecolor_text() {
    for bad in ["#zzz", "FFF", "abcdef0", "#FFFFFF", "fffff0", "+00000"] {
        assert!(Scheme::custom(bad, "#ffffff").is_none());
    }
    let scheme = Scheme::custom("#080706", "FFFFFF").unwrap();
    assert_eq!(scheme.custom_rgb(), Some((0x080706, 0xffffff)));
    let mut parser = Parser::new(1, 12, 0);
    parser.process(b"\x1b[97mA\x1b[44mB\x1b[0;38;2;254;254;254mC");
    let palette = scheme.palette(0, 0, true);
    let rendered = |column| palette.style(parser.screen().cell(0, column).unwrap(), false);
    assert_eq!(rendered(0).foreground, 0x080706);
    assert_eq!(rendered(1).foreground, 0xffffff);
    assert_eq!(rendered(1).background, LIGHT[4]);
    assert_ne!(rendered(2).foreground, 0xfefefe);
    assert_eq!(rendered(2).background, 0xffffff);
    assert_legible(rendered(2));
}

fn assert_legible(style: Style) {
    assert!(
        contrast(luminance(style.foreground), luminance(style.background)) >= MIN_TEXT,
        "{style:?}"
    );
}

#[test]
fn theme_and_terminal_colors_stay_legible_on_both_canvases() {
    let mut parser = Parser::new(1, 1200, 0);
    for i in 0..=255 {
        parser.process(format!("\x1b[0;38;5;{i}mX\x1b[7mI\x1b[0;48;5;{i}mY\x1b[7mI").as_bytes());
    }
    for code in [
        "38;2;255;255;255",
        "38;2;0;0;0",
        "48;2;255;255;255",
        "48;2;0;0;0",
        "38;2;219;4;4;48;2;208;8;12",
        "38;5;18;48;5;19",
        "93;47",
    ] {
        parser.process(format!("\x1b[0;{code}mX\x1b[7mI").as_bytes());
    }
    for (ink, fill, dark) in [
        (0xffffff, 0xffffff, false),
        (0x020202, 0x010101, true),
        (0xededed, 0x202020, true),
        (0x282828, 0xfefefe, false),
    ] {
        let palette = Scheme::Theme.palette(ink, fill, dark);
        assert_eq!(palette.plain.background, fill);
        assert_legible(palette.plain);
        for col in 0..parser.screen().cursor_position().1 {
            let cell = parser.screen().cell(0, col).unwrap();
            let style = palette.style(cell, false);
            assert_legible(style);
            let cursor = palette.style(cell, true);
            assert_legible(cursor);
            assert!(contrast(luminance(cursor.background), luminance(style.background)) >= 3.);
        }
    }
}

#[test]
fn explicit_matching_colors_stay_concealed_under_selection_and_cursor() {
    let mut parser = Parser::new(1, 12, 0);
    parser.process(b"\x1b[37;47mA\x1b[38;5;23;48;5;23mB\x1b[7;38;2;0;1;2;48;2;0;1;2mC\r");
    let palette = Scheme::Light.palette(0, 0, false);
    for col in 0..3 {
        let cell = parser.screen().cell(0, col).unwrap();
        for cursor in [false, true] {
            let style = palette.style(cell, cursor);
            assert_eq!(style.foreground, style.background);
        }
    }
    let (_, runs) = palette.render_selected(
        parser.screen(),
        true,
        Some(Selection::new((0, 0), (0, 2), false)),
    );
    assert!(
        runs.iter()
            .all(|(_, style)| style.foreground == style.background)
    );
}

#[test]
fn schemes_round_trip_and_only_theme_tracks_the_application() {
    assert_eq!(Scheme::from_key("unknown"), Scheme::Theme);
    for scheme in Scheme::ALL {
        assert_eq!(Scheme::from_key(scheme.key()), scheme);
        let day = scheme.palette(0x16181d, 0xfffffa, false);
        let night = scheme.palette(0xfafafa, 0x121212, true);
        assert_ne!(day.plain.foreground(), day.plain.background());
        if scheme == Scheme::Theme {
            assert_eq!(day.plain.foreground(), 0x16181d);
            assert_eq!(night.plain.background(), 0x121212);
            assert_ne!(day.ansi, night.ansi);
        } else {
            assert_eq!(day.plain, night.plain);
            assert_eq!(day.ansi, night.ansi);
        }
    }
}

#[test]
fn indexed_colors_cover_ansi_cube_and_gray_ramp() {
    let palette = Scheme::Dark.palette(0, 0, true);
    let indexed = |i| palette.color(Color::Idx(i), 0);
    for i in 0..16 {
        assert_eq!(indexed(i), DARK[usize::from(i)]);
    }
    assert_eq!(indexed(16), 0x000000);
    assert_eq!(indexed(67), 0x5f87af);
    assert_eq!(indexed(231), 0xffffff);
    assert_eq!(indexed(232), 0x080808);
    assert_eq!(indexed(255), 0xeeeeee);
}

#[test]
fn contiguous_utf8_runs_preserve_backgrounds_and_inverse_video() {
    let mut parser = Parser::new(1, 24, 0);
    parser.process("\x1b[1;31;48;5;67mЯ界 \x1b[7mA\x1b[0;38;2;3;4;5mB\x1b[0;44m  ".as_bytes());
    let palette = Scheme::Dark.palette(0, 0, true);
    let (text, runs) = palette.render(parser.screen(), false);
    assert_eq!(text, "Я界 AB  ");
    assert_eq!(runs.len(), 4);
    assert_eq!(&text[runs[0].0.clone()], "Я界 ");
    assert_legible(runs[0].1);
    assert_eq!(runs[0].1.background(), 0x5f87af);
    assert!(runs[0].1.is_bold());
    assert_eq!(runs[1].1.foreground(), 0x5f87af);
    assert_eq!(runs[1].1.background(), runs[0].1.foreground());
    assert_legible(runs[2].1);
    assert!(!runs[2].1.is_bold());
    assert_eq!(runs[3].1.background(), DARK[4]);
    assert_eq!(&text[runs[3].0.clone()], "  ");
}

#[test]
fn cursor_respects_visibility_scrollback_and_pending_wrap() {
    let mut parser = Parser::new(1, 4, 8);
    let palette = Scheme::Amber.palette(0, 0, false);
    parser.process(b"test");
    let (text, runs) = palette.render(parser.screen(), true);
    assert_eq!(text, "test");
    assert_eq!(runs[0].0, 3..4);
    assert_eq!(runs[0].1.background(), palette.plain.foreground());
    assert!(palette.render(parser.screen(), false).1.is_empty());
    parser.process(b"\x1b[?25l");
    assert!(palette.render(parser.screen(), true).1.is_empty());
    parser.process(b"\x1b[?25h\r\n");
    assert_eq!(palette.render(parser.screen(), true).0, " ");
    parser.screen_mut().set_scrollback(1);
    let (text, runs) = palette.render(parser.screen(), true);
    assert_eq!(text, "test");
    assert!(runs.is_empty());
}

#[test]
fn repaint_keeps_truecolor_and_marks_the_whole_wide_cursor_cell() {
    let mut parser = Parser::new(1, 8, 0);
    parser.process("\x1b[38;2;200;90;0;48;2;0;30;120mX\x1b[0;32mY\x1b[0;7m界\x1b[D".as_bytes());
    let day = Scheme::Light.palette(0, 0, false);
    let night = Scheme::Dark.palette(0, 0, true);
    let (text, runs) = day.render(parser.screen(), true);
    let (repainted, night_runs) = night.render(parser.screen(), true);
    assert_eq!(text, "XY界");
    assert_eq!(repainted, text);
    assert_eq!(runs[0].1.background(), 0x001e78);
    assert_eq!(runs[0], night_runs[0]);
    assert_ne!(runs[1].1, night_runs[1].1);
    assert_eq!(&text[runs[2].0.clone()], "界");
    assert_ne!(runs[2].1.background(), day.plain.background());
    assert_ne!(runs[2].1.background(), day.plain.foreground());
}

#[test]
fn profile_colors_and_blinks_are_independent_of_terminal_contents() {
    let mut p = Parser::new(1, 24, 0);
    p.process(b"\x1b[1mA\x1b[31mB\x1b[5mC\x1b[25mD\x1b[0mE");
    let screen = p.screen();
    let options = TextOptions {
        bold: false,
        bright_bold: true,
        blink: true,
        dynamic: false,
        bold_color: Some(0x123456),
        selection: Some(0xbadbee),
        cursor: Some(0x112233),
        ..Default::default()
    };
    let mut palette = Scheme::Dark.styled_palette(0, 0, true, Default::default(), options);
    let cell = |x| screen.cell(0, x).unwrap();
    assert_eq!(palette.style(cell(0), false).foreground, 0x123456);
    assert_eq!(palette.style(cell(1), false).foreground, DARK[9]);
    assert!(!palette.style(cell(1), false).bold);
    assert_eq!(palette.style(cell(0), true).background, 0x112233);
    let selected =
        palette.render_selected(screen, false, Some(Selection::new((0, 0), (0, 1), false)));
    assert_eq!(selected.1[0].1.background, 0xbadbee);
    palette.set_blink_hidden(true);
    assert_eq!(palette.render(screen, false).0, "AB DE");
    assert_eq!(screen.contents(), "ABCDE");
    palette.set_blink_hidden(false);
    assert_eq!(palette.render(screen, false).0, "ABCDE");
    let mut copied = Parser::new(1, 24, 0);
    copied.process(&screen.contents_formatted());
    assert!(copied.screen().cell(0, 2).unwrap().blink());
    assert!(!copied.screen().cell(0, 3).unwrap().blink());
    palette.options.ansi = false;
    assert_eq!(palette.style(cell(1), false).foreground, 0x123456);
}
