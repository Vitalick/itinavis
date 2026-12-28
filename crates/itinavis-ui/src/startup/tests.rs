use super::{FolderMode, Settings, Workspace, config_file, initialize_profile};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::FileDesign;
use std::{fs, path::Path, sync::Arc};

#[test]
fn profile_defaults_are_native_and_do_not_replace_existing_settings_or_sessions() {
    let profile = config_file("appearance").unwrap();
    let saved = config_file("workspace.json").unwrap();
    fs::write(&saved, b"{}").unwrap();
    initialize_profile().unwrap();
    assert!(!profile.exists());
    fs::remove_file(saved).unwrap();
    initialize_profile().unwrap();
    let mut defaults = Settings::read();
    let expected = if cfg!(target_os = "macos") {
        FileDesign::Finder
    } else if cfg!(windows) {
        FileDesign::Explorer
    } else {
        FileDesign::Places
    };
    assert_eq!(defaults.options.design, expected);
    assert!(!defaults.startup.dual && defaults.restore_layout);
    defaults.options.design = FileDesign::Classic;
    defaults.select_opening(Some(FolderMode::Home));
    defaults.save().unwrap();
    let before = fs::read(&profile).unwrap();
    initialize_profile().unwrap();
    assert_eq!(fs::read(&profile).unwrap(), before);
    assert_eq!(Settings::read().opening(), Some(FolderMode::Home));
}

fn local(path: &Path) -> Location {
    Location {
        source: Arc::new(LocalFiles),
        path: path.into(),
    }
}

#[gpui_kit::test]
async fn invalid_quick_connect_keeps_the_address_focused_until_corrected(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let base = local(temp.path());
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            crate::bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::init_workspace(base, true, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1100.), px(760.)));
    cx.run_until_parked();
    workspace.update(cx, |w, _| w.connecting = true);
    for (action, invalid, error) in [
        ("enter", "user@host:70000", "ssh.profile.invalid_port"),
        ("lightning", " ssh://a@@host ", "ssh.quick.invalid"),
        ("alt-q", "tcp://host.test", "ssh.profile.invalid_port"),
    ] {
        let (field, message) = if action == "alt-q" {
            ("enter-host-dialog", "quick-dialog-error")
        } else {
            ("enter-host", "quick-home-error")
        };
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            win.render_frame(cx);
            if action == "alt-q" {
                win.press("alt-q", cx);
                win.render_frame(cx);
            } else {
                win.click("enter-host", cx);
            }
            win.input(invalid, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            if action == "lightning" {
                win.click("home-quick-connect", cx);
            } else {
                win.press("enter", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("quick-protocol").is_none());
            assert_eq!(win.find(field).value(), Some(invalid));
            assert_eq!(win.find(field).focused(), Some(true));
            assert_eq!(
                win.find(message).label(),
                Some(itinavis::label(error).as_str())
            );
            assert!(win.find(message).visible());
            assert!(workspace.read(cx).server_queue.is_empty());
            assert!(workspace.read(cx).files.is_empty());
            win.press(crate::tests::SELECT_ALL_TEXT, cx);
            win.input("sftp://dev@host.test:2222", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find(message).is_none());
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find(field).value(), Some("sftp://dev@host.test:2222"));
            workspace.update(cx, |w, cx| w.accept_queued_quick_connect(win, cx));
            win.render_frame(cx);
            assert!(win.try_find("enter-host-dialog").is_none());
            assert!(win.try_find("quick-protocol").is_none());
            assert_eq!(win.find("enter-host").value(), Some(""));
            workspace.update(cx, |w, _| {
                assert_eq!(w.server_queue.len(), 1);
                w.server_queue.clear();
            });
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn quick_connect_works_on_startup_and_from_empty_windows(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let mut settings = Settings::read();
    settings.select_opening(Some(FolderMode::Home));
    settings.save().unwrap();
    crate::settings::write_json(&config_file("quick-connect.json").unwrap(), &true).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
        crate::bind_keys(cx);
    });
    for secondary in [false, true] {
        let base = local(temp.path());
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::init_workspace(base, secondary, secondary, win, cx))
                })
            })
            .await
            .unwrap();
        cx.run_until_parked();
        for action in [
            None,
            Some("alt-q"),
            Some("alt-shift-q"),
            Some("inline"),
            Some("lightning"),
            Some("button"),
            Some("reuse"),
        ] {
            if secondary && action.is_none() {
                continue;
            }
            cx.update_window(window, |_, win, cx| {
                win.activate_window();
                win.render_frame(cx);
                assert!(workspace.read(cx).files.is_empty());
                assert_eq!(workspace.read(cx).start_page.is_some(), !secondary);
                assert!(win.try_find("ssh.host").is_none());
                let input = win.find("enter-host");
                assert!(input.visible());
                let bolt = win.find("home-quick-connect").bounds();
                assert!(win.find("quick-connect-title").bounds().bottom() <= input.bounds().top());
                assert!(input.bounds().right() <= bolt.left());
                assert!(bolt.bottom() <= win.find("empty-ssh").bounds().top());
                workspace.update(cx, |w, _| w.connecting = true);
                assert!(win.find("empty-ssh").visible());
                assert_eq!(
                    win.find("empty-ssh").label(),
                    Some(itinavis::label("ssh.quick.connect").as_str())
                );
                match action {
                    Some("inline" | "lightning" | "button") => {
                        win.click("enter-host", cx);
                        win.input("sftp://dev@vm.test:2222", cx);
                        match action {
                            Some("button") => win.click("empty-ssh", cx),
                            Some("lightning") => win.click("home-quick-connect", cx),
                            _ => win.press("enter", cx),
                        }
                    }
                    Some("alt-q") => {
                        win.press("alt-q", cx);
                        win.render_frame(cx);
                        assert!(win.find("enter-host-dialog").visible());
                        assert!(win.try_find("ssh.host").is_none());
                        win.input("dev@vm.test", cx);
                        win.press("enter", cx);
                    }
                    Some("reuse") => {
                        assert_eq!(
                            win.find("enter-host").value(),
                            Some("sftp://dev@vm.test:2222")
                        );
                        win.click("enter-host", cx);
                        win.press("alt-shift-q", cx);
                    }
                    Some(key) => win.press(key, cx),
                    None => workspace.update(cx, |w, cx| w.startup(win, cx)),
                }
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                if matches!(action, Some("inline" | "lightning" | "alt-q")) {
                    workspace.update(cx, |w, cx| w.accept_queued_quick_connect(win, cx));
                    win.render_frame(cx);
                    assert!(win.try_find("ssh.host").is_none());
                    assert!(win.try_find("enter-host-dialog").is_none());
                    workspace.update(cx, |w, _| {
                        assert_eq!(w.server_queue.len(), 1);
                        w.server_queue.clear();
                    });
                    return;
                }
                assert!(workspace.read(cx).server_queue.is_empty());
                assert!(
                    win.try_find("ssh.host")
                        .is_some_and(|field| field.visible()),
                    "{secondary} {action:?} focused={} notice={:?}",
                    workspace.read(cx).focus.contains_focused(win, cx),
                    workspace.read(cx).notice
                );
                if matches!(action, Some("button" | "reuse")) {
                    assert_eq!(win.find("quick-protocol").label(), Some("SFTP"));
                    assert_eq!(win.find("ssh.user").value(), Some("dev"));
                    assert_eq!(win.find("ssh.host").value(), Some("vm.test"));
                    assert_eq!(win.find("ssh.port").value(), Some("2222"));
                }
                win.click("cancel", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
    }
}

#[gpui_kit::test]
async fn home_opens_a_favorite_and_configures_both_start_folders(cx: &mut TestAppContext) {
    use itinavis_config::bookmarks::{Owner, save};
    let temp = tempfile::tempdir().unwrap();
    let left = temp.path().join("Документы");
    let right = temp.path().join("Архив");
    for path in [&left, &right] {
        fs::create_dir(path).unwrap();
    }
    save(
        &config_file("bookmarks.json").unwrap(),
        Owner::Local,
        &[],
        &[right.display().to_string()],
    )
    .unwrap();
    let mut settings = Settings::read();
    settings.select_opening(Some(FolderMode::Home));
    settings.save().unwrap();
    let base = local(temp.path());
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            crate::bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(base, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(820.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("start-page").visible());
        assert!(win.find("start-browse").visible());
        assert!(win.find(("start-favorite", 0usize)).visible());
        assert!(workspace.read(cx).files.is_empty());
        win.click("start-settings", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("startup.open", cx);
        win.render_frame(cx);
        win.click("startup.pair", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for (i, path) in [&left, &right].into_iter().enumerate() {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(("startup-browse", i)).visible());
            win.click(("startup-browse", i), cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|options| {
            assert!(options.directories && !options.files && !options.multiple);
            Some(vec![path.clone()])
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find(("startup-path", i)).value(), path.to_str());
        })
        .unwrap();
    }
    cx.update_window(window, |_, win, cx| win.click("ok", cx))
        .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    let saved = Settings::read();
    assert_eq!(saved.opening(), Some(FolderMode::Pair));
    assert_eq!(saved.startup_folders.paths, [left, right.clone()]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("start-favorite", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(w.start_page.is_none());
        assert_eq!(w.files.len(), 1);
        assert_eq!(w.active_pane(cx).folder().path, right);
    });
}

#[gpui_kit::test]
async fn unavailable_start_folder_can_be_retried_without_replacing_the_preset(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("unmounted");
    initialize_profile().unwrap();
    let mut settings = Settings::read();
    settings.select_opening(Some(FolderMode::Single));
    settings.startup_folders.paths[0] = missing.clone();
    settings.save().unwrap();
    let base = local(temp.path());
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(base, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(820.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("listing-error").visible());
        assert!(win.find("retry-listing").visible());
        fs::create_dir(&missing).unwrap();
        win.click("retry-listing", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("listing-error").is_none());
        assert_eq!(workspace.read(cx).active_pane(cx).folder().path, missing);
        assert!(workspace.read(cx).active_pane(cx).ready());
    })
    .unwrap();
    assert_eq!(Settings::read().startup_folders.paths[0], missing);
}

#[gpui_kit::test]
async fn startup_opening_presets_and_explicit_paths(cx: &mut TestAppContext) {
    use FolderMode::*;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let a = root.join("first");
    let b = root.join("second");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    initialize_profile().unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
    });
    for (mode, expected) in [
        (None, vec![root]),
        (Some(Current), vec![root]),
        (Some(Single), vec![a.as_path()]),
        (Some(Pair), vec![a.as_path(), b.as_path()]),
        (Some(Home), vec![]),
    ] {
        let mut settings = Settings::read();
        settings.select_opening(mode);
        settings.startup_folders.paths = [a.clone(), b.clone()];
        settings.save().unwrap();
        let start = local(root);
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(start, win, cx))
                })
            })
            .await
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                assert_eq!(w.files.len(), expected.len(), "{mode:?}");
                assert_eq!(w.groups.len(), expected.len(), "{mode:?}");
                assert_eq!(w.start_page.is_some(), mode == Some(Home));
                for (id, path) in expected.iter().enumerate() {
                    let pane = w.files[&id].pane.read(cx);
                    assert_eq!(pane.folder().path, *path);
                    assert_eq!(pane.design(), settings.options.design);
                }
                if mode.is_some() {
                    w.files.clear();
                    w.reset_empty_window(win, cx);
                    w.groups.insert(0, crate::tabs::Group::new(0));
                    w.open_startup_folders(true, win, cx);
                    assert_eq!(w.active_pane(cx).folder().path, root);
                    assert!(w.start_page.is_none());
                    if mode == Some(Pair) {
                        assert_eq!(w.files.len(), 2);
                        assert_eq!(
                            w.files.values().last().unwrap().pane.read(cx).folder().path,
                            b
                        );
                    }
                }
            });
            win.remove_window();
        })
        .unwrap();
    }
}
