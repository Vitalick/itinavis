use crate::{Workspace, bind_keys, settings};
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, px, size, test::TestWindowExt};
use itinavis_config::bookmarks::{Owner, load_bookmarks, save};
use itinavis_files::{LocalFiles, Location};
use std::{sync::Arc, time::Duration};

#[gpui_kit::test]
async fn favorites_drag_rename_group_and_open_by_name(cx: &mut TestAppContext) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    for path in [&first, &second] {
        std::fs::create_dir(path).unwrap();
    }
    let file = settings::config_file("bookmarks.json").unwrap();
    save(
        &file,
        Owner::Local,
        &[],
        &[first.display().to_string(), second.display().to_string()],
    )
    .unwrap();
    let (window, w) = cx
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
    cx.simulate_window_resize(window, size(px(1080.), px(760.)));
    let action = |cx: &mut TestAppContext, key: &'static str| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match key {
                "files-menu" => win.click(key, cx),
                "favorites" => {
                    let mut menu = win.within("popup-menu");
                    let title = itinavis::label("bookmarks");
                    let index = (0usize..)
                        .map_while(|i| menu.try_find(i))
                        .position(|item| item.label() == Some(title.as_str()))
                        .expect("Favorites submenu in File");
                    menu.hover(index, cx);
                }
                "drag" => win.drag_to(("bookmark-drag", 1usize), ("bookmark-drag", 0usize), cx),
                "bookmark-manage" | "bookmark-edit" | "ok" | "bookmark_name" | "bookmark_group" => {
                    win.click(key, cx)
                }
                "Project" | "Work" => win.input(key, cx),
                "clear-command-filter" => {
                    assert!(win.find(("bookmark-drag", 0usize)).visible());
                    assert!(win.try_find(("bookmark-drag", 1usize)).is_none());
                    win.click(key, cx);
                }
                _ => win.press(key, cx),
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
    };
    action(cx, "files-menu");
    action(cx, "favorites");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(win.find("submenu").visible());
        assert!(win.find(("bookmark-go", 0usize)).visible());
    })
    .unwrap();
    action(cx, "bookmark-manage");
    action(cx, "drag");
    assert_eq!(
        load_bookmarks(&file, &Owner::Local).unwrap()[0].path,
        second.display().to_string()
    );
    for key in [
        "bookmark-edit",
        "bookmark_name",
        "Project",
        "bookmark_group",
        "Work",
        "ok",
        "escape",
    ] {
        action(cx, key);
    }
    let saved = load_bookmarks(&file, &Owner::Local).unwrap();
    assert_eq!(saved[0].name, "Project");
    assert_eq!(saved[0].group, "Work");
    assert!(first.is_dir() && second.is_dir());
    for key in ["ctrl-d", "bookmark-manage", "Work", "clear-command-filter"] {
        action(cx, key);
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("clear-command-filter").is_none());
        assert!(win.find(("bookmark-drag", 0usize)).visible());
        assert!(win.find(("bookmark-drag", 1usize)).visible());
    })
    .unwrap();
    action(cx, "Work");
    action(cx, "enter");
    cx.update(|cx| assert_eq!(w.read(cx).active_pane(cx).folder().path, second));
}
