use super::*;

async fn search_window(
    cx: &mut TestAppContext,
    folder: Location,
    width: f32,
    height: f32,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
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
        gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)),
    );
    cx.run_until_parked();
    (window, owner)
}

#[gpui_kit::test]
async fn search_follows_the_unsaved_draft_and_toggles_modes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, owner) = search_window(cx, folder, 1640., 940.).await;
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        owner.update(cx, |w, cx| w.edit_document(true, win, cx));
        win.render_frame(cx);
        win.input("item42", cx);
        win.render_frame(cx);
        win.click("editor.preview", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("search.files", cx);
        win.render_frame(cx);
        assert!(win.try_find("search-expand").is_none());
        win.click("search-regex", cx);
        win.click("search-query", cx);
        win.input("item[0-9]+", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for id in ["search.files", "editor.find", "search-regex"] {
            assert_eq!(win.find(id).checked(), Some(true), "{id}");
        }
        assert_eq!(win.find("search-count").label(), Some("1/1"));
        win.click("editor.find", cx);
        win.render_frame(cx);
        assert!(win.try_find("search-bar").is_none());
        win.click("editor.edit", cx);
    })
    .unwrap();
    for (action, find, replace) in [
        ("editor.find", true, false),
        ("search-regex", true, false),
        ("editor.search.replace", false, true),
        ("search-expand", true, false),
        ("editor.search.replace", false, true),
        ("editor.search.replace", false, false),
        ("search.files", true, false),
        ("editor.find", false, false),
    ] {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(action, cx);
            win.render_frame(cx);
            assert_eq!(win.find("editor.find").checked(), Some(find), "{action}");
            assert_eq!(win.find("search.files").checked(), Some(find), "{action}");
            assert_eq!(
                win.find("editor.search.replace").checked(),
                Some(replace),
                "{action}"
            );
            assert_eq!(win.try_find("search-replacement").is_some(), replace);
            assert_eq!(win.try_find("search-query").is_some(), find || replace);
            if replace {
                assert_eq!(win.find("search-regex").checked(), Some(true));
            }
            let docs = owner.read(cx).editor.as_ref().unwrap().read(cx);
            assert_eq!(docs.tabs[0].input.read(cx).value().as_str(), "item42");
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn literal_replacements_count_changes_without_a_tooltip(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, owner) = search_window(cx, folder, 740., 720.).await;
    let input = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            owner.update(cx, |w, cx| w.edit_document(true, win, cx));
            win.render_frame(cx);
            win.input("cat\nCAT\ncat", cx);
            win.press("secondary-r", cx);
            win.render_frame(cx);
            win.input("cat", cx);
            owner.read(cx).editor.as_ref().unwrap().read(cx).tabs[0]
                .input
                .clone()
        })
        .unwrap();
    let check = |cx: &mut TestAppContext, count: usize, click: &'static str| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("replace-preview").is_none());
            let editor = input.read(cx);
            let query = win.find("search-query").bounds();
            let replacement = win.find("search-replacement").bounds();
            assert_eq!(query.left(), replacement.left());
            assert!(query.bottom() <= replacement.top());
            assert_eq!(
                win.find("replace-all").label(),
                Some(format!("{} · {count}", itinavis::label("editor.search.all")).as_str())
            );
            assert_eq!(win.find("replace-all").disabled() == Some(true), count == 0);
            assert_eq!(editor.value().as_str(), "cat\nCAT\ncat");
            win.click(click, cx);
        })
        .unwrap();
    };
    check(cx, 3, "search-replacement");
    cx.update_window(window, |_, win, cx| win.input("cat", cx))
        .unwrap();
    check(cx, 1, "search-next");
    check(cx, 1, "replace-exclude");
    check(cx, 0, "replace-exclude");
    check(cx, 1, "replace-case");
    check(cx, 0, "search-expand");
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("replace-preview").is_none());
        win.click("search-expand", cx);
        win.render_frame(cx);
        win.click("replace-case", cx);
    })
    .unwrap();
    check(cx, 1, "replace-current");
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(input.read(cx).value().as_str(), "cat\ncat\ncat");
        assert_eq!(win.find("replace-all").disabled(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn capture_preview_follows_f3_and_ignores_literal_dollars(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, owner) = search_window(cx, folder, 740., 720.).await;
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        owner.update(cx, |w, cx| w.edit_document(true, win, cx));
        win.render_frame(cx);
        win.input("td\ntx", cx);
        win.render_frame(cx);
        win.press("secondary-r", cx);
        win.render_frame(cx);
        win.click("search-regex", cx);
        win.render_frame(cx);
        win.input("(t.)", cx);
        win.click("search-replacement", cx);
        win.input("tr", cx);
    })
    .unwrap();
    for (action, preview) in [
        ("$1", None),
        ("f3", Some("trtd")),
        ("shift-f3", Some("trtx")),
        ("escape", Some("trtd")),
    ] {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let popup = win.try_find("replace-preview");
            if let Some(expected) = preview {
                let popup = popup.unwrap();
                assert!(popup.label().unwrap().ends_with(expected));
                let editor = owner.read(cx).editor.as_ref().unwrap().read(cx).tabs[0]
                    .input
                    .read(cx);
                let hit = editor.range_to_bounds(&editor.selected_range()).unwrap();
                assert!(!popup.bounds().intersects(&hit));
                assert!(editor.input_bounds().contains(&popup.bounds().center()));
            } else {
                assert!(popup.is_none());
            }
            assert!(win.find("replace-all").label().unwrap().ends_with('2'));
            if action == "$1" {
                win.input(action, cx);
            } else {
                win.press(action, cx);
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn ligatures_preserve_cursor_steps_copy_and_search(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, w) = search_window(cx, folder, 1200., 720.).await;
    for enabled in [true, false] {
        let input = cx
            .update_window(window, |_, win, cx| {
                win.activate_window();
                w.update(cx, |w, cx| {
                    w.settings.editor.family = Some("Cascadia Code".into());
                    w.settings.editor.ligatures = enabled;
                    w.configure_viewers(cx);
                    w.edit_document(true, win, cx);
                });
                win.render_frame(cx);
                win.input("-> != ===", cx);
                let ed = w.read(cx).editor.as_ref().unwrap().read(cx);
                let input = ed.tabs[ed.active].input.clone();
                for index in (0..9).rev() {
                    win.press("left", cx);
                    assert_eq!(input.read(cx).selected_range(), index..index);
                }
                win.press("shift-right", cx);
                win.press("secondary-c", cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                    Some("-")
                );
                win.press("secondary-f", cx);
                win.render_frame(cx);
                win.input("==", cx);
                input
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            assert_eq!(input.read(cx).selected_range(), 6..8);
            assert_eq!(input.read(cx).value().as_str(), "-> != ===");
            win.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn editor_find_and_replace_from_shortcuts_and_edit_menu(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, owner) = search_window(cx, folder, 1560., 980.).await;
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
    let (window, owner) = search_window(cx, folder, 1560., 720.).await;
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
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(input.read(cx).value().as_str(), text);
        assert!(win.try_find("replace-preview").is_none());
        assert!(win.find("replace-all").label().unwrap().ends_with('1'));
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
