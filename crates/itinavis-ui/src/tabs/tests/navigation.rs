use super::*;
use crate::remote::Live;
use itinavis_files::{Entry, FileSource, Kind};
use std::{io, path::Path};

struct RemoteFolders;

impl FileSource for RemoteFolders {
    fn is_remote(&self) -> bool {
        true
    }

    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        let folders: &[&str] = match path.to_str() {
            Some("/") => &["/srv", "/backup"],
            Some("/srv") => &["/srv/log"],
            Some("/backup") => &["/backup/log"],
            Some("/srv/log" | "/backup/log") => &[],
            _ => return Err(io::ErrorKind::NotFound.into()),
        };
        Ok(folders
            .iter()
            .map(|name| Entry::posix((*name).into(), Kind::Folder, None))
            .collect())
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn io::Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[gpui_kit::test]
async fn file_keys_cancel_pending_remote_visits(cx: &mut TestAppContext) {
    let folder = Location {
        source: Arc::new(RemoteFolders),
        path: "/srv".into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for (destination, key, expected) in [
        ("/srv/log", "backspace", "/srv"),
        ("/backup/log", "backspace", "/backup"),
        ("/backup", "escape", "/srv"),
        ("/backup", "f8", "/srv"),
    ] {
        cx.update_window(window, |_, win, cx| {
            let w = workspace.read(cx);
            let pane = w.files[&w.active].pane.clone();
            pane.update(cx, |p, cx| p.go_to(destination.into(), cx));
            win.render_frame(cx);
            assert!(win.find("remote-listing-progress").visible());
            assert_eq!(pane.read(cx).displayed_path(), Path::new(destination));
            win.press(key, cx);
            assert_eq!(pane.read(cx).displayed_path(), Path::new(expected));
            assert!(!win.has_active_dialog(cx));
            pane.update(cx, |p, cx| p.interrupt_navigation(cx));
        })
        .unwrap();
        cx.run_until_parked();
    }
    for (key, marked) in [("space", true), ("escape", true), ("insert", false)] {
        cx.update_window(window, |_, win, cx| {
            let w = workspace.read(cx);
            let pane = w.files[&w.active].pane.clone();
            pane.update(cx, |p, cx| {
                p.step(1, cx);
                p.go_to("/backup".into(), cx);
                assert!(p.can_interrupt_navigation());
            });
            win.render_frame(cx);
            win.press(key, cx);
            assert!(pane.read(cx).ready(), "{key}");
            // Move off the entry so that only an explicit mark can select it.
            pane.update(cx, |p, cx| p.step(-1, cx));
            assert!(pane.read(cx).on_parent());
            assert_eq!(pane.read(cx).has_selection(), marked, "{key}");
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(
                workspace.read(cx).active_pane(cx).folder().path,
                Path::new("/srv")
            );
        });
    }
}

#[gpui_kit::test]
async fn live_file_tabs_follow_folder_history_and_keep_each_servers_path(cx: &mut TestAppContext) {
    let left = Location {
        source: Arc::new(RemoteFolders),
        path: "/srv".into(),
    };
    let right = Location {
        source: Arc::new(RemoteFolders),
        path: "/backup".into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(left, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, gpui_kit::size(px(1320.), px(680.)));
    let (other, primary, backup) = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.settings.show_tabs = true;
                w.settings.tab_bar.hide_single = false;
                w.create_tab(0, Some(right), win, cx);
                let other = w.active;
                w.move_tab(other, 0, None, Placement::Right, win, cx);
                for (id, name) in [(0, "Primary"), (other, "Backup")] {
                    let slot = w.files.get_mut(&id).unwrap();
                    slot.session = Some(Live::for_test(name, slot.pane.read(cx).folder().clone()));
                    slot.pane
                        .update(cx, |p, cx| p.set_server_name(name.into(), cx));
                    w.number_connection_tab(id);
                }
                w.select_tab(0, win, cx);
                (
                    other,
                    w.files[&0].pane.clone(),
                    w.files[&other].pane.clone(),
                )
            })
        })
        .unwrap();

    let verify = |cx: &mut TestAppContext, active, left: &str, right: &str| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let w = workspace.read(cx);
            assert_eq!(w.active, active);
            for (id, name, path) in [(0, "Primary", left), (other, "Backup", right)] {
                assert_eq!(w.files[&id].pane.read(cx).folder().path, Path::new(path));
                let tab = win.find(("tab", id));
                assert!(tab.visible());
                assert_eq!(tab.label(), Some(format!("{name} · {path}").as_str()));
                assert_eq!(w.tab_tooltip(id, cx), format!("{name}\n{path}"));
            }
        })
        .unwrap();
    };
    let check_menu = |cx: &mut TestAppContext, id, caption: &str| {
        cx.update_window(window, |_, win, cx| {
            win.right_click(("tab-add", workspace.read(cx).group(id)), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let entry = win.within("popup-menu").find(0usize);
            assert_eq!(entry.label(), Some(caption));
            assert_eq!(entry.checked(), Some(true));
            win.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
    };

    verify(cx, 0, "/srv", "/backup");
    cx.update_window(window, |_, win, cx| {
        primary.update(cx, |p, cx| {
            p.step(1, cx);
            p.open(cx);
        });
        win.render_frame(cx);
        assert!(win.find("remote-listing-progress").visible());
        assert_eq!(
            win.find(("tab", 0usize)).label(),
            Some("Primary · /srv/log")
        );
        assert_eq!(workspace.read(cx).tab_tooltip(0, cx), "Primary\n/srv/log");
    })
    .unwrap();
    verify(cx, 0, "/srv/log", "/backup");
    primary.update(cx, |p, cx| p.history(false, cx));
    verify(cx, 0, "/srv", "/backup");
    primary.update(cx, |p, cx| p.history(true, cx));
    verify(cx, 0, "/srv/log", "/backup");
    check_menu(cx, 0, "Primary · /srv/log");

    cx.update_window(window, |_, win, cx| win.click(("tab", other), cx))
        .unwrap();
    verify(cx, other, "/srv/log", "/backup");
    backup.update(cx, |p, cx| {
        p.step(1, cx);
        p.open(cx);
    });
    verify(cx, other, "/srv/log", "/backup/log");
    check_menu(cx, other, "Backup · /backup/log");

    // A folder report for the other panel must not borrow the focused path.
    primary.update(cx, |p, cx| p.parent(cx));
    verify(cx, other, "/srv", "/backup/log");
    primary.update(cx, |p, cx| p.parent(cx));
    verify(cx, other, "/", "/backup/log");
    cx.update_window(window, |_, win, cx| win.click(("tab", 0usize), cx))
        .unwrap();
    verify(cx, 0, "/", "/backup/log");
    check_menu(cx, 0, "Primary · /");
}
