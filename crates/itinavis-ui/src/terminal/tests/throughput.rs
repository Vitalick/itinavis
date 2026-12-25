use super::super::{Appearance, Scheme, frame::Display, screen_text};
use super::*;
use gpui_kit::{
    App, Context, Entity, IntoElement, ParentElement, Render, Styled, WeakEntity, Window, div,
};
use std::{fmt::Write as _, time::Instant};

#[gpui_kit::test]
fn saturated_output_leaves_time_for_paint_then_resumes_immediate_echo(cx: &mut TestAppContext) {
    let (input, _received) = async_channel::bounded(2);
    let (tx, output) = async_channel::bounded(700);
    let shell = cx.new(|cx| {
        Shell::new(
            Loopback { input, output },
            "monitor".into(),
            WeakEntity::new_invalid(),
            cx,
        )
    });
    for _ in 0..640 {
        tx.try_send(b"\x1b[0m".to_vec()).unwrap();
    }
    tx.try_send(b"ready".to_vec()).unwrap();
    cx.run_until_parked();
    assert!(
        !tx.is_empty(),
        "a saturated PTY must let the runnable queue drain"
    );
    for _ in 0..8 {
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(2));
        cx.run_until_parked();
        if tx.is_empty() {
            break;
        }
    }
    assert!(tx.is_empty());
    // No clock advancement here. Even after saturation, each isolated
    // keystroke's echo must be available immediately.
    let mut expected = String::from("ready");
    for letter in b"interactive" {
        tx.try_send(vec![*letter]).unwrap();
        cx.run_until_parked();
        expected.push(char::from(*letter));
        cx.update(|cx| assert_eq!(shell.read(cx).parser.screen().contents(), expected));
    }
}

#[gpui_kit::test]
async fn bursts_preserve_vt_replies_recording_and_interactive_keys(cx: &mut TestAppContext) {
    use std::{cell::Cell, rc::Rc};
    let (input, received) = async_channel::bounded(16);
    let (tx, output) = async_channel::bounded(512);
    let (log, logged) = async_channel::bounded(512);
    let (window, shell) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| {
                    Shell::new(
                        Loopback { input, output },
                        "monitor".into(),
                        WeakEntity::new_invalid(),
                        cx,
                    )
                })
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        win.render_frame(cx);
        win.simulate_next_frame(cx);
        shell.update(cx, |s, cx| {
            win.focus(&s.focus, cx);
            s.recording = Some(log);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let notices = Rc::new(Cell::new(0));
    let _observe = cx.update(|cx| {
        let notices = notices.clone();
        cx.observe(&shell, move |_, _| notices.set(notices.get() + 1))
    });
    let data = format!(
        "\x1b[?1049h\x1b[?1h{}\x1b[H\x1b[38;2;9;72;100mЯ界e\u{301}\x1b[0m\x1b[6n\x1b[5n\x1b]7;file:///work\x07",
        "\x1b[0m".repeat(76)
    );
    for &byte in data.as_bytes() {
        tx.try_send(vec![byte]).unwrap();
    }
    cx.run_until_parked();
    assert!(notices.get() > 1 && notices.get() < data.len() / 2);
    let recorded = std::iter::from_fn(|| logged.try_recv().ok())
        .flatten()
        .collect::<Vec<_>>();
    assert_eq!(recorded, data.as_bytes());
    assert_eq!(received.try_recv().unwrap(), b"\x1b[1;5R");
    assert_eq!(received.try_recv().unwrap(), b"\x1b[0n");
    cx.update_window(window, |_, win, cx| {
        let view = shell.read(cx);
        assert_eq!(view.parser.screen().contents(), "Я界e\u{301}");
        assert_eq!(
            view.reported_folder().unwrap().unwrap(),
            std::path::Path::new("/work")
        );
        win.render_frame(cx);
        win.press("up", cx);
        win.press("tab", cx);
        win.press("ctrl-c", cx);
    })
    .unwrap();
    assert_eq!(received.try_recv().unwrap(), b"\x1bOA");
    assert_eq!(received.try_recv().unwrap(), b"\t");
    assert_eq!(received.try_recv().unwrap(), [3]);
    drop(tx);
    cx.run_until_parked();
    cx.update(|cx| assert!(shell.read(cx).closed));
}

#[gpui_kit::test]
async fn monitor_rebind_discards_old_window_resize_and_paints_new_output(cx: &mut TestAppContext) {
    let (input, received) = async_channel::bounded(2);
    let (tx, output) = async_channel::bounded(2);
    let (old, shell) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| {
                    Shell::new(
                        Loopback { input, output },
                        "monitor".into(),
                        WeakEntity::new_invalid(),
                        cx,
                    )
                })
            })
        })
        .await
        .unwrap();
    let colored = |win: &Window, color: u32| {
        win.painted_quads()
            .iter()
            .any(|q| q.background.as_solid() == Some(gpui_kit::rgb(color).into()))
    };
    tx.try_send(b"\x1b[?1049h\x1b[?25l\x1b[48;2;41;53;67m  ".to_vec())
        .unwrap();
    cx.run_until_parked();
    cx.simulate_window_resize(old, size(px(620.), px(490.)));
    cx.update_window(old, |_, win, cx| {
        win.render_frame(cx);
        assert!(colored(win, 0x293543));
    })
    .unwrap();
    let (new, shell) = cx
        .update(|cx| {
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                shell.update(cx, |s, cx| s.rebind(WeakEntity::new_invalid(), win, cx));
                shell
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(new, size(px(1200.), px(830.)));
    let size = cx
        .update_window(new, |_, win, cx| {
            win.render_frame(cx);
            win.simulate_next_frame(cx);
            shell.read(cx).parser.screen().size()
        })
        .unwrap();
    cx.update_window(old, |_, win, cx| {
        win.simulate_next_frame(cx);
        assert_eq!(shell.read(cx).parser.screen().size(), size);
        win.remove_window();
    })
    .unwrap();
    tx.try_send(b"\x1b[H\x1b[48;2;51;73;83m  ".to_vec())
        .unwrap();
    cx.run_until_parked();
    cx.update_window(new, |_, win, cx| {
        win.activate_window();
        win.focus(&shell.read(cx).focus.clone(), cx);
        win.render_frame(cx);
        assert!(colored(win, 0x334953));
        assert!(!colored(win, 0x293543));
        win.press("tab", cx);
        win.press("ctrl-c", cx);
    })
    .unwrap();
    assert_eq!(received.try_recv().unwrap(), b"\t");
    assert_eq!(received.try_recv().unwrap(), [3]);
}

fn monitor(rows: u16, cols: u16, tick: u16) -> Vec<u8> {
    let mut frame = String::from("\x1b[?25l");
    for row in 1..=rows {
        write!(&mut frame, "\x1b[{row};1H\x1b[0m\x1b[K").unwrap();
        if row <= rows / 3 {
            for cpu in [row, row + rows / 3] {
                let load = (u32::from(cpu) * 79 + u32::from(tick) * 13) % 101;
                let span = usize::from(cols / 2).saturating_sub(14);
                let green = span * load as usize / 130;
                let red = span * load as usize / 500;
                write!(
                    &mut frame,
                    "\x1b[36m{cpu:3}[\x1b[32m{}\x1b[31m{}\x1b[0m{} {load:3}%]  ",
                    "|".repeat(green),
                    "|".repeat(red),
                    " ".repeat(span - green - red)
                )
                .unwrap();
            }
        } else {
            let load = (u32::from(row) * 89 + u32::from(tick)) % 101;
            write!(&mut frame, "\x1b[1;32m{row:7} \x1b[0;36mworker \x1b[0m 20   0 \x1b[33m1024M\x1b[0m 24M  1M \x1b[32mR {load:3}% \x1b[0m00:{tick:02} \x1b[36m/usr/local/bin/\x1b[0mservice {row}").unwrap();
        }
    }
    frame.into_bytes()
}

struct Monitor {
    parser: vt100::Parser,
    display: Option<Display>,
}

impl Render for Monitor {
    fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let screen = self.parser.screen();
        let palette = Scheme::Dark.palette(0, 0, true);
        let appearance = Appearance::default();
        let text = match &mut self.display {
            Some(display) => display.view(
                screen,
                crate::terminal::frame::CursorState::Active,
                &palette,
                None,
                &appearance,
                win,
            ),
            None => screen_text(screen, true, &palette, None, &appearance),
        };
        div()
            .size_full()
            .bg(gpui_kit::rgb(palette.plain().background()))
            .text_color(gpui_kit::rgb(palette.plain().foreground()))
            .child(text.relative().size_full())
    }
}

fn sample(cx: &mut App) -> Entity<Monitor> {
    cx.new(|_| Monitor {
        parser: vt100::Parser::new(48, 190, 0),
        display: None,
    })
}

fn benchmark(shell: &Entity<Monitor>, win: &mut Window, cx: &mut App, optimized: bool) {
    eprintln!("process {} optimized={optimized}", std::process::id());
    shell.update(cx, |s, _| s.display = optimized.then(Display::default));
    win.render_frame(cx);
    let (rows, cols) = shell.read(cx).parser.screen().size();
    shell.update(cx, |s, _| s.parser.process(b"\x1b[?1049h"));
    for scenario in ["all", "partial", "steady"] {
        let mut timings = Vec::new();
        let mut parsing = Vec::new();
        for tick in 0..65 {
            let frame = match scenario {
                "all" => monitor(rows, cols, tick),
                "partial" => monitor(3, cols, tick),
                _ => Vec::new(),
            };
            let start = Instant::now();
            shell.update(cx, |s, cx| {
                s.parser.process(&frame);
                if !frame.is_empty()
                    && let Some(cache) = &mut s.display
                {
                    cache.invalidate();
                }
                cx.notify();
            });
            let parsed = start.elapsed().as_micros();
            win.render_frame(cx);
            if tick >= 5 {
                timings.push(start.elapsed().as_micros());
                parsing.push(parsed);
            }
        }
        timings.sort_unstable();
        parsing.sort_unstable();
        if optimized {
            assert!(shell.read(cx).display.as_ref().unwrap().has_grid());
        }
        eprintln!(
            "{cols}x{rows} {scenario} parse median {} us, frame median {} us p95 {} us",
            parsing[30], timings[30], timings[56]
        );
    }
}

#[gpui_kit::test]
#[ignore = "Measure ANSI refresh cost in the GPUI test renderer"]
async fn terminal_monitor_frames(cx: &mut TestAppContext) {
    let (window, shell) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, |_, cx| sample(cx))
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1560.), px(960.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        for optimized in [false, true] {
            benchmark(&shell, win, cx, optimized);
        }
    })
    .unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "Manual hidden DirectWrite benchmark. Set ITINAVIS_REFERENCE to run StyledText"]
fn windows_terminal_monitor_frames() {
    use gpui_kit::{WindowOptions, application, assets};
    application().with_assets(assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        let opened = gpui_kit::open_window(
            WindowOptions {
                show: false,
                focus: false,
                ..Default::default()
            },
            cx,
            |_, cx| sample(cx),
        );
        cx.spawn(async move |cx| {
            let (window, shell) = opened.await.unwrap();
            cx.update_window(window, |_, win, _| win.resize(size(px(1560.), px(960.))))
                .unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
            cx.update_window(window, |_, win, cx| {
                super::super::frame::tests::check_monitor_columns(win);
                benchmark(
                    &shell,
                    win,
                    cx,
                    std::env::var_os("ITINAVIS_REFERENCE").is_none(),
                );
            })
            .unwrap();
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
