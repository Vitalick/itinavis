use super::*;
use gpui_kit::{OperatingSystem, PlatformInfo, ScrollDelta, point};

#[gpui_kit::test]
async fn terminal_font_size_shortcuts_use_the_current_tab_and_resize_the_grid(
    cx: &mut TestAppContext,
) {
    use crate::terminal::FontSize;
    use itinavis_terminal::Selection;

    let term = focused_terminal(cx, OperatingSystem::Windows).await;
    let mut settings = Settings::default();
    let pixels = |cx: &gpui_kit::App| term.shell.read(cx).appearance.size.pixels();
    let before = cx
        .update_window(term.window, |_, win, cx| {
            win.render_frame(cx);
            win.simulate_next_frame(cx);
            let before = term.shell.read(cx).parser.screen().size();
            term.shell.update(cx, |s, cx| {
                s.parser.process(b"sample");
                s.pointer.selected = Some(Selection::new((0, 0), (0, 5), false));
                settings.terminal_font_size = 22;
                s.configure_terminal(&settings, cx);
            });
            assert_eq!(pixels(cx), 22);
            win.press("ctrl-=", cx);
            assert_eq!(pixels(cx), 23);
            win.press("ctrl-+", cx);
            assert_eq!(pixels(cx), 24);
            win.press("ctrl--", cx);
            assert_eq!(pixels(cx), 23);
            before
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        win.simulate_next_frame(cx);
        let s = term.shell.read(cx);
        let screen = s.parser.screen();
        assert!(
            screen.size().0 < before.0 && screen.size().1 < before.1,
            "{before:?} -> {:?}",
            screen.size()
        );
        assert_eq!(s.pointer.grid.get().height, 33.);
        assert_eq!(s.pointer.selected.unwrap().text(screen), "sample");
        assert_eq!(screen.cursor_position(), (0, 6));
        term.shell.update(cx, |s, cx| {
            settings.terminal_font_size = 16;
            s.configure_terminal(&settings, cx);
        });
        assert_eq!(pixels(cx), 23);
        win.press("ctrl-0", cx);
        assert_eq!(pixels(cx), 16);
        term.shell.update(cx, |s, cx| {
            s.set_ssh_font_size(FontSize::ssh(Some(20), Some(18)), cx);
            s.configure_terminal(&Settings::default(), cx);
        });
        assert_eq!(pixels(cx), 20);
        win.render_frame(cx);
        win.right_click("terminal-screen", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        win.within("popup-menu")
            .click("shortcut-Ctrl++ / Ctrl+=", cx);
        assert_eq!(pixels(cx), 21);
        term.shell.update(cx, |s, cx| {
            s.set_ssh_font_size(FontSize::ssh(None, Some(18)), cx);
        });
        assert_eq!(pixels(cx), 21);
    })
    .unwrap();
    cx.run_until_parked();
    for (os, plus, minus, reset) in [
        (OperatingSystem::Mac, "cmd-=", "cmd--", "cmd-shift-0"),
        (OperatingSystem::Linux, "ctrl-=", "ctrl--", "ctrl-0"),
    ] {
        cx.set_platform_info(PlatformInfo { os, ..MAC });
        cx.update_window(term.window, |_, win, cx| {
            win.render_frame(cx);
            assert!(term.shell.read(cx).focus.is_focused(win));
            if os == OperatingSystem::Mac {
                win.press("cmd-0", cx);
                assert_eq!(pixels(cx), 21);
            }
            win.press(reset, cx);
            assert_eq!(pixels(cx), 18);
            win.press(plus, cx);
            assert_eq!(pixels(cx), 19);
            win.press(minus, cx);
            assert_eq!(pixels(cx), 18);
            assert!(term.received.is_empty());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn terminal_zoom_preserves_wrapped_selection_and_restores_the_hidden_prompt(
    cx: &mut TestAppContext,
) {
    use itinavis_terminal::Selection;
    let term = focused_terminal(cx, OperatingSystem::Windows).await;
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        win.simulate_next_frame(cx);
        let (rows, cols) = term.shell.read(cx).parser.screen().size();
        let line = format!("{}marker", "x".repeat(usize::from(cols)));
        term.shell.update(cx, |s, _| {
            s.parser.process(&b"history\r\n".repeat(200));
            s.parser.process(format!("{line}\r\nready> ").as_bytes());
            s.pointer.selected = Some(Selection::new((rows - 2, 0), (rows - 2, 5), false));
        });
        let zoom = |win: &mut gpui_kit::Window, cx: &mut gpui_kit::App, key: &str| {
            win.press(key, cx);
            win.render_frame(cx);
            win.simulate_next_frame(cx);
        };
        for key in ["ctrl--", "ctrl--", "ctrl-0", "ctrl-=", "ctrl-=", "ctrl-0"] {
            zoom(win, cx, key);
            let s = term.shell.read(cx);
            let screen = s.parser.screen();
            assert_eq!(s.pointer.selected.unwrap().text(screen), "marker");
            assert_eq!(screen.cursor_position(), (screen.size().0 - 1, 7));
            assert!(screen.contents().ends_with(&format!("{line}\nready> ")));
        }
        term.shell
            .update(cx, |s, _| s.parser.process(b"\x1b[?1049hfull screen"));
        zoom(win, cx, "ctrl-=");
        assert!(term.shell.read(cx).parser.screen().alternate_screen());
        term.shell
            .update(cx, |s, _| s.parser.process(b"\x1b[?1049l"));
        zoom(win, cx, "ctrl-0");
        let screen = term.shell.read(cx).parser.screen();
        assert_eq!(screen.size(), (rows, cols));
        assert!(screen.contents().ends_with(&format!("{line}\nready> ")));
        assert!(term.received.is_empty());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn terminal_font_size_wheel_stays_local_with_scrollback_and_mouse_capture(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{Modifiers, PlatformInput, ScrollEvent, TouchPhase};
    let term = focused_terminal(cx, OperatingSystem::Windows).await;
    for os in [OperatingSystem::Windows, OperatingSystem::Mac] {
        cx.set_platform_info(PlatformInfo { os, ..MAC });
        cx.update_window(term.window, |_, win, cx| {
            win.render_frame(cx);
            let position = win.find("terminal-screen").bounds().center();
            let mut scroll = |delta, touch_phase, cx: &mut gpui_kit::App| {
                win.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        delta,
                        position,
                        touch_phase,
                        modifiers: Modifiers {
                            platform: os == OperatingSystem::Mac,
                            control: os != OperatingSystem::Mac,
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    cx,
                );
            };
            term.shell.update(cx, |s, _| {
                s.parser.process(&b"text\r\n".repeat(200));
                s.parser.screen_mut().set_scrollback(5);
            });
            let pixels = |cx: &gpui_kit::App| term.shell.read(cx).appearance.size.pixels();
            let start = pixels(cx);
            scroll(ScrollDelta::Lines(point(0., 3.)), TouchPhase::Moved, cx);
            assert_eq!(pixels(cx), start + 1);
            assert_eq!(term.shell.read(cx).parser.screen().scrollback(), 5);
            term.shell.update(cx, |s, _| {
                s.parser.process(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h")
            });
            let delta = ScrollDelta::Pixels(point(px(0.), px(-20.)));
            scroll(delta, TouchPhase::Started, cx);
            assert_eq!(pixels(cx), start + 1);
            scroll(delta, TouchPhase::Moved, cx);
            assert_eq!(pixels(cx), start);
            assert!(term.received.is_empty());
            term.shell
                .update(cx, |s, _| s.parser.process(b"\x1b[?1000l\x1b[?1049l"));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn terminal_pinch_reflows_history_without_sending_input(cx: &mut TestAppContext) {
    use gpui_kit::{PinchEvent, PlatformInput, TouchPhase};
    let term = focused_terminal(cx, OperatingSystem::Mac).await;
    for os in [OperatingSystem::Mac, OperatingSystem::Windows] {
        cx.set_platform_info(PlatformInfo { os, ..MAC });
        cx.update_window(term.window, |_, win, cx| {
            win.render_frame(cx);
            win.simulate_next_frame(cx);
            let position = win.find("terminal-screen").bounds().center();
            let pinch = |win: &mut gpui_kit::Window, cx: &mut gpui_kit::App, phase, delta| {
                win.dispatch_event(
                    PlatformInput::Pinch(PinchEvent {
                        position,
                        delta,
                        phase,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                win.simulate_next_frame(cx);
            };
            term.shell.update(cx, |s, _| {
                for n in 1..=100 {
                    s.parser.process(format!("line {n}\r\n").as_bytes());
                }
                s.parser.process(b"$ ");
                s.parser.screen_mut().set_scrollback(20);
            });
            let pixels = |cx: &gpui_kit::App| term.shell.read(cx).appearance.size.pixels();
            let screen = |cx: &gpui_kit::App| term.shell.read(cx).parser.screen().clone();
            let before = screen(cx);
            let first = before.rows(0, 20).next();
            assert_eq!(pixels(cx), 14);
            pinch(win, cx, TouchPhase::Started, 0.);
            for _ in 0..10 {
                pinch(win, cx, TouchPhase::Moved, 0.02);
            }
            pinch(win, cx, TouchPhase::Ended, 0.);
            assert_eq!(pixels(cx), 17);
            let smaller = screen(cx).size();
            assert!(
                smaller.0 < before.size().0 && smaller.1 < before.size().1,
                "{:?} -> {smaller:?} on {os:?}",
                before.size()
            );
            assert_eq!(screen(cx).rows(0, 20).next(), first);
            term.shell
                .update(cx, |s, _| s.parser.screen_mut().set_scrollback(0));
            pinch(win, cx, TouchPhase::Started, -0.3);
            pinch(win, cx, TouchPhase::Ended, 0.);
            assert_eq!(pixels(cx), 12);
            let resized = screen(cx);
            assert!(resized.size().0 > before.size().0);
            assert_eq!(resized.cursor_position(), (resized.size().0 - 1, 2));
            assert!(resized.contents().ends_with("line 100\n$ "));
            term.shell
                .update(cx, |s, _| s.parser.process(b"\x1b[?1049h\x1b[?1000h"));
            pinch(win, cx, TouchPhase::Started, 0.5);
            assert_eq!(pixels(cx), 18);
            pinch(win, cx, TouchPhase::Cancelled, 0.);
            assert_eq!(pixels(cx), 12);
            term.shell
                .update(cx, |s, _| s.parser.process(b"\x1b[?1000l\x1b[?1049l"));
            win.press(
                if os == OperatingSystem::Mac {
                    "cmd-shift-0"
                } else {
                    "ctrl-0"
                },
                cx,
            );
            assert_eq!(pixels(cx), 14);
            assert!(term.received.is_empty());
        })
        .unwrap();
    }
}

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
