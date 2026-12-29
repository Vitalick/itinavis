use super::{
    Manager, Store,
    catalog::{self, Catalog, FileView, Mode, Preferences, Profile},
    editor,
};
use crate::{Workspace, bind_keys};
use gpui_kit::{
    AppContext, Bounds, Entity, Render, ScrollDelta, TestAppContext, WindowBounds, WindowOptions,
    component::command::CommandState, point, px, size, test::TestWindowExt,
};
use itinavis_config::bookmarks::{self, Owner};
use itinavis_files::{LocalFiles, Location};
use itinavis_terminal::Scheme;
use std::{fs, sync::Arc};

pub(super) async fn check_storage_filter<T: Render>(
    cx: &mut TestAppContext,
    picker: fn(Entity<CommandState>) -> T,
    command: fn(&T) -> &Entity<CommandState>,
) {
    let (window, list) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                let search = cx.new(|cx| CommandState::new(win, cx));
                cx.new(|_| picker(search))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let search = command(list.read(cx)).clone();
        assert_eq!(search.read(cx).matched_count(), 2);
        search.update(cx, |state, cx| state.focus(win, cx));
        win.input("alpha", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let search = command(list.read(cx)).read(cx);
        assert_eq!(search.query(cx).as_ref(), "alpha");
        assert_eq!(search.matched_count(), 1);
        win.click("clear-command-filter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let search = command(list.read(cx)).read(cx);
        assert!(search.query(cx).is_empty());
        assert_eq!(search.matched_count(), 2);
        assert!(win.try_find("clear-command-filter").is_none());
    })
    .unwrap();
}

const OLD: &str = r#"{"Server":{"host":"host.test","port":2222,"user":"me","private_key":"key","terminal_scheme":"terminal_dark"}}"#;

#[test]
fn malformed_profiles_are_not_treated_as_an_empty_list() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    assert_eq!(catalog::load(&path).unwrap(), Catalog::default());
    for data in [
        r#"{"p":{"host":"host","port":0,"user":"me","private_key":""}}"#,
        r#"{"p":{"host":"host","port":22,"user":"me","private_key":"","password":"bad"}}"#,
        r#"{"p":{"host":"host,*","port":22,"user":"me","private_key":""}}"#,
        r#"{"version":3,"profiles":[],"groups":[],"defaults":{},"recent":[],"alphabetic":false}"#,
        "null",
        "{",
    ] {
        fs::write(&path, data).unwrap();
        assert!(catalog::load(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), data);
    }
}

fn legacy() -> Owner {
    Owner::Sftp {
        profile: "Server".into(),
        host: "host.test".into(),
        port: 2222,
        user: "me".into(),
    }
}

fn owner(p: &Profile) -> Owner {
    Owner::Server {
        id: p.id,
        host: p.host.clone(),
        port: p.port,
        user: p.user.clone(),
    }
}

#[test]
fn migration_preserves_scheme_and_paths_across_moves_but_not_across_accounts() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("ssh-profiles.json");
    let bookmarks = temp.path().join("bookmarks.json");
    fs::write(&path, OLD).unwrap();
    bookmarks::save(
        &bookmarks,
        legacy(),
        &[],
        &["/данные".into(), "/home".into()],
    )
    .unwrap();
    let old = catalog::load(&path).unwrap();
    let id = old.profiles[0].id;
    assert_ne!(id, 0);
    assert_eq!(old.profiles[0].prefs.scheme(), Some(Scheme::Dark));
    assert!(bookmarks::load(&bookmarks, &legacy()).unwrap().is_empty());
    let mut next = old.clone();
    let mut p = old.profiles[0].clone();
    p.name = "Профиль".into();
    p.group = "Team/A".into();
    next.save_profile(p.clone()).unwrap();
    next.rename_group("Team", "Prod").unwrap();
    p.id = next.new_id();
    p.group = "Prod/B".into();
    next.save_profile(p).unwrap();
    let saved = catalog::save(&path, &old, next.clone()).unwrap();
    assert_eq!(catalog::load(&path).unwrap(), saved);
    assert_eq!(saved.profiles[0].group, "Prod/A");
    assert_eq!(saved.profiles[0].id, id);
    assert_eq!(
        bookmarks::load(&bookmarks, &owner(&saved.profiles[0])).unwrap(),
        ["/данные", "/home"]
    );
    assert!(
        bookmarks::load(&bookmarks, &owner(&saved.profiles[1]))
            .unwrap()
            .is_empty()
    );
    for change in ["user", "host", "port"] {
        let mut p = saved.profiles[0].clone();
        match change {
            "user" => p.user = "another".into(),
            "host" => p.host = "other.test".into(),
            _ => p.port = 22,
        }
        assert!(bookmarks::load(&bookmarks, &owner(&p)).unwrap().is_empty());
    }
    assert_eq!(
        catalog::save(&path, &old, next),
        Err("ssh.profile.conflict")
    );
    catalog::connected(&path, id).unwrap();
    catalog::connected(&path, id).unwrap();
    assert_eq!(catalog::load(&path).unwrap().recent, [id]);
    let mut removed = saved.clone();
    removed.remove(&[id].into());
    assert!(
        catalog::save(&path, &saved, removed)
            .unwrap()
            .recent
            .is_empty()
    );
}

#[test]
fn interrupted_bookmark_migration_resumes_with_the_same_ids() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("ssh-profiles.json");
    let marks = temp.path().join("bookmarks.json");
    fs::write(&path, OLD).unwrap();
    fs::write(&marks, "[").unwrap();
    assert!(catalog::load(&path).is_err());
    let pending: Catalog = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(fs::read_to_string(&marks).unwrap(), "[");
    fs::write(&marks, "[]").unwrap();
    bookmarks::save(&marks, legacy(), &[], &["/home".into()]).unwrap();
    let done = catalog::load(&path).unwrap();
    assert_eq!(pending.profiles, done.profiles);
    assert_eq!(
        bookmarks::load(&marks, &owner(&done.profiles[0])).unwrap(),
        ["/home"]
    );
    assert_eq!(catalog::load(&path).unwrap(), done);
}

#[test]
fn pty_size_and_scrollback_inherit_validate_and_persist_independently() {
    use crate::terminal::Dimensions;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ssh-profiles.json");
    fs::write(&path, OLD).unwrap();
    let old = catalog::load(&path).unwrap();
    let mut next = old.clone();
    let prefs = &mut next.profiles[0].prefs;
    assert_eq!(prefs.dimensions(), Dimensions::new(80, 24, 4000));
    next.defaults
        .set_imported_dimensions(Some(100), Some(36), Some(8500));
    prefs.set_imported_dimensions(Some(132), Some(0), Some(0));
    let resolved = prefs.resolved(&next.defaults);
    assert_eq!(resolved.dimensions(), Dimensions::new(132, 36, 0));
    let mut imported = Preferences::default();
    imported.set_imported_dimensions(Some(u32::MAX), Some(1), Some(u32::MAX));
    assert_eq!(imported.cols, Some(600));
    assert_eq!(imported.rows, Some(2));
    assert_eq!(imported.scrollback, Some(10_000));
    let mut patch = next.profiles[0].clone();
    patch.prefs = imported;
    let changed = editor::apply_changes(
        &mut next.profiles[0],
        &patch,
        &["server.terminal.rows", "server.terminal.scrollback"].into(),
    );
    assert_eq!(changed.len(), 2);
    assert_eq!(next.profiles[0].prefs.cols, Some(132));
    catalog::save(&path, &old, next.clone()).unwrap();
    assert_eq!(catalog::load(&path).unwrap(), next);
    for (cols, rows, scrollback, key) in [
        (0, 24, 1, "server.terminal.cols_error"),
        (80, 301, 1, "server.terminal.rows_error"),
        (80, 24, 10_001, "server.terminal.scrollback_error"),
    ] {
        let invalid = Preferences {
            cols: Some(cols),
            rows: Some(rows),
            scrollback: Some(scrollback),
            ..Default::default()
        };
        assert_eq!(invalid.validate(), Err(key));
    }
}

#[test]
fn defaults_are_inherited_and_batch_changes_are_explicit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ssh-profiles.json");
    fs::write(&path, OLD).unwrap();
    let mut current = catalog::load(&path).unwrap().profiles.remove(0);
    let prefs = Preferences {
        mode: Some(Mode::Files),
        double_click: Some(Mode::Both),
        view: Some(FileView::Brief),
        remote_dir: Some("/data".into()),
        ..Default::default()
    };
    let inherited = current.prefs.resolved(&prefs);
    assert_eq!(inherited.mode, Some(Mode::Files));
    assert_eq!(inherited.double_click, Some(Mode::Both));
    assert_eq!(current.list_action(&Preferences::default()), Mode::Terminal);
    assert_eq!(current.list_action(&prefs), Mode::Both);
    assert_eq!(inherited.scheme(), Some(Scheme::Dark));
    assert_eq!(inherited.remote_dir.as_deref(), Some("/data"));
    let mut patch = current.clone();
    patch.name = "wrong".into();
    patch.host = "wrong".into();
    patch.private_key = "wrong".into();
    patch.port = 22;
    patch.prefs.mode = Some(Mode::Terminal);
    patch.prefs.double_click = Some(Mode::Files);
    let before = current.clone();
    let changes = editor::apply_changes(
        &mut current,
        &patch,
        &["ssh.port", "server.layout.mode"].into(),
    );
    assert_eq!(changes.len(), 2);
    assert_eq!(current.port, 22);
    assert_eq!(current.prefs.mode, Some(Mode::Terminal));
    assert_eq!(current.list_action(&prefs), Mode::Both);
    let fields = ["server.connection.double_click"].into();
    assert_eq!(
        editor::apply_changes(&mut current, &patch, &fields).len(),
        1
    );
    assert_eq!(current.list_action(&prefs), Mode::Files);
    patch.prefs.double_click = None;
    assert_eq!(
        editor::apply_changes(&mut current, &patch, &fields).len(),
        1
    );
    assert_eq!(current.list_action(&prefs), Mode::Both);
    assert_eq!(current.name, before.name);
    assert_eq!(current.host, before.host);
    assert_eq!(current.private_key, before.private_key);
    assert_eq!(current.id, before.id);
    current.prefs.remote_dir = Some("/a/../tmp".into());
    assert!(current.validate().is_err());
}

#[gpui_kit::test]
async fn server_defaults_seed_only_new_profiles(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    fs::write(&path, OLD).unwrap();
    let original = catalog::load(&path).unwrap().profiles.remove(0);
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let panel = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.clone()), cx);
            w.update(cx, |w, cx| {
                w.settings.default_ssh_user = "deploy".into();
                w.settings.default_ssh_key = "my key".into();
                Manager::sidebar(w, Some(store), win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        let form = panel
            .update(cx, |m, cx| {
                m.open_editor(None, super::Page::Account, win, cx)
            })
            .unwrap();
        let p = form.read(cx).profile(cx);
        assert_eq!(p.user, "deploy");
        assert_eq!(p.private_key, "my key");
        assert_eq!(p.agent.as_deref(), Some("ssh_only_key"));
        form.update(cx, |m, cx| m.use_key("other".into(), win, cx));
        assert_eq!(w.read(cx).settings.default_ssh_key, "my key");
        w.update(cx, |w, _| w.settings.default_ssh_user = "changed".into());
        form.update(cx, |m, cx| m.fill_editor(Some(original.id), win, cx));
        let edited = form.read(cx).profile(cx);
        assert_eq!(edited.user, original.user);
        assert_eq!(edited.private_key, original.private_key);
    })
    .unwrap();
    assert_eq!(catalog::load(&path).unwrap().profiles[0], original);
}

#[gpui_kit::test]
async fn save_update_select_and_confirm_removal_without_reusing_passwords(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(760.), px(480.)),
                ))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let form = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.clone()), cx);
            workspace.update(cx, |w, cx| {
                Manager::dialog(store, w.active, super::Page::Account, None, win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("ok").visible());
        assert!(win.find("ok").bounds().bottom() <= px(480.));
        assert!(win.find("ssh-save").visible());
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(form.read(cx).error, Some("ssh.profile.invalid_host"));
        for (field, value) in [
            ("ssh.profile.name", "Работа"),
            ("server.groups.title", "Team/A"),
            ("ssh.host", "host.test"),
            ("ssh.user", "me"),
        ] {
            win.click(field, cx);
            win.input(value, cx);
        }
        // On a short window the last rows sit below the fold.
        win.render_frame(cx);
        win.scroll(
            "server-fields",
            ScrollDelta::Pixels(point(px(0.), px(-180.))),
            cx,
        );
        win.render_frame(cx);
        for (field, value) in [("keyfile", "my key"), ("password", "never-save")] {
            assert!(win.find(field).visible());
            win.click(field, cx);
            win.input(value, cx);
        }
        assert_eq!(form.read(cx).key.read(cx).value().as_str(), "my key");
        assert_eq!(
            form.read(cx).password.read(cx).value().as_str(),
            "never-save"
        );
        win.scroll(
            "server-fields",
            ScrollDelta::Pixels(point(px(0.), px(180.))),
            cx,
        );
        win.render_frame(cx);
        win.click("server.options", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);

        win.click("ssh.profile.scheme", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.press("down", cx);
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        form.update(cx, |m, cx| {
            m.scrollback
                .update(cx, |f, cx| f.set_value("oops", win, cx));
            assert!(m.connection(cx).is_none());
            assert_eq!(m.error, Some("server.terminal.scrollback_error"));
            for (f, value) in [(&m.cols, "121"), (&m.rows, "39"), (&m.scrollback, "0")] {
                f.update(cx, |f, cx| f.set_value(value, win, cx));
            }
        });
        win.click("ssh-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let contents = fs::read_to_string(&path).unwrap();
    assert!(!contents.contains("never-save"));
    let saved = catalog::load(&path).unwrap();
    let profile = &saved.profiles[0];
    assert_eq!(profile.port, 22);
    assert_eq!(profile.group, "Team/A");
    assert_eq!(profile.private_key, "my key");
    assert_eq!(profile.prefs.scheme(), Some(Scheme::Light));
    assert_eq!(profile.prefs.cols, Some(121));
    assert_eq!(profile.prefs.rows, Some(39));
    assert_eq!(profile.prefs.scrollback, Some(0));
    let panel = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("ssh.host").is_none());
            assert!(form.read(cx).password.read(cx).value().is_empty());
            let store = form.read(cx).store.clone();
            workspace.update(cx, |w, cx| {
                let panel = Manager::sidebar(w, Some(store), win, cx);
                w.servers = Some(panel.clone());
                w.server_view.visible = true;
                w.server_view.pinned = true;
                cx.notify();
                panel
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("ssh-new", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find_all("ssh-profiles").len(), 1);
        assert!(win.find("ssh.host").visible());
        assert!(win.try_find("ssh-remove").is_none());
        assert!(win.find("pick-server-group").visible());
        win.scroll(
            "server-fields",
            ScrollDelta::Pixels(point(px(0.), px(-155.))),
            cx,
        );
        win.render_frame(cx);
        win.click("password", cx);
        win.input("other-secret", cx);
        win.click("cancel", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("server", profile.id as usize)).is_none());
        for group in ["Team", "Team/A"] {
            win.click(
                gpui_kit::SharedString::from(format!("server-group-{group}")),
                cx,
            );
            win.render_frame(cx);
        }
        win.click(("server", profile.id as usize), cx);
        win.render_frame(cx);
        assert!(win.try_find("ssh.host").is_none());
        let req = panel.update(cx, |m, cx| m.connection(cx)).unwrap();
        assert_eq!(req.profile, Some(profile.id));
        assert!(req.options.trusted_fingerprint.is_none() && req.options.password.is_empty());
    })
    .unwrap();
    let form = cx
        .update_window(window, |_, win, cx| {
            let store = panel.read(cx).store.clone();
            workspace.update(cx, |w, cx| {
                Manager::dialog(
                    store,
                    w.active,
                    super::Page::Account,
                    Some(profile.id),
                    win,
                    cx,
                )
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find_all("ssh-profiles").len(), 1);
        let current = form.read(cx);
        assert!(current.password.read(cx).value().is_empty());
        assert_eq!(current.cols.read(cx).value().as_str(), "121");
        assert_eq!(current.rows.read(cx).value().as_str(), "39");
        assert_eq!(current.scrollback.read(cx).value().as_str(), "0");
        win.click("ssh.user", cx);
        win.press("end", cx);
        win.input("2", cx);
        assert_eq!(
            form.update(cx, |m, cx| m.connection(cx)).unwrap().profile,
            None
        );
        win.click("ssh-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(catalog::load(&path).unwrap().profiles[0].user, "me2");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-remove-current", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(catalog::load(&path).unwrap().profiles.len(), 1);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(catalog::load(&path).unwrap().profiles.is_empty());
    workspace.update(cx, |w, _| assert!(w.servers_visible()));
    for (button, visible, pinned) in [
        ("server-hide", false, true),
        ("server-button", true, true),
        ("pin-servers", true, false),
        ("server-hide", false, false),
        ("server-button", true, false),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(button, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let w = workspace.read(cx);
            assert_eq!(w.servers_visible(), visible);
            assert_eq!(w.server_view.pinned, pinned);
            assert_eq!(w.servers.as_ref(), Some(&panel));
        });
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(!workspace.read(cx).servers_visible()));
}

#[gpui_kit::test]
async fn sort_preserves_selection_and_import_undo_and_does_not_rewrite_the_catalog(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    fs::write(&path, OLD).unwrap();
    let before = catalog::load(&path).unwrap();
    let mut imported = before.clone();
    let mut extra = imported.profiles[0].clone();
    let id = imported.new_id();
    extra.id = id;
    extra.name = "A".into();
    extra.host = "a.invalid".into();
    imported.save_profile(extra).unwrap();
    imported.ensure_group("One").unwrap();
    let imported = catalog::save_change(&path, &before, imported, true).unwrap();
    let tree = path.with_extension("tree.json");
    crate::settings::write_json(&tree, &vec!["One"]).unwrap();
    let raw = fs::read(&path).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let panel = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.clone()), cx);
            w.update(cx, |w, cx| {
                let panel = Manager::sidebar(w, Some(store), win, cx);
                w.servers = Some(panel.clone());
                w.server_view.visible = true;
                w.server_view.pinned = true;
                w.server_view.width = 14;
                cx.notify();
                panel
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let store = panel.read(cx).store.read(cx);
        assert!(store.can_undo_import && store.expanded.contains("One"));
        assert_eq!(
            panel.read(cx).visible_servers(cx),
            [before.profiles[0].id, id]
        );
        win.click("server-check-mode", cx);
        win.render_frame(cx);
        win.click(("check-server", id as usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let click = |key: &'static str, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match key {
                "server.catalog.by_name"
                | "legacy.undo.action"
                | "server.catalog.default_settings" => {
                    let mut menu = win.within("popup-menu");
                    let action = menu.find_by_label(&itinavis::label(key));
                    menu.click(action.path().last().unwrap().clone(), cx);
                }
                _ => win.click(key, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    click("server.catalog.sort", cx);
    click("server.catalog.by_name", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let m = panel.read(cx);
        let s = m.store.read(cx);
        assert!(
            s.order == crate::sidebar_tree::TreeOrder::Alphabetic && !s.busy && s.can_undo_import
        );
        assert_eq!(m.visible_servers(cx), [id, before.profiles[0].id]);
        assert!(s.checked.contains(&id));
        assert_eq!(s.data, imported);
        let pair = win.find(("server-both", id as usize));
        assert!(pair.visible() && pair.disabled() != Some(true));
        let heading = win.find("server-heading").bounds();
        for id in ["server-manage", "pin-servers"] {
            let rect = win.find(id).bounds();
            assert!(rect.top() >= heading.top() && rect.bottom() <= heading.bottom());
            assert!(rect.right() <= heading.right());
        }
        let gear = win.find("server-manage").bounds();
        for id in [
            "ssh-new",
            "server.groups.new",
            "legacy-menu",
            "server-refresh",
        ] {
            let item = win.find(id).bounds();
            assert!(item.left() >= heading.left() && item.right() <= gear.left());
            assert!(
                (item.center().y - gear.center().y).abs() <= px(1.),
                "{id}: {item:?}, {gear:?}"
            );
        }
        assert!(
            win.find("server-manage").bounds().right() <= win.find("server-list").bounds().right()
        );
    })
    .unwrap();
    assert_eq!(raw, fs::read(&path).unwrap());
    assert!(
        crate::settings::read_json::<super::TreeState>(&tree)
            .unwrap()
            .alphabetic
    );
    click("server-clear-selection", cx);
    click("legacy-menu", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let menu = win.within("popup-menu");
        assert!(
            menu.find_by_label(&itinavis::label("legacy.xml.title"))
                .visible()
        );
        assert!(
            menu.try_find_by_label(&itinavis::label("legacy.pick"))
                .is_none()
        );
    })
    .unwrap();
    click("legacy.undo.action", cx);
    click("cancel", cx);
    assert_eq!(raw, fs::read(&path).unwrap());
    click("legacy-menu", cx);
    click("legacy.undo.action", cx);
    click("ok", cx);
    assert_eq!(catalog::load(&path).unwrap(), before);
    cx.update(|cx| assert!(!panel.read(cx).store.read(cx).can_undo_import));
    click("server-manage", cx);
    click("server.catalog.default_settings", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("ssh.host").is_none());
        assert!(win.find("ssh-save").visible());
        assert_eq!(win.find_all("ssh-profiles").len(), 1);
        win.click("cancel", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn server_list_selects_edits_and_opens_only_the_requested_channels(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    fs::write(&path, OLD).unwrap();
    let old = catalog::load(&path).unwrap();
    let mut data = old.clone();
    assert_eq!(Mode::default(), Mode::Terminal);
    data.profiles[0].prefs.mode = Some(Mode::Files);
    let mut second = data.profiles[0].clone();
    second.id = data.new_id();
    second.name = "Second".into();
    second.host = "second.invalid".into();
    second.prefs.mode = Some(Mode::Terminal);
    second.prefs.double_click = Some(Mode::Files);
    data.save_profile(second).unwrap();
    let data = catalog::save(&path, &old, data).unwrap();
    let first = data.profiles[0].id as usize;
    let second = data.profiles[1].id as usize;
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let panel = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.clone()), cx);
            workspace.update(cx, |w, cx| {
                let panel = Manager::sidebar(w, Some(store), win, cx);
                w.servers = Some(panel.clone());
                w.server_view.visible = true;
                w.server_view.pinned = true;
                w.server_view.width = 16;
                // Hold the queue so no network operation can start.
                w.connecting = true;
                cx.notify();
                panel
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let list = win.find("server-list").bounds();
        let name = win.find(("server", first)).bounds();
        let ssh = win.find(("server-ssh", first)).bounds();
        let pair = win.find(("server-both", first)).bounds();
        let files = win.find(("server-files", first)).bounds();
        assert!(name.size.width > px(32.) && name.right() <= ssh.left());
        assert_eq!(ssh.right(), pair.left());
        assert_eq!(pair.right(), files.left());
        assert!(files.right() <= list.right());
        for (key, first_button) in [
            ("server-ssh", ssh),
            ("server-both", pair),
            ("server-files", files),
        ] {
            let second_button = win.find((key, second)).bounds();
            assert_eq!(second_button.left(), first_button.left());
            assert_eq!(first_button.size, ssh.size);
            assert_eq!(first_button.top(), ssh.top());
        }
        win.click(("server", first), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(panel.read(cx).selected, Some(first as u64));
        assert!(win.try_find("ssh.host").is_none());
        assert!(workspace.read(cx).server_queue.is_empty());
        win.click(("server-ssh", first), cx);
        win.click(("server-both", first), cx);
        win.click(("server-files", first), cx);
        win.click(("server-ssh", second), cx);
        win.click(("server-files", second), cx);
        win.double_click(("server", second), cx);
        win.double_click(("server", first), cx);
    })
    .unwrap();
    cx.run_until_parked();
    workspace.update(cx, |w, _| {
        assert_eq!(w.server_queue.len(), 7);
        for (index, mode) in [
            (0, Mode::Terminal),
            (0, Mode::Both),
            (0, Mode::Files),
            (1, Mode::Terminal),
            (1, Mode::Files),
            (1, Mode::Files),
            (0, Mode::Terminal),
        ] {
            let request = w.server_queue.pop_front().unwrap();
            assert_eq!(request.original, data.profiles[index]);
            assert_eq!(request.prefs.mode, Some(mode));
            assert!(request.target == super::Destination::Tab);
        }
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for modifiers in [
            gpui_kit::Modifiers {
                shift: true,
                ..Default::default()
            },
            gpui_kit::Modifiers {
                control: true,
                ..Default::default()
            },
        ] {
            win.click(("server", first), cx);
            win.click_with_modifiers(("server", second), modifiers, cx);
            assert_eq!(panel.read(cx).store.read(cx).checked.len(), 2);
            win.click("server-clear-selection", cx);
        }
        win.click("server-check-mode", cx);
        win.render_frame(cx);
        win.click(("check-server", first), cx);
        win.click(("check-server", second), cx);
    })
    .unwrap();
    cx.run_until_parked();
    for (button, row_button, mode) in [
        ("server-open-ssh", "server-ssh", Mode::Terminal),
        ("server-open-files", "server-files", Mode::Files),
        ("server-open-many", "server-both", Mode::Both),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let action = win.find(button);
            assert!(action.visible());
            let count = win.find("server-selection-count").bounds();
            let rect = action.bounds();
            assert_eq!(rect.size, win.find((row_button, first)).bounds().size);
            assert!((rect.center().y - count.center().y).abs() <= px(1.));
            assert!(rect.left() >= count.right());
            assert!(rect.right() <= win.find("server-list").bounds().right());
            let batch = win.find("server-batch").bounds();
            let delete = win.find("server-remove-current").bounds();
            assert!(batch.right() <= delete.left());
            assert!((batch.center().y - delete.center().y).abs() <= px(1.));
            win.click(button, cx);
        })
        .unwrap();
        cx.run_until_parked();
        workspace.update(cx, |w, _| {
            assert_eq!(w.server_queue.len(), 2);
            for profile in &data.profiles {
                let request = w.server_queue.pop_front().unwrap();
                assert_eq!(&request.original, profile);
                assert_eq!(request.prefs.mode, Some(mode));
            }
        });
    }
    cx.update_window(window, |_, win, cx| {
        win.click("server-clear-selection", cx);
        win.render_frame(cx);
        assert!(panel.read(cx).store.read(cx).checked.is_empty());
        win.right_click(("server", second), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("ssh.host").is_none());
        let mut menu = win.within("popup-menu");
        let entry = menu.find_by_label(&itinavis::label("ssh.prompt.edit"));
        menu.click(entry.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("ssh.host").visible());
        assert!(win.find("ssh-remove").visible());
        assert_eq!(panel.read(cx).selected, Some(second as u64));
    })
    .unwrap();
    assert_eq!(catalog::load(&path).unwrap(), data);
}

#[gpui_kit::test]
async fn group_review_cancel_apply_and_independent_login_tabs(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    fs::write(&path, OLD).unwrap();
    let before = catalog::load(&path).unwrap();
    let mut group = before.clone();
    group.ensure_group("Team").unwrap();
    group.profiles[0].group = "Team".into();
    let mut second = group.profiles[0].clone();
    second.id = group.new_id();
    second.name = "Second".into();
    second.port = 3333;
    second.host = "another.test".into();
    group.save_profile(second).unwrap();
    let group = catalog::save(&path, &before, group).unwrap();
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let manager = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.clone()), cx);
            w.update(cx, |w, cx| {
                Manager::dialog(store, w.active, super::Page::Summary, None, win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    let click = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if matches!(key, "ok" | "cancel") {
                let instance = if key == "cancel" { 2usize } else { 3usize };
                win.within(("dialog-instance", instance)).click(key, cx);
            } else {
                win.click(key, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    for key in [
        "server-check-mode",
        "group-check-Team",
        "server-batch",
        "change-ssh.port",
        "ssh-save",
        "cancel",
    ] {
        click(cx, key);
    }
    assert_eq!(catalog::load(&path).unwrap(), group);
    click(cx, "ssh-save");
    click(cx, "ok");
    let mut expected = group;
    for p in &mut expected.profiles {
        p.port = 22;
    }
    assert_eq!(catalog::load(&path).unwrap(), expected);
    // Keep the handshake pending on loopback. The two tabs must be independently
    // cancellable before the peer sends its SSH identification.
    // The real login threads wake GPUI when they report connection stages.
    cx.background_executor.allow_parking();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    cx.update(|cx| {
        manager.read(cx).store.clone().update(cx, |store, cx| {
            for profile in &mut store.data.profiles {
                profile.host = "127.0.0.1".into();
                profile.port = listener.local_addr().unwrap().port();
            }
            cx.notify();
        });
    });
    click(cx, "group-check-Team");
    click(cx, "server-open-many");
    cx.update(|cx| {
        assert!(!w.read(cx).connecting);
        assert_eq!(
            w.read(cx)
                .files
                .values()
                .filter(|s| s.attempt.is_some())
                .count(),
            2
        );
        assert!(w.read(cx).server_queue.is_empty());
    });
    for remaining in [1, 0] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("ssh-login").visible());
            win.click("ssh-cancel", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(
                w.read(cx)
                    .files
                    .values()
                    .filter(|s| s.attempt.is_some())
                    .count(),
                remaining
            );
        });
    }
    cx.update(|cx| {
        assert!(!w.read(cx).connecting);
        assert!(w.read(cx).server_queue.is_empty());
        assert!(w.read(cx).files.values().all(|slot| slot.session.is_none()));
    });
    // Choosing SSH from the plus menu leaves the source tab intact and opens
    // another tab in that group.
    let (anchor, previous, count) = cx
        .update_window(window, |_, win, cx| {
            let store = manager.read(cx).store.clone();
            w.update(cx, |w, cx| {
                w.servers = Some(Manager::sidebar(w, Some(store), win, cx));
                let anchor = w.active;
                w.choose_tab(anchor, None, win, cx);
                (anchor, w.files[&anchor].pane.entity_id(), w.files.len())
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("ssh.sidebar.servers", anchor), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-group-Team", cx);
        win.render_frame(cx);
        // The shared store still has the two marks from the batch above.
        win.click("server-clear-selection", cx);
        win.render_frame(cx);
        win.double_click(("server", expected.profiles[0].id as usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = w.read(cx);
        assert_eq!(w.files.len(), count + 1);
        assert_eq!(w.files[&anchor].pane.entity_id(), previous);
        assert_eq!(w.group(anchor), w.group(w.active));
        assert_ne!(w.active, anchor);
        assert!(w.files[&w.active].attempt.is_some());
    });
    click(cx, "ssh-cancel");
}

#[gpui_kit::test]
async fn s3_profile_round_trip_without_credentials(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(760.), px(480.)),
                ))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let form = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.clone()), cx);
            workspace.update(cx, |w, cx| {
                Manager::dialog(store, w.active, super::Page::Account, None, win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("storage.type", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("s3.bucket").visible());
        win.click("s3.bucket", cx);
        win.input("s3://demo/data/reports", cx);
        form.update(cx, |m, cx| {
            m.name.update(cx, |f, cx| f.set_value("Archive", win, cx));
            m.storage.auth.update(cx, |f, cx| {
                f.set_selected_value(&"s3.credentials.manual", win, cx)
            });
            for field in [&m.storage.secret, &m.storage.access, &m.storage.token] {
                field.update(cx, |f, cx| f.set_value("never-persist-this-value", win, cx));
            }
            let request = m.connection(cx).unwrap();
            assert_eq!(request.prefs.mode, Some(Mode::Files));
            assert!(request.credentials.is_some());
            assert_eq!(request.title(), "s3://demo/data/reports");
            assert!(request.options.password.is_empty());
        });
        win.click("ssh-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("never-persist"));
    let saved = catalog::load(&path).unwrap();
    assert_eq!(saved.profiles[0].caption(), "s3://demo/data/reports");
    cx.update_window(window, |_, win, cx| {
        form.update(cx, |m, cx| {
            m.choose(Some(saved.profiles[0].id), win, cx);
            assert!(m.storage.secret.read(cx).value().is_empty());
            assert!(m.connection(cx).is_none());
            assert_eq!(m.error, Some("s3.credentials.keys_needed"));
        });
        let store = form.read(cx).store.clone();
        workspace.update(cx, |w, cx| {
            w.connecting = true;
            Manager::dialog(store, w.active, super::Page::Summary, None, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let id = saved.profiles[0].id as usize;
        assert!(win.try_find(("server-ssh", id)).is_none());
        assert!(win.try_find(("server-both", id)).is_none());
        win.click(("server-files", id), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("ssh-save").is_none());
        assert!(workspace.read(cx).server_queue.is_empty());
        for id in ["s3.credentials.access", "s3.credentials.secret"] {
            win.click(id, cx);
            win.input("never-persist-this-value", cx);
        }
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    workspace.update(cx, |w, _| {
        let request = w.server_queue.pop_front().unwrap();
        assert_eq!(request.original, saved.profiles[0]);
        assert_eq!(request.prefs.mode, Some(Mode::Files));
        assert!(request.credentials.is_some());
    });
    assert_eq!(catalog::load(&path).unwrap(), saved);
}

#[test]
fn forwarding_is_profile_only_and_batch_review_respects_the_field_mask() {
    use itinavis_ssh::PortForward;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    fs::write(&path, OLD).unwrap();
    let baseline = catalog::load(&path).unwrap();
    let mut next = baseline.clone();
    let mut patch = baseline.profiles[0].clone();
    let rule = PortForward {
        enabled: true,
        remote: false,
        dynamic: false,
        listen_port: 7040,
        host: "example.test".into(),
        port: 6600,
    };
    patch.prefs.forwards.push(rule.clone());
    patch.prefs.keepalive_secs = Some(0);
    patch.prefs.connect_timeout_secs = Some(5);
    assert!(
        Preferences::default()
            .resolved(&patch.prefs)
            .forwards
            .is_empty()
    );
    let current = &mut next.profiles[0];
    assert_eq!(
        editor::apply_changes(current, &patch, &["server.transport.keepalive"].into()).len(),
        1
    );
    assert_eq!(current.prefs.keepalive_secs, Some(0));
    assert!(current.prefs.forwards.is_empty());
    let changes = editor::apply_changes(
        current,
        &patch,
        &["server.transport.timeout", "server.connection.forwards"].into(),
    );
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().any(|s| s.contains("example.test:6600")));
    assert_eq!(*current, patch);
    let next = catalog::save(&path, &baseline, next).unwrap();
    assert_eq!(catalog::load(&path).unwrap(), next);
    let prefs = &mut patch.prefs;
    prefs.forwards.push(rule);
    assert_eq!(prefs.validate(), Err("server.connection.forward_error"));
    prefs.forwards[1].remote = true;
    prefs.validate().unwrap();
    prefs.connect_timeout_secs = Some(0);
    assert_eq!(prefs.validate(), Err("server.transport.timeout_error"));
    prefs.connect_timeout_secs = None;
    prefs.keepalive_secs = Some(3601);
    assert_eq!(prefs.validate(), Err("server.transport.keepalive_error"));
}

#[gpui_kit::test]
async fn dynamic_forward_editor_saves_only_a_local_listening_port(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let baseline = Catalog::default();
    let mut next = baseline.clone();
    next.save_profile(Profile {
        id: 1,
        name: "Test".into(),
        host: "test.invalid".into(),
        user: "test".into(),
        port: 22,
        storage: None,
        private_key: String::new(),
        agent: None,
        favorite: false,
        group: String::new(),
        prefs: Preferences::default(),
    })
    .unwrap();
    catalog::save(&path, &baseline, next).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(WindowOptions::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1250.), px(1050.)));
    let store = cx.update(|cx| Store::open(Ok(path.clone()), cx));
    cx.run_until_parked();
    let form = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                Manager::dialog(store, w.active, super::Page::Options, Some(1), win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.scroll(
            "server-fields",
            ScrollDelta::Pixels(point(px(0.), px(-5000.))),
            cx,
        );
        win.render_frame(cx);
        win.click("forward-add", cx);
        win.render_frame(cx);
        win.scroll(
            "server-fields",
            ScrollDelta::Pixels(point(px(0.), px(-5000.))),
            cx,
        );
        win.render_frame(cx);
        win.click(("forward-dynamic", 0usize), cx);
        win.click(("forward.listen", 0usize), cx);
        win.input("1080", cx);
        win.click(("forward-enabled", 0usize), cx);
        win.render_frame(cx);
        assert!(win.try_find(("forward.target", 0usize)).is_none());
        assert!(win.try_find(("forward.port", 0usize)).is_none());
        assert!(form.read(cx).profile(cx).prefs.forwards[0].dynamic);
        win.click("ssh-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let saved = catalog::load(&path).unwrap();
    let rules = &saved.profile(1).unwrap().prefs.forwards;
    assert_eq!(
        rules,
        &[itinavis_ssh::PortForward {
            dynamic: true,
            listen_port: 1080,
            enabled: true,
            ..Default::default()
        }]
    );
    assert!(super::network::summary(rules).contains("SOCKS5"));
}
