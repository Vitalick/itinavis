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
