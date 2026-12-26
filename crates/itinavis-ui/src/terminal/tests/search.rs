use super::*;

#[gpui_kit::test]
async fn terminal_search_is_local_to_the_tab_and_never_writes_to_the_session(
    cx: &mut TestAppContext,
) {
    let t = focused_terminal(cx, gpui_kit::OperatingSystem::Windows).await;
    let (sender, receiver) = async_channel::bounded(2);
    let (_live, output) = async_channel::bounded(2);
    let first = cx
        .update_window(t.window, |_, win, cx| {
            let owner = t.shell.read(cx).owner.upgrade().unwrap();
            owner.update(cx, |w, cx| {
                let first = w.active;
                let folder = w.files[&first].pane.read(cx).folder().clone();
                w.create_tab(first, Some(folder), win, cx);
                let owner = cx.weak_entity();
                let second = cx.new(|cx| {
                    Shell::new(
                        Loopback {
                            input: sender,
                            output,
                        },
                        "other".into(),
                        owner,
                        cx,
                    )
                });
                second.update(cx, |s, _| s.parser.process(b"warning: build failed"));
                let slot = w.files.get_mut(&w.active).unwrap();
                slot.terminal_tab = true;
                slot.shell = Some(second);
                w.select_tab(first, win, cx);
                first
            })
        })
        .unwrap();
    t._live
        .try_send(
            format!(
                "warning: build failed\r\n{}warning: build failed\r\n$ pending",
                "ok\r\n".repeat(90)
            )
            .into_bytes(),
        )
        .unwrap();
    cx.run_until_parked();
    cx.update_window(t.window, |_, win, cx| {
        win.render_frame(cx);
        win.click("search.files", cx);
        win.render_frame(cx);
        assert_eq!(win.find(("term-search", first)).checked(), Some(true));
        assert_eq!(win.find("search.files").checked(), Some(true));
        win.click(("term-search", first), cx);
        win.render_frame(cx);
        assert_eq!(win.find("search.files").checked(), Some(false));
        win.click(("term-search", first), cx);
        win.render_frame(cx);
        assert!(win.try_find("search-expand").is_none());
        win.input("build failed", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(t.window, |_, win, cx| {
        win.render_frame(cx);
        let shell = t.shell.read(cx);
        let bar = shell.search.bar.as_ref().unwrap().read(cx);
        assert_eq!(bar.hits().len(), 2);
        assert_eq!(bar.current(), bar.hits().last());
        assert_eq!(shell.parser.screen().scrollback(), 0);
        win.press("ctrl-shift-f3", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(t.window, |_, win, cx| {
        win.render_frame(cx);
        let shell = t.shell.read(cx);
        let bar = shell.search.bar.as_ref().unwrap().read(cx);
        assert_eq!(bar.current(), bar.hits().first());
        assert!(shell.parser.screen().scrollback() > 0);
        assert!(shell.parser.screen().contents().contains("build failed"));
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(t.window, |_, win, cx| {
        win.render_frame(cx);
        let shell = t.shell.read(cx);
        let bar = shell.search.bar.as_ref().unwrap().read(cx);
        assert_eq!(bar.current(), bar.hits().last());
        assert!(
            shell.parser.screen().contents().contains("$ pending"),
            "{}",
            shell.parser.screen().contents()
        );
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(t.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(t.shell.read(cx).focus.is_focused(win));
        assert!(win.try_find("search-bar").is_none());
        assert!(t.received.is_empty() && receiver.is_empty());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn terminal_search_selection_before_and_after_open(cx: &mut TestAppContext) {
    let t = focused_terminal(cx, gpui_kit::OperatingSystem::Windows).await;
    t._live.try_send(b"Ubuntu Ubuntu Ubuntu".to_vec()).unwrap();
    cx.run_until_parked();
    for before in [true, false] {
        cx.update_window(t.window, |_, win, cx| {
            win.render_frame(cx);
            let select = |win: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                let grid = t.shell.read(cx).pointer.grid.get();
                let pos = |col: f32| {
                    grid.origin + gpui_kit::point(px(grid.width * col), px(grid.height * 0.5))
                };
                win.drag(pos(0.5), pos(15.5), cx);
                win.render_frame(cx);
            };
            if before {
                select(win, cx);
            }
            win.press("ctrl-shift-f", cx);
            win.render_frame(cx);
            win.input("Ubuntu", cx);
            if !before {
                select(win, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        for (key, n) in [("editor.search.selection", 2), ("editor.search.output", 3)] {
            cx.update_window(t.window, |_, win, cx| {
                win.render_frame(cx);
                let bar = t.shell.read(cx).search.bar.as_ref().unwrap().read(cx);
                assert_eq!(bar.source().selection, std::slice::from_ref(&(0..16)));
                win.click("search-filter", cx);
                win.render_frame(cx);
                let mut menu = win.within("popup-menu");
                let item = menu.find_by_label(&itinavis::label(key));
                menu.click(item.path().last().unwrap().clone(), cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(t.window, |_, win, cx| {
                win.render_frame(cx);
                let bar = t.shell.read(cx).search.bar.clone().unwrap();
                assert_eq!(bar.read(cx).hits().len(), n);
                let initial = bar.read(cx).current().unwrap().clone();
                for (prev, next) in [("search-prev", "search-next"), ("shift-f3", "f3")] {
                    for action in [prev, next] {
                        if action.starts_with("search") {
                            win.click(action, cx);
                        } else {
                            win.focus(&t.shell.read(cx).focus.clone(), cx);
                            win.render_frame(cx);
                            win.press(action, cx);
                        }
                        assert_eq!(
                            bar.read(cx).current() == Some(&initial),
                            action == next,
                            "{action}"
                        );
                        assert_eq!(
                            bar.read(cx).source().selection,
                            std::slice::from_ref(&(0..16))
                        );
                    }
                }
            })
            .unwrap();
        }
        cx.update_window(t.window, |_, win, cx| {
            win.click("search-close", cx);
            win.render_frame(cx);
            win.click("terminal-screen", cx);
            assert!(t.received.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }
}
