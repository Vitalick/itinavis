//! Exercise the real ConPTY and SSH output paths with the same Windows input.
use super::*;
use crate::terminal::ScrollSpeed;
use gpui_kit::{PlatformInput, ScrollDelta, ScrollEvent, TouchPhase, WeakEntity, point};
use itinavis_ssh::{Connection, Options};
use std::{
    env,
    path::PathBuf,
    time::{Duration, Instant},
};

impl Shell {
    pub(crate) fn for_search_snapshot(
        owner: WeakEntity<Workspace>,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Self {
        let mut shell = Self::for_visual_check(owner, cx);
        shell.parser.process(
            b"\x1b[32mdev@build\x1b[0m:\x1b[36m~/src\x1b[0m$ cat build.log\r\n\
            09:14:08  compiling app\r\n\
            09:14:12  \x1b[33mwarning\x1b[0m: unused import in src/main.rs\r\n\
            09:14:15  compiling tests\r\n\
            09:14:17  \x1b[33mwarning\x1b[0m: unused variable in tests/menu.rs\r\n\
            09:14:20  \x1b[32mfinished\x1b[0m\r\n\
            \x1b[32mdev@build\x1b[0m:\x1b[36m~/src\x1b[0m$ ",
        );
        shell
    }

    pub(crate) fn for_recipient_snapshot(
        owner: WeakEntity<Workspace>,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Self {
        let mut shell = Self::for_visual_check(owner, cx);
        shell.title = "bash".into();
        shell
            .parser
            .process(b"\x1b[32mdev@build\x1b[0m:\x1b[36m~/src\x1b[0m$ ");
        shell
    }

    pub(crate) fn for_visual_check(
        owner: WeakEntity<Workspace>,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Self {
        let (input, output) = async_channel::bounded(1);
        Self::new(Loopback { input, output }, "Demo".into(), owner, cx)
    }
}

#[gpui_kit::test]
async fn both_new_tab_menus_show_the_available_windows_shell(cx: &mut TestAppContext) {
    check_new_tab_menus(cx, false).await;
}

#[gpui_kit::test]
#[ignore = "Starts CMD and Windows PowerShell through ConPTY"]
async fn live_remembered_shell_matches_both_menus_and_tab(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    check_new_tab_menus(cx, true).await;
}

async fn check_new_tab_menus(cx: &mut TestAppContext, launch: bool) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().to_owned(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(750.)));
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let act = |cx: &mut TestAppContext,
               action: &dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let names = Shell::program_names();
    let fallback = if names.iter().any(|name| name == "PowerShell 7") {
        "PowerShell 7"
    } else {
        "Windows PowerShell"
    };
    let prefs = crate::settings::config_file("local-shell.json").unwrap();
    for (saved, expected) in [
        ("CMD", "CMD"),
        ("Windows PowerShell", "Windows PowerShell"),
        ("uninstalled", fallback),
    ] {
        if !names.iter().any(|name| name == expected) {
            continue;
        }
        if launch && saved != "uninstalled" {
            let start = if saved == "CMD" {
                "Windows PowerShell"
            } else {
                "CMD"
            };
            let index = |name| names.iter().position(|v| v == name).unwrap();
            crate::settings::write_json(&prefs, &serde_json::json!({"program":start})).unwrap();
            act(cx, &|win, cx| win.press("ctrl-alt-p", cx));
            act(cx, &|win, cx| win.click("terminal.local.program", cx));
            let key = if index(start) < index(saved) {
                "down"
            } else {
                "up"
            };
            for _ in 0..index(start).abs_diff(index(saved)) {
                act(cx, &|win, cx| win.press(key, cx));
            }
            act(cx, &|win, cx| win.press("enter", cx));
            act(cx, &|win, cx| win.click("shell-default", cx));
            act(cx, &|win, cx| win.click("ok", cx));
            act(cx, &|_, cx| {
                let w = workspace.read(cx);
                assert_eq!(w.display_name(w.active, cx), expected);
                assert!(w.shell().unwrap().read(cx).running());
            });
        } else {
            crate::settings::write_json(&prefs, &serde_json::json!({"program":saved})).unwrap();
        }
        for file in [false, true] {
            if file {
                act(cx, &|win, cx| win.click("files-menu", cx));
                act(cx, &|win, cx| win.within("popup-menu").hover(0usize, cx));
            } else {
                act(cx, &|win, cx| {
                    let w = workspace.read(cx);
                    win.click(("tab-add", w.group(w.active)), cx);
                });
            }
            act(cx, &|win, cx| {
                let id = workspace.read(cx).active;
                let item = win.find(("tabs.new_tab.shell", id));
                assert_eq!(item.label(), Some(expected));
                assert!(item.visible());
                win.press("escape", cx);
            });
            if file {
                act(cx, &|win, cx| win.press("escape", cx));
            }
        }
        if launch && saved != "uninstalled" {
            let group = cx.update(|cx| {
                let w = workspace.read(cx);
                w.group(w.active)
            });
            act(cx, &|win, cx| win.click(("tab-add", group), cx));
            act(cx, &|win, cx| {
                win.click(("tabs.new_tab.shell", workspace.read(cx).active), cx)
            });
            act(cx, &|_, cx| {
                let w = workspace.read(cx);
                assert!(w.display_name(w.active, cx).starts_with(expected));
                assert!(w.shell().unwrap().read(cx).running());
            });
            act(cx, &|win, cx| win.click(("tab", 0usize), cx));
        }
    }
}

#[gpui_kit::test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 -WithUI on Windows"]
async fn live_windows_scrollback(cx: &mut TestAppContext) {
    cx.set_platform_info(gpui_kit::PlatformInfo {
        os: gpui_kit::OperatingSystem::Windows,
        ..MAC
    });
    // Both live readers wake GPUI from their own worker threads.
    cx.background_executor.allow_parking();
    let root = PathBuf::from(env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(root.join("known_hosts").is_file());
    itinavis_config::set_workspace(root.clone()).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
    });
    let powershell = PathBuf::from(env::var_os("SystemRoot").unwrap())
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let command = itinavis_local::Command::new(powershell).args([
        "-NoLogo",
        "-NoProfile",
        "-NoExit",
        "-Command",
        "function prompt { 'ready> ' }; 1..200",
    ]);
    let local = itinavis_local::Terminal::open(&command, &root, Emulation::default()).unwrap();
    check_scrollback(cx, local, "PowerShell").await;

    assert_eq!(env::var("ITINAVIS_TEST_SSH_HOST").unwrap(), "127.0.0.1");
    let ssh = Connection::open(Options {
        host: "127.0.0.1".into(),
        port: env::var("ITINAVIS_TEST_SSH_PORT").unwrap().parse().unwrap(),
        user: env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
        password: env::var("ITINAVIS_TEST_SSH_PASSWORD").unwrap(),
        agent: None,
        private_key: None,
        trusted_fingerprint: None,
        challenges: None,
    })
    .unwrap();
    let remote = ssh.terminal_with_size(Default::default(), 80, 24).unwrap();
    remote.send(b"PS1='ready> '; seq 1 200\r".to_vec()).unwrap();
    check_scrollback(cx, remote, "SSH").await;
}

async fn check_scrollback(cx: &mut TestAppContext, session: impl Session, title: &'static str) {
    let (window, shell) = cx
        .update(|cx| {
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| Shell::new(session, title.into(), WeakEntity::new_invalid(), cx))
            })
        })
        .await
        .unwrap();
    let wait_for_prompt = |cx: &mut TestAppContext, suffix: &str| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            cx.run_until_parked();
            let ready = cx.update(|cx| {
                let view = shell.read(cx);
                let text = view.parser.screen().contents();
                assert!(
                    !view.closed && Instant::now() < deadline,
                    "{title} did not reach {suffix:?}: {text:?}"
                );
                text.trim_end().ends_with(suffix)
            });
            if ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            cx.background_executor
                .advance_clock(Duration::from_millis(10));
        }
    };
    wait_for_prompt(cx, "200\nready>");
    let (height, initial) = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            win.render_frame(cx);
            let view = shell.read(cx);
            (view.pointer.grid.get().height, first_line(view))
        })
        .unwrap();
    assert!(height > 0.);
    let offset = |cx: &gpui_kit::App| {
        let view = shell.read(cx);
        let offset = view.parser.screen().scrollback();
        assert_eq!(first_line(view) + offset, initial, "{title} visible line");
        offset
    };
    let mut settings = Settings::default();
    let slow = [0.25; 4];
    let fast = [32., 16., 8., 4., 2., 1., 0.75, 0.25];
    for (speed, wheel_rows, slow_rows, fast_rows) in [
        (ScrollSpeed::System, 6, 1, 64),
        (ScrollSpeed::Percent(50), 3, 0, 32),
        (ScrollSpeed::Percent(150), 9, 1, 96),
        (ScrollSpeed::System, 6, 1, 64),
    ] {
        settings.terminal_scroll_speed = speed;
        cx.update_window(window, |_, win, cx| {
            shell.update(cx, |s, cx| s.configure_terminal(&settings, cx));
            // Windows' three-line setting, two notches in each direction.
            for (delta, expected) in [
                (3., wheel_rows / 2),
                (3., wheel_rows),
                (-3., wheel_rows - wheel_rows / 2),
                (-3., 0),
            ] {
                win.scroll("terminal-screen", ScrollDelta::Lines(point(0., delta)), cx);
                assert_eq!(offset(cx), expected, "{title} wheel {speed:?}");
            }
            gesture(win, cx, height, &slow);
            assert_eq!(offset(cx), slow_rows, "{title} slow {speed:?}");
            gesture(win, cx, -height, &slow);
            assert_eq!(offset(cx), 0);
            gesture(win, cx, height, &fast);
            assert_eq!(offset(cx), fast_rows, "{title} fast {speed:?}");
        })
        .unwrap();
        // Wait away from either scrollback boundary so extra motion is detectable.
        cx.background_executor.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            assert_eq!(offset(cx), fast_rows, "{title} after stop {speed:?}");
            gesture(win, cx, -height, &fast);
            assert_eq!(offset(cx), 0);
            let view = shell.read(cx);
            assert!(
                view.parser
                    .screen()
                    .contents()
                    .trim_end()
                    .ends_with("200\nready>")
            );
        })
        .unwrap();
        eprintln!(
            "{title} {speed:?} row={height}px wheel={wheel_rows} slow={slow_rows} fast={fast_rows} returned to {initial}"
        );
    }
    // The transport and output are live. Only the touchpad gesture is synthetic.
    cx.update_window(window, |_, win, cx| {
        win.focus(&shell.read(cx).focus.clone(), cx);
        win.render_frame(cx);
        win.simulate_next_frame(cx);
        let position = win.find("terminal-screen").bounds().center();
        let pixels = |cx: &gpui_kit::App| shell.read(cx).appearance.size.pixels();
        let original = pixels(cx);
        let original_size = shell.read(cx).parser.screen().size();
        for (delta, expected) in [
            (0.25, std::cmp::Ordering::Greater),
            (-0.5, std::cmp::Ordering::Less),
        ] {
            for (phase, delta) in [
                (TouchPhase::Started, 0.),
                (TouchPhase::Moved, delta),
                (TouchPhase::Ended, 0.),
            ] {
                win.dispatch_event(
                    PlatformInput::Pinch(gpui_kit::PinchEvent {
                        position,
                        delta,
                        phase,
                        ..Default::default()
                    }),
                    cx,
                );
            }
            win.render_frame(cx);
            win.simulate_next_frame(cx);
            assert_eq!(pixels(cx).cmp(&original), expected, "{title}");
            let screen = shell.read(cx).parser.screen();
            assert_eq!(screen.scrollback(), 0, "{title}");
            assert!(
                screen.contents().trim_end().ends_with("200\nready>"),
                "{title}"
            );
        }
        win.press("ctrl-0", cx);
        win.render_frame(cx);
        win.simulate_next_frame(cx);
        assert_eq!(pixels(cx), original, "{title}");
        assert_eq!(shell.read(cx).parser.screen().size(), original_size);
        shell
            .read(cx)
            .terminal
            .send(b"echo zoom-ok\r".to_vec())
            .unwrap();
    })
    .unwrap();
    wait_for_prompt(cx, "zoom-ok\nready>");
    cx.update(|cx| {
        let view = shell.read(cx);
        let screen = view.parser.screen();
        assert_eq!(screen.scrollback(), 0, "{title}");
        assert_eq!(
            screen.display_cursor_position().0,
            screen.size().0 - 1,
            "{title}"
        );
    });
    cx.update_window(window, |_, win, cx| {
        win.press("ctrl-shift-f", cx);
        win.render_frame(cx);
        win.input("123", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let view = shell.read(cx);
        assert_eq!(
            view.search.bar.as_ref().unwrap().read(cx).hits().len(),
            1,
            "{title}"
        );
        assert!(view.parser.screen().scrollback() > 0, "{title}");
        assert!(
            view.parser
                .screen()
                .contents()
                .lines()
                .any(|line| line == "123"),
            "{title}"
        );
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        assert!(shell.read(cx).focus.is_focused(win));
        // Split the literal so that an echoed command isn't counted as output.
        let script = if title == "SSH" {
            "echo Ub''untu; seq 1 200; echo Ub''untu Ub''untu\r"
        } else {
            "$u='Ub'+'untu'; $u; 1..200; \"$u $u\"\r"
        };
        shell.update(cx, |view, cx| view.send(script.as_bytes().to_vec(), cx));
    })
    .unwrap();
    wait_for_prompt(cx, "Ubuntu Ubuntu\nready>");
    cx.update_window(window, |_, win, cx| {
        win.press("ctrl-shift-f", cx);
        win.render_frame(cx);
        win.input("Ubu", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let bounds = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("terminal-screen").bounds()
        })
        .unwrap();
    for step in 0..6 {
        cx.update_window(window, |_, win, cx| {
            if step % 2 == 0 {
                win.input("a", cx);
            } else {
                win.press("backspace", cx);
            }
        })
        .unwrap();
        for _ in 0..3 {
            cx.background_executor
                .advance_clock(Duration::from_millis(150));
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let view = shell.read(cx);
                let bar = view.search.bar.as_ref().unwrap().read(cx);
                assert_eq!(
                    bar.hits().len(),
                    if step % 2 == 0 { 0 } else { 3 },
                    "{title} step {step}"
                );
                assert_eq!(win.find("terminal-screen").bounds(), bounds);
                assert_eq!(
                    win.find("search-next").disabled() == Some(true),
                    step % 2 == 0
                );
            })
            .unwrap();
        }
    }
    cx.update_window(window, |_, win, cx| {
        win.press("f3", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        let view = shell.read(cx);
        let bar = view.search.bar.as_ref().unwrap().read(cx);
        assert_eq!(bar.current(), bar.hits().first());
        assert!(view.parser.screen().scrollback() > 0);
        win.press("escape", cx);
        shell.read(cx).terminal.send(b"exit\r".to_vec()).unwrap();
    })
    .unwrap();
}

fn first_line(view: &Shell) -> usize {
    let text = view.parser.screen().contents();
    text.lines().next().unwrap().trim().parse().unwrap()
}

// Direct Manipulation supplies pixels until momentum ends.
fn gesture(win: &mut gpui_kit::Window, cx: &mut gpui_kit::App, height: f32, rows: &[f32]) {
    let position = win.find("terminal-screen").bounds().center();
    let mut dispatch = |touch_phase, delta| {
        win.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position,
                touch_phase,
                delta: ScrollDelta::Pixels(point(px(0.), px(height * delta))),
                ..Default::default()
            }),
            cx,
        );
    };
    dispatch(TouchPhase::Started, rows[0]);
    for &delta in &rows[1..] {
        dispatch(TouchPhase::Moved, delta);
    }
    dispatch(TouchPhase::Ended, 0.);
    win.render_frame(cx);
}
