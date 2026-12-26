use super::*;

#[gpui_kit::test]
async fn editor_find_and_replace_from_shortcuts_and_edit_menu(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(
        window,
        gpui_kit::size(gpui_kit::px(1560.), gpui_kit::px(980.)),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        owner.update(cx, |w, cx| w.edit_document(true, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    let host = cx.update(|cx| cx.platform_info());
    for (action, replace) in [
        ("secondary-r", true),
        ("secondary-f", false),
        ("Ctrl+F", false),
        ("Ctrl+R", true),
        ("cmd-r", true),
        ("cmd-f", false),
    ] {
        if action.starts_with("cmd-") {
            cx.set_platform_info(gpui_kit::PlatformInfo {
                os: gpui_kit::OperatingSystem::Mac,
                ..host
            });
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if action.contains('+') {
                if host.is_mac() {
                    let cmd = if replace {
                        crate::menus::Item::ReplaceText
                    } else {
                        crate::menus::Item::FindText
                    };
                    owner.update(cx, |w, cx| w.perform(cmd, win, cx));
                } else {
                    win.click("actions-menu", cx);
                    win.render_frame(cx);
                    win.click(
                        gpui_kit::SharedString::from(format!("shortcut-{action}")),
                        cx,
                    );
                }
            } else {
                win.press(action, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("search-query").visible(), "{action}");
            let size = win.find("search-newline").bounds().size;
            for id in [
                "search-case",
                "search-word",
                "search-regex",
                "search-filter",
            ] {
                assert_eq!(win.find(id).bounds().size, size, "{id}");
            }
            if replace {
                assert_eq!(win.find("replace-case").bounds().size, size);
            }
            assert_eq!(
                win.try_find("search-replacement").is_some(),
                replace,
                "{action}"
            );
            win.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn editor_search_filters_the_original_selection_and_undoes_one_edit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let path = dir.path().join("sample.rs");
    let text = "let cat = 1;\nlet cat = \"cat\"; // cat\nlet cat = 2;";
    std::fs::write(&path, text).unwrap();
    let doc = Document::open(folder.at(path)).unwrap();
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(
        window,
        gpui_kit::size(gpui_kit::px(1560.), gpui_kit::px(720.)),
    );
    cx.run_until_parked();
    let input = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            owner.update(cx, |w, cx| w.present_document(doc, win, cx));
            win.render_frame(cx);
            let input = owner.read(cx).editor.as_ref().unwrap().read(cx).tabs[0]
                .input
                .clone();
            input.update(cx, |s, cx| {
                s.set_selected_range(13..text.rfind('\n').unwrap(), cx)
            });
            win.press("secondary-f", cx);
            input
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("cat", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for key in ["editor.search.selection", "editor.search.code"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("search-filter", cx);
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let item = menu.find_by_label(&itinavis::label(key));
            menu.click(item.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(input.read(cx).selected_range(), 17..20);
        win.click("search-expand", cx);
        win.render_frame(cx);
        win.click("search-replacement", cx);
        win.input("dog", cx);
        win.render_frame(cx);
        win.click("replace-all", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            input.read(cx).value().as_str(),
            "let cat = 1;\nlet dog = \"cat\"; // cat\nlet cat = 2;"
        );
        win.click("editor.undo", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(input.read(cx).value().as_str(), text));
}
