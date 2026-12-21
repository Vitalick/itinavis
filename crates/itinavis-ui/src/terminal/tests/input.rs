use super::*;
use gpui_kit::{OperatingSystem, PlatformInfo, ScrollDelta, point};

#[gpui_kit::test]
async fn horizontal_shortcuts_reach_only_the_focused_shell(cx: &mut TestAppContext) {
    let term = focused_terminal(cx, OperatingSystem::Mac).await;
    for os in [
        OperatingSystem::Mac,
        OperatingSystem::Windows,
        OperatingSystem::Linux,
    ] {
        cx.set_platform_info(PlatformInfo { os, ..MAC });
        cx.update_window(term.window, |_, win, cx| {
            win.render_frame(cx);
            for (key, mac, other) in [
                ("alt-left", "\x1bb", "\x1b[1;3D"),
                ("alt-right", "\x1bf", "\x1b[1;3C"),
                ("cmd-left", "\x01", ""),
                ("cmd-right", "\x05", ""),
                ("alt-b", "\x1bb", "\x1bb"),
                ("alt-f", "\x1bf", "\x1bf"),
                ("ctrl-a", "\x01", "\x01"),
                ("ctrl-e", "\x05", "\x05"),
                ("ctrl-left", "\x1b[1;5D", "\x1b[1;5D"),
                ("alt-shift-right", "\x1b[1;4C", "\x1b[1;4C"),
                ("cmd-shift-left", "", ""),
            ] {
                let expected = if os == OperatingSystem::Mac {
                    mac
                } else {
                    other
                };
                win.press(key, cx);
                assert_eq!(
                    term.received.try_recv().ok().as_deref(),
                    (!expected.is_empty()).then_some(expected.as_bytes()),
                    "{os:?} {key}"
                );
                assert!(term.received.is_empty());
                assert!(term.shell.read(cx).focus.is_focused(win));
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn scrolling_follows_the_grid_and_the_current_terminal_mode(cx: &mut TestAppContext) {
    let term = focused_terminal(cx, OperatingSystem::Windows).await;
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        let height = term.shell.read(cx).pointer.grid.get().height;
        assert!(height > 0.);
        let pixels = |rows| ScrollDelta::Pixels(point(px(0.), px(height * rows)));
        let lines = |rows| ScrollDelta::Lines(point(0., rows));
        let offset = |cx: &gpui_kit::App| term.shell.read(cx).parser.screen().scrollback();
        let output = |data: &[u8], cx: &mut gpui_kit::App| {
            term.shell.update(cx, |s, _| s.parser.process(data));
        };
        output(&b"line\r\n".repeat(200), cx);
        for (delta, expected) in [
            (pixels(0.5), 0),
            (pixels(0.5), 1),
            (pixels(60.), 61),
            (lines(-5.), 56),
            (lines(-0.75), 56),
            (lines(-0.25), 55),
            (pixels(-100.), 0),
        ] {
            win.scroll("terminal-screen", delta, cx);
            assert_eq!(offset(cx), expected);
            assert!(term.received.is_empty());
        }

        output(b"\x1b[?1049h", cx);
        win.scroll("terminal-screen", lines(2.), cx);
        assert_eq!(term.received.try_recv().unwrap(), b"\x1b[A\x1b[A");
        output(b"\x1b[?1h", cx);
        win.scroll("terminal-screen", pixels(-1.), cx);
        assert_eq!(term.received.try_recv().unwrap(), b"\x1bOB");
        assert_eq!(offset(cx), 0);

        output(b"\x1b[?1000h\x1b[?1006h", cx);
        for (delta, prefix) in [
            (lines(3.), b"\x1b[<64;"),
            (lines(-3.), b"\x1b[<65;"),
            (pixels(0.5), b"\x1b[<64;"),
            (pixels(-0.5), b"\x1b[<65;"),
        ] {
            win.scroll("terminal-screen", delta, cx);
            let report = term.received.try_recv().unwrap();
            assert!(report.starts_with(prefix) && report.ends_with(b"M"));
            assert_eq!(report.iter().filter(|&&b| b == 27).count(), 1);
            assert!(term.received.is_empty());
        }
        output(b"\x1b[?1000l\x1b[?1049l", cx);
        win.scroll("terminal-screen", lines(1.), cx);
        assert_eq!(offset(cx), 1);
        assert!(term.received.is_empty());
    })
    .unwrap();
}
