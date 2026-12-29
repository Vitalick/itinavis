use super::{Workspace, bind_keys};
mod activities;
mod batch;
mod shortcuts;
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::PaneEvent;
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Arc};

/// Exercise the in-window menu with its keyboard and pointer navigation.
pub(crate) fn use_window_menu(cx: &mut TestAppContext) {
    if cfg!(target_os = "macos") {
        cx.set_platform_info(gpui_kit::PlatformInfo {
            os: gpui_kit::OperatingSystem::Linux,
            target: gpui_kit::PlatformTarget::Native,
        });
    }
}

// GPUI text fields use the build target even when a test simulates another OS.
pub(crate) const SELECT_ALL_TEXT: &str = if cfg!(target_os = "macos") {
    "cmd-a"
} else {
    "ctrl-a"
};

// macOS puts TMPDIR under /var, a symlink. Import and recovery deliberately
// reject paths with linked ancestors. Keep ordinary drive paths on Windows.
pub(crate) fn unlinked_tempdir() -> tempfile::TempDir {
    let root = std::env::temp_dir();
    #[cfg(unix)]
    let root = root.canonicalize().unwrap();
    tempfile::tempdir_in(root).unwrap()
}

fn settle_dialog(cx: &mut TestAppContext) {
    // The toolkit defers restoring the trigger's focus even with reduced motion.
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn right_drag_returns_keyboard_focus_to_the_file_list(cx: &mut TestAppContext) {
    use gpui_kit::{
        MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, px, size,
    };
    use std::path::Path;

    let temp = tempfile::tempdir().unwrap();
    let paths = ["first.txt", "second.txt"].map(|name| {
        let path = temp.path().join(name);
        std::fs::write(&path, "unchanged").unwrap();
        Arc::<Path>::from(path)
    });
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1280.), px(900.)));
    cx.run_until_parked();
    for action in [
        "ctrl-,",
        "settings.sections.marking",
        "selection.right_button",
        "selection.right_marks",
        "ok",
        "ctrl-down",
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if action.starts_with("ctrl-") {
                win.press(action, cx);
            } else {
                win.click(action, cx);
            }
        })
        .unwrap();
        settle_dialog(cx);
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find(
                workspace
                    .read(cx)
                    .command_input_id(workspace.read(cx).active)
            )
            .focused(),
            Some(true)
        );
        let [start, end] = paths.map(|path| win.find(path).bounds().center());
        let button = MouseButton::Right;
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position: start,
                button,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: end,
                pressed_button: Some(button),
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position: end,
                button,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(workspace.read(cx).active_pane(cx).selected_items().len(), 2);
        assert!(workspace.read(cx).focus.is_focused(win));
        win.press("ctrl-m", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("batch.mask.name").focused(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn rename_checks_collisions_and_keeps_each_panes_command_draft(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("first.txt"), "first").unwrap();
    std::fs::write(temp.path().join("taken.txt"), "keep").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let keys = |cx: &mut TestAppContext, keys: &[&str]| {
        for key in keys {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                if let Some(text) = key.strip_prefix('=') {
                    win.input(text, cx);
                } else {
                    win.press(key, cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
            if *key == "enter" {
                settle_dialog(cx);
            }
        }
    };
    let command = |cx: &mut TestAppContext, text: &str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(
                win.find(
                    workspace
                        .read(cx)
                        .command_input_id(workspace.read(cx).active)
                )
                .value(),
                Some(text)
            );
        })
        .unwrap();
    };
    let name = |cx: &mut TestAppContext, text: &str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("ok").is_none());
            assert_eq!(win.find("path-entry").value(), Some(text));
            assert_eq!(win.find("path-entry").focused(), Some(true));
        })
        .unwrap();
    };
    cx.update(|cx| assert!(workspace.read(cx).active_pane(cx).on_parent()));
    keys(cx, &["down", "f2", "=taken.txt"]);
    name(cx, "taken.txt");
    keys(cx, &["enter"]);
    name(cx, "taken.txt");
    assert_eq!(
        std::fs::read(temp.path().join("taken.txt")).unwrap(),
        b"keep"
    );
    keys(cx, &["secondary-a", "=ready.txt"]);
    name(cx, "ready.txt");
    keys(cx, &["enter"]);
    let target = temp.path().join("ready.txt");
    assert_eq!(std::fs::read(&target).unwrap(), b"first");
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).selected_file_path(),
            Some(target.as_path())
        )
    });
    keys(cx, &["ctrl-f12", "=taken*", "enter", "home", "down"]);
    cx.update(|cx| {
        assert!(
            workspace
                .read(cx)
                .active_pane(cx)
                .selected_file_path()
                .unwrap()
                .ends_with("taken.txt")
        )
    });
    let filter = |cx: &mut TestAppContext, visible| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(workspace.read(cx).focus.is_focused(win));
            assert_eq!(win.try_find("clear-filter").is_some(), visible);
        })
        .unwrap();
    };
    filter(cx, true);
    keys(cx, &["ctrl-f10", "home", "down"]);
    filter(cx, false);
    keys(cx, &["ctrl-l", "=.", "enter"]);
    filter(cx, false);
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).folder().path,
            temp.path()
        )
    });
    keys(cx, &["home", "down"]);
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).selected_file_path(),
            Some(target.as_path())
        )
    });
    keys(
        cx,
        &[
            "ctrl-down",
            "=cd .",
            "enter",
            "ctrl-down",
            "=draft",
            "up",
            "up",
        ],
    );
    command(cx, "cd .");
    keys(cx, &["down", "down"]);
    command(cx, "draft");
    keys(cx, &["escape", "ctrl-t", "ctrl-down", "up"]);
    command(cx, "");
    keys(cx, &["=second", "escape", "ctrl-tab"]);
    command(cx, "draft");
}

#[gpui_kit::test]
async fn file_actions_respect_the_parent_row_command_focus_and_raw_folder_name(
    cx: &mut TestAppContext,
) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let entry = temp.path().join("[docs]");
    std::fs::create_dir(&entry).unwrap();
    std::fs::write(entry.join("note.txt"), "contents").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(
        window,
        gpui_kit::size(gpui_kit::px(760.), gpui_kit::px(480.)),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("common.delete").bounds().right() <= win.viewport_size().width);
        assert!(workspace.read(cx).active_pane(cx).on_parent());
    })
    .unwrap();
    let press = |cx: &mut TestAppContext, key| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    press(cx, "down");
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).current().unwrap().path,
            entry
        )
    });
    press(cx, "left");
    cx.update(|cx| assert!(workspace.read(cx).active_pane(cx).on_parent()));
    press(cx, "space");
    cx.update(|cx| {
        let pane = workspace.read(cx).active_pane(cx);
        assert!(pane.on_parent());
        let selected = pane.selected_items();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].path, temp.path());
        assert_eq!(selected[0].size, Some(8));
    });
    press(cx, "alt-enter");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("properties.copy_path", cx);
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some(temp.path().display().to_string())
        );
    })
    .unwrap();
    press(cx, "escape");
    press(cx, "space");
    cx.update(|cx| assert!(!workspace.read(cx).active_pane(cx).has_selection()));
    for key in [
        "f2", "shift-f6", "f3", "ctrl-q", "f5", "f6", "f7", "f8", "ctrl-r",
    ] {
        press(cx, key);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(workspace.read(cx).active_pane(cx).on_parent(), "{key}");
            assert!(
                win.try_find("path-entry").is_none() && win.try_find("ok").is_none(),
                "{key}"
            );
            assert!(workspace.read(cx).preview.is_none());
        })
        .unwrap();
    }
    press(cx, "down");
    press(cx, "ctrl-down");
    press(cx, "f2");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find(
                workspace
                    .read(cx)
                    .command_input_id(workspace.read(cx).active)
            )
            .focused(),
            Some(true)
        );
        assert!(win.try_find("path-entry").is_none());
    })
    .unwrap();
    press(cx, "escape");
    for apply in [false, true] {
        press(cx, "ctrl-,");
        for id in [
            "files.list",
            "files.brackets",
            "settings.selection",
            "settings.style.both_row",
            "font.monospace",
            "font.normal",
            "colors.subtle",
        ] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.find(id).visible(), "{id}");
                win.click(id, cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let left = win.find("settings.style.active_sample").bounds();
            let right = win.find("settings.style.inactive_sample").bounds();
            assert_eq!(left.size.height, right.size.height);
            assert_eq!(left.top(), right.top());
            if apply {
                win.click("ok", cx);
            } else {
                win.press("escape", cx);
            }
        })
        .unwrap();
        settle_dialog(cx);
        let saved = super::Settings::read().options;
        assert_eq!(saved.brackets, apply);
        assert_eq!(saved.selection.both.mono, apply);
    }
    for key in ["f2", "shift-f6", "footer", "context", "menu"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let path = Arc::<std::path::Path>::from(entry.as_path());
            assert_eq!(win.find(path.clone()).label(), Some("[[docs]]"));
            match key {
                "footer" => win.click("files.rename", cx),
                "context" => win.right_click(path, cx),
                "menu" => win.click("actions-menu", cx),
                _ => win.press(key, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
        if matches!(key, "menu" | "context") {
            press(cx, "down");
            press(cx, "enter");
        }
        settle_dialog(cx);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let row = win
                .find(Arc::<std::path::Path>::from(entry.as_path()))
                .bounds();
            assert!(
                row.contains(&win.find("path-entry").bounds().center()),
                "{key}"
            );
            assert!(win.try_find("ok").is_none());
            assert_eq!(win.find("path-entry").value(), Some("[docs]"), "{key}");
            assert_eq!(win.find("path-entry").focused(), Some(true), "{key}");
        })
        .unwrap();
        press(cx, "escape");
        settle_dialog(cx);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(workspace.read(cx).focus.is_focused(win), "after {key}");
        })
        .unwrap();
    }
    press(cx, "enter");
    cx.update(|cx| {
        let pane = workspace.read(cx).active_pane(cx);
        assert_eq!(pane.folder().path, entry);
        assert!(pane.on_parent());
    });
    press(cx, "enter");
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).current().unwrap().path,
            entry
        )
    });
    press(cx, "enter");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.right_click("parent-row", cx);
    })
    .unwrap();
    cx.run_until_parked();
    press(cx, "down");
    press(cx, "enter");
    settle_dialog(cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("path-entry").value(), Some("[docs]"));
        win.input("renamed", cx);
    })
    .unwrap();
    press(cx, "enter");
    settle_dialog(cx);
    let renamed = temp.path().join("renamed");
    assert_eq!(
        std::fs::read(renamed.join("note.txt")).unwrap(),
        b"contents"
    );
    cx.update(|cx| assert_eq!(workspace.read(cx).active_pane(cx).folder().path, renamed));
}

#[gpui_kit::test]
async fn startup_current_view_and_terminal_defaults_are_independent(cx: &mut TestAppContext) {
    use super::view::WorkMode;
    use gpui_kit::{Bounds, WindowBounds, WindowOptions, px, size};
    use itinavis_files_ui::Navigation;
    use itinavis_terminal::Scheme;

    let temp = tempfile::tempdir().unwrap();
    let mut profile = super::Settings::read();
    profile.ask_at_start = true;
    profile.save().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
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
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| w.startup(win, cx))
    })
    .unwrap();
    let actions = |cx: &mut TestAppContext, actions: &[&'static str]| {
        for &action in actions {
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                if action.starts_with("ctrl-") || action == "escape" {
                    win.press(action, cx);
                } else {
                    assert!(win.find(action).visible(), "{action}");
                    win.click(action, cx);
                }
            })
            .unwrap();
        }
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| win.render_frame(cx))
            .unwrap();
        settle_dialog(cx);
    };
    actions(cx, &["navigation.mode.tree", "two-panes", "ok"]);
    let second = cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(w.settings.configured);
        assert_eq!(w.settings.startup.navigation, Navigation::Tree);
        assert_eq!(w.active_pane(cx).navigation(), Navigation::Tree);
        assert_eq!(w.files.len(), 2);
        w.files[&1].pane.clone()
    });
    actions(cx, &["ctrl-shift-l", "navigation.mode.columns", "ok"]);
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.active_pane(cx).navigation(), Navigation::Columns);
        assert!(w.solo && w.destination(cx).is_none());
        assert_eq!(w.settings.startup.navigation, Navigation::Tree);
        assert_eq!(w.files[&1].pane, second);
    });
    actions(
        cx,
        &[
            "ctrl-alt-l",
            "startup.mode.ssh",
            "navigation.mode.panels",
            "ok",
        ],
    );
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.settings.startup.mode, WorkMode::Ssh);
        assert_eq!(super::Settings::read().startup, w.settings.startup);
        assert!(super::Settings::read().restore_layout);
        assert_eq!(w.mode, WorkMode::Files);
        assert_eq!(w.active_pane(cx).navigation(), Navigation::Columns);
    });
    actions(
        cx,
        &[
            "ctrl-shift-p",
            "design-switch",
            "design-profile-0",
            "escape",
        ],
    );
    cx.update(|cx| assert_eq!(workspace.read(cx).settings.scheme, Scheme::default()));
    actions(
        cx,
        &["ctrl-shift-p", "design-switch", "design-profile-0", "ok"],
    );
    cx.update(|cx| {
        assert_eq!(workspace.read(cx).settings.scheme, Scheme::Light);
        assert!(super::Settings::read().restore_layout);
    });
    actions(
        cx,
        &[
            "ctrl-shift-l",
            "navigation.mode.panels",
            "remember-view",
            "ok",
        ],
    );
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(!w.solo && w.settings.startup.dual);
        assert_eq!(w.settings.startup.mode, WorkMode::Files);
        assert_eq!(w.files[&1].pane, second);
    });
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (reopened, root) = cx
        .update(|cx| {
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(reopened, |_, win, cx| {
        root.update(cx, |w, cx| w.startup(win, cx));
        win.render_frame(cx);
        let w = root.read(cx);
        assert_eq!(w.files.len(), 2);
        assert_eq!(w.settings.scheme, Scheme::Light);
        assert!(win.try_find("startup.mode.files").is_none());
        assert!(win.try_find("ssh.host").is_none());
    })
    .unwrap();
    actions(cx, &["ctrl-shift-l", "startup.mode.both", "ok"]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("server-search").visible());
        assert!(win.try_find("ssh.host").is_none());
        assert_eq!(workspace.read(cx).mode, WorkMode::Both);
        win.press("escape", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn explicit_first_run_choice_is_preserved_without_prompting_for_ssh_on_reopen(
    cx: &mut TestAppContext,
) {
    use super::view::WorkMode;
    use itinavis_files_ui::Navigation;
    let temp = tempfile::tempdir().unwrap();
    let path = super::settings::config_file("appearance").unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
        bind_keys(cx);
    });
    for (mode, choice) in [
        (WorkMode::Files, "startup.mode.files"),
        (WorkMode::Ssh, "startup.mode.ssh"),
        (WorkMode::Both, "startup.mode.both"),
    ] {
        for (nav, item) in [
            (Navigation::Panels, "navigation.mode.panels"),
            (Navigation::Tree, "navigation.mode.tree"),
            (Navigation::Columns, "navigation.mode.columns"),
        ] {
            if path.exists() {
                std::fs::remove_file(&path).unwrap();
            }
            for first in [true, false] {
                let folder = Location {
                    source: Arc::new(LocalFiles),
                    path: temp.path().into(),
                };
                let (window, workspace) = cx
                    .update(|cx| {
                        gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                            cx.new(|cx| Workspace::new(folder, win, cx))
                        })
                    })
                    .await
                    .unwrap();
                cx.update_window(window, |_, win, cx| {
                    workspace.update(cx, |w, cx| {
                        if first {
                            w.environment_dialog(super::view::Purpose::FirstRun, win, cx);
                        } else {
                            w.startup(win, cx);
                        }
                    })
                })
                .unwrap();
                cx.run_until_parked();
                cx.update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    assert_eq!(win.try_find("startup.mode.files").is_some(), first);
                    if first {
                        win.click(choice, cx);
                        win.render_frame(cx);
                        if nav == Navigation::Panels {
                            win.click("two-panes", cx);
                        } else {
                            win.click(item, cx);
                        }
                        win.render_frame(cx);
                        win.click("ok", cx);
                    }
                })
                .unwrap();
                cx.run_until_parked();
                settle_dialog(cx);
                cx.update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    let w = workspace.read(cx);
                    assert_eq!(w.settings.startup.mode, mode);
                    let active_mode = if first { mode } else { WorkMode::Files };
                    assert_eq!(w.mode, active_mode);
                    assert_eq!(w.active_pane(cx).navigation(), nav);
                    assert_eq!(w.settings.startup.dual, nav == Navigation::Panels);
                    assert_eq!(
                        w.solo,
                        active_mode != WorkMode::Files && nav != Navigation::Panels
                    );
                    assert_eq!(
                        win.try_find("server-search").is_some(),
                        active_mode != WorkMode::Files
                    );
                    let local_pair = active_mode == WorkMode::Files && nav == Navigation::Panels;
                    assert_eq!(w.files.len(), if local_pair { 2 } else { 1 });
                    win.remove_window();
                })
                .unwrap();
                cx.run_until_parked();
            }
        }
    }
}

#[gpui_kit::test]
async fn session_bookmarks_open_the_filtered_path_in_the_same_pane(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("another folder");
    std::fs::create_dir(&path).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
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
    let items = cx.update(|cx| {
        let items = cx.new(|_| {
            vec![
                temp.path().join("unrelated").display().to_string(),
                path.display().to_string(),
            ]
            .into_iter()
            .map(itinavis_config::bookmarks::Bookmark::new)
            .collect::<Vec<_>>()
        });
        workspace.update(cx, |w, _| {
            w.files.get_mut(&0).unwrap().bookmarks = super::bookmarks::Scope::Session(items.clone())
        });
        items
    });
    for action in ["ctrl-d", "manage", "add", "search", "enter"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "manage" => {
                    assert!(!win.has_active_dialog(cx));
                    assert!(win.find(("bookmark-go", 1usize)).visible());
                    win.click("bookmark-manage", cx);
                }
                "add" => win.click("bookmark-add", cx),
                "search" => win.input("another", cx),
                key => win.press(key, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update(|cx| {
        assert_eq!(items.read(cx).len(), 3);
        let w = workspace.read(cx);
        assert_eq!(w.active_pane(cx).folder().path, path);
        assert!(w.active_pane(cx).on_parent());
        assert_eq!(w.files.len(), 1);
    });
}

#[gpui_kit::test]
async fn local_bookmark_edits_persist_and_keep_the_selected_folder(cx: &mut TestAppContext) {
    use itinavis_config::bookmarks::{Owner, load, save};
    let temp = tempfile::tempdir().unwrap();
    let file = super::settings::config_file("bookmarks.json").unwrap();
    let original = temp.path().display().to_string();
    let sub = temp.path().join("subfolder");
    std::fs::create_dir(&sub).unwrap();
    let child = sub.display().to_string();
    save(&file, Owner::Local, &[], std::slice::from_ref(&child)).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let action = |cx: &mut TestAppContext, action: &'static str| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if action.starts_with("bookmark") || action == "pane-bookmarks" {
                assert_ne!(win.find(action).disabled(), Some(true), "{action}");
                win.click(action, cx);
            } else {
                win.press(action, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    action(cx, "ctrl-d");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(win.find("bookmark-quick-add").visible());
        assert!(win.find(("bookmark-go", 0usize)).visible());
    })
    .unwrap();
    action(cx, "bookmark-quick-add");
    assert_eq!(
        load(&file, &Owner::Local).unwrap(),
        [child.clone(), original.clone()]
    );
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(win.try_find("bookmark-manage").is_none());
    })
    .unwrap();
    action(cx, "ctrl-d");
    action(cx, "bookmark-manage");
    action(cx, "down");
    action(cx, "bookmarks.up");
    assert_eq!(
        load(&file, &Owner::Local).unwrap(),
        [original, child.clone()]
    );
    action(cx, "bookmark-remove");
    assert_eq!(load(&file, &Owner::Local).unwrap(), [child]);
    action(cx, "escape");
    settle_dialog(cx);
    action(cx, "pane-bookmarks");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        win.click(("bookmark-go", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(win.try_find("bookmark-manage").is_none());
        let w = workspace.read(cx);
        assert_eq!(w.active_pane(cx).folder().path, sub);
        assert_eq!(w.files.len(), 1);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn clean_launch_restores_cursor_and_columns_even_after_a_torn_save(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let child = temp.path().join("Каталог");
    std::fs::create_dir(&child).unwrap();
    for file in ["a.txt", "b.txt"] {
        std::fs::write(child.join(file), "test").unwrap();
    }
    let initial = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            let initial = initial.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(initial, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| w.startup(win, cx));
        win.render_frame(cx);
        assert!(win.try_find("startup.mode.files").is_none());
        assert!(win.try_find("ssh.host").is_none());
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(w.read(cx).active_pane(cx).on_parent());
        win.press("ctrl-f1", cx);
        win.press("down", cx);
        win.press("down", cx);
        w.update(cx, |w, cx| {
            assert_eq!(w.active_pane(cx).folder().path, child);
            assert!(w.active_pane(cx).brief());
            assert_eq!(
                w.active_pane(cx).current().unwrap().path,
                child.join("b.txt")
            );
            w.save_layout(cx);
            w.files.get_mut(&w.active).unwrap().title = Some("later".into());
            w.save_layout(cx);
        });
    })
    .unwrap();
    let path = super::settings::config_file("workspace.json").unwrap();
    assert!(path.with_extension("json.bak").exists());
    std::fs::write(path, "{").unwrap();
    let opened = cx
        .update_window(window, |_, win, cx| {
            cx.new(|cx| Workspace::new(initial, win, cx))
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let p = opened.read(cx).active_pane(cx);
        assert_eq!(p.folder().path, child);
        assert!(p.brief());
        assert_eq!(p.current().unwrap().path, child.join("b.txt"));
    });
}

#[gpui_kit::test]
async fn rich_preview_switches_views_and_preserves_input(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let bytes = b"{\r\n  \"hello\": [1,2]\r\n}";
    let path = temp.path().join("tree.json");
    std::fs::write(&path, bytes).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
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
    for action in [
        "down",
        "f3",
        "viewer.document.both",
        "viewer.document.raw",
        "viewer.document.rich",
        "escape",
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if action.starts_with("viewer.document.") {
                assert!(win.find(action).visible());
                win.click(action, cx);
            } else {
                win.press(action, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update(|cx| assert!(w.read(cx).preview.is_none()));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        w.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| {
                p.set_navigation(itinavis_files_ui::Navigation::Columns, cx);
            });
        });
        win.press("ctrl-f2", cx);
        assert!(w.read(cx).active_pane(cx).navigation() == itinavis_files_ui::Navigation::Panels);
        assert!(!w.read(cx).active_pane(cx).brief());
        win.press("ctrl-q", cx);
        assert!(w.read(cx).preview.is_some());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("viewer.document.rich", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("fold", 0usize)).visible());
        win.click("tree-query", cx);
        win.input("no-such-field", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("fold", 0usize)).is_none());
        win.within("tree-query").click("clean", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("tree-query").value(), Some(""));
        assert!(win.find(("fold", 0usize)).visible());
        win.click("tree-query", cx);
        win.input("no-such-field", cx);
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(w.read(cx).preview.is_some());
        assert_eq!(win.find("tree-query").value(), Some(""));
        win.press("escape", cx);
        assert!(w.read(cx).preview.is_none());
        assert!(w.read(cx).focus.is_focused(win));
        win.press("ctrl-q", cx);
        assert!(w.read(cx).preview.is_some());
        w.update(cx, |w, cx| w.perform(super::menus::Item::Computer, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let workspace = w.read(cx);
        assert!(workspace.active_pane(cx).is_computer());
        assert!(workspace.preview.is_none());
        assert!(win.try_find(("local-command", workspace.active)).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn images_open_beside_the_list_with_f3_and_ctrl_q(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    // A one-pixel, top-down 24-bit BMP with one byte of row padding.
    let mut bmp = vec![0u8; 58];
    bmp[0..2].copy_from_slice(b"BM");
    bmp[2] = 58;
    bmp[10] = 54;
    bmp[14] = 40;
    bmp[18] = 1;
    bmp[22..26].copy_from_slice(&(-1i32).to_le_bytes());
    bmp[26] = 1;
    bmp[28] = 24;
    bmp[56] = 255;
    std::fs::write(temp.path().join("a.image-test"), bmp).unwrap();
    std::fs::write(temp.path().join("b.txt"), "second").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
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
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    press("down", cx);
    let initial = cx.update(|cx| workspace.read(cx).layout.panes());
    for trigger in ["ctrl-q", "f3"] {
        press(trigger, cx);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let w = workspace.read(cx);
            let preview = w.preview.as_ref().unwrap();
            assert!(w.layout.panes().contains(&w.group(preview.source)));
            assert_ne!(w.group(preview.source), preview.target);
            assert!(win.find("preview-scale").visible());
            win.click("preview-scale", cx);
            win.render_frame(cx);
            assert_eq!(
                win.find("preview-scale").label().unwrap(),
                itinavis::label("viewer.fit")
            );
        })
        .unwrap();
        press("down", cx);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("preview-scale").is_none());
        })
        .unwrap();
        press("up", cx);
        press("escape", cx);
        cx.update(|cx| {
            let w = workspace.read(cx);
            assert!(w.preview.is_none());
            assert_eq!(w.layout.panes(), initial);
            assert!(
                w.active_pane(cx)
                    .selected_file_path()
                    .unwrap()
                    .ends_with("a.image-test")
            );
        });
    }
    // Exercise a row split independently of the user's keyboard layout.
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            let source = w.active;
            w.split(super::SplitAxis::Rows, win, cx);
            w.activate(source, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let rows = cx.update(|cx| workspace.read(cx).layout.panes());
    press("ctrl-q", cx);
    cx.update(|cx| {
        let w = workspace.read(cx);
        let preview = w.preview.as_ref().unwrap();
        assert_eq!(w.layout.panes(), rows);
        let projected = &preview.projection.as_ref().unwrap().layout;
        assert!(projected.panes().contains(&preview.target));
        assert!(projected.panes().contains(&w.group(preview.source)));
    });
    press("escape", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).layout.panes(), rows));
}

#[gpui_kit::test]
async fn keyboard_navigation_updates_selection_and_toggles_preview(cx: &mut TestAppContext) {
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |window, cx| {
                cx.new(|cx| Workspace::new(folder, window, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();

    let pane = cx.update(|cx| workspace.read(cx).files[&0].pane.clone());
    let changes = Rc::new(Cell::new(0));
    let count = changes.clone();
    let _events = cx.update(|cx| {
        cx.subscribe(&pane, move |_, event, _| {
            if matches!(event, PaneEvent::Selection) {
                count.set(count.get() + 1);
            }
        })
    });
    let press = |key, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        })
        .unwrap()
    };
    cx.update(|cx| assert!(pane.read(cx).on_parent()));
    press("down", cx);
    assert_eq!(changes.get(), 1);
    cx.update(|cx| assert!(pane.read(cx).current().is_some()));
    press("up", cx);
    assert_eq!(changes.get(), 2);
    cx.update(|cx| assert!(workspace.read(cx).active_pane(cx).on_parent()));
    press("down", cx);
    assert_eq!(changes.get(), 3);
    press("ctrl-q", cx);
    cx.update(|cx| assert!(workspace.read(cx).preview.is_some()));
    press("escape", cx);
    cx.update(|cx| assert!(workspace.read(cx).preview.is_none()));
    press("f5", cx);
    cx.update(|cx| assert!(workspace.read(cx).destination(cx).is_none()));
    cx.update_window(window, |_, win, cx| {
        assert!(!win.has_active_dialog(cx));
        workspace.update(cx, |w, cx| w.perform(super::menus::Item::CopyTo, win, cx));
    })
    .unwrap();
    settle_dialog(cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("tx-path").visible());
    })
    .unwrap();
    press("escape", cx);
    settle_dialog(cx);
    press("ctrl-shift-t", cx);
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(workspace.read(cx).files.len(), 2));
    press("down", cx);
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(w.active_pane(cx).has_selection());
        assert!(w.destination(cx).is_none());
    });
    press("f6", cx);
    cx.update_window(window, |_, win, cx| assert!(!win.has_active_dialog(cx)))
        .unwrap();
    press("tab", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).active, 0));
    press("ctrl-shift-w", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).files.len(), 1));
}

#[gpui_kit::test]
async fn copy_to_neighbor_and_inspect_operations(cx: &mut TestAppContext) {
    cx.background_executor.allow_parking();
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("dest");
    std::fs::create_dir(&dest).unwrap();
    std::fs::write(temp.path().join("sample.txt"), b"file contents").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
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
    let press = |key: &'static str, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if matches!(key, "ok" | "tx-advanced" | "transfer.conflict.skip") {
                win.click(key, cx);
            } else {
                win.press(key, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        if matches!(key, "escape" | "ok" | "f5") {
            settle_dialog(cx);
        }
        if key == "ok" {
            // Transfers use dedicated threads outside the simulated GPUI executor.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while cx.update(|cx| workspace.read(cx).transfers.busy()) {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(5));
                cx.run_until_parked();
            }
        }
    };
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.files.len(), 1);
        assert!(w.active_pane(cx).on_parent());
    });
    press("down", cx);
    press("space", cx);
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).current().unwrap().size,
            Some(0)
        )
    });
    cx.update(|cx| {
        workspace.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| p.find("SAMPLE".into(), Some(10), cx));
            assert_eq!(
                w.active_pane(cx).selected_file_path(),
                Some(temp.path().join("sample.txt").as_path())
            );
        })
    });
    press("home", cx);
    press("down", cx);
    // Space measured and marked the destination. Remove the mark so F5
    // uses the cursor on sample.txt rather than the explicitly marked folder.
    cx.update(|cx| assert!(workspace.read(cx).active_pane(cx).has_selection()));
    press("space", cx);
    press("ctrl-shift-t", cx);
    cx.update(|cx| assert!(workspace.read(cx).active_pane(cx).on_parent()));
    press("down", cx);
    press("enter", cx);
    cx.update(|cx| {
        let pane = workspace.read(cx).active_pane(cx);
        assert_eq!(pane.folder().path, dest);
        assert!(pane.on_parent());
    });
    press("tab", cx);
    press("down", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).destination(cx).unwrap().path, dest));
    press("ctrl-q", cx);
    press("f5", cx);
    assert!(!dest.join("sample.txt").exists());
    press("escape", cx);
    press("escape", cx);
    press("f5", cx);
    assert!(!dest.join("sample.txt").exists());
    press("ok", cx);
    assert_eq!(
        std::fs::read(dest.join("sample.txt")).unwrap(),
        b"file contents"
    );
    press("ctrl-j", cx);
    cx.update(|cx| workspace.update(cx, |w, cx| assert!(w.operations_panel(cx).is_some())));
    press("escape", cx);
    cx.update(|cx| workspace.update(cx, |w, cx| assert!(w.operations_panel(cx).is_none())));
    std::fs::write(dest.join("sample.txt"), b"keep").unwrap();
    press("f5", cx);
    press("tx-advanced", cx);
    press("transfer.conflict.skip", cx);
    press("ok", cx);
    assert_eq!(std::fs::read(dest.join("sample.txt")).unwrap(), b"keep");
    press("home", cx);
    press("down", cx);
    let source_id = cx.update(|cx| workspace.read(cx).active);
    press("ctrl-shift-s", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("activity.current").visible());
        assert!(!workspace.read(cx).active_pane(cx).map_open());
        win.click("activity.current", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("space-map").visible());
        let w = workspace.read(cx);
        assert_ne!(w.active, source_id);
        assert_eq!(w.group(source_id), w.group(w.active));
        assert!(w.active_pane(cx).is_analysis());
        assert!(win.find(("tab", w.active)).visible());
        assert_eq!(
            w.files[&source_id].pane.read(cx).current().unwrap().size,
            Some(4)
        );
        win.click("job-close", cx);
    })
    .unwrap();
    settle_dialog(cx);
    cx.update(|cx| assert!(!workspace.read(cx).active_pane(cx).map_open()));
    press("ctrl-down", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("cd dest", cx);
    })
    .unwrap();
    press("enter", cx);
    cx.update(|cx| {
        let pane = workspace.read(cx).active_pane(cx);
        assert_eq!(pane.folder().path, dest);
        assert!(pane.on_parent());
    });
    press("alt-left", cx);
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).folder().path,
            temp.path()
        )
    });
    press("alt-right", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).active_pane(cx).folder().path, dest));
    press("backspace", cx);
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).current().unwrap().path,
            dest
        )
    });
    press("f7", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("documents", cx);
    })
    .unwrap();
    press("enter", cx);
    assert!(temp.path().join("documents").is_dir());
    press("ctrl-n", cx);
    press("escape", cx);
}

#[gpui_kit::test]
async fn quick_preview_uses_the_same_handler_for_remote_and_local(cx: &mut TestAppContext) {
    use itinavis_files::{Entry, FileSource, Kind};
    use itinavis_viewer::{PREVIEW_LIMIT, PreviewHandler, Viewer};
    use std::{
        io::{self, Read},
        path::Path,
        sync::Mutex,
    };

    struct Remote(Vec<u8>);
    impl FileSource for Remote {
        fn is_remote(&self) -> bool {
            true
        }
        fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
            Ok(vec![Entry::posix(
                folder.join("отчёт.demo"),
                Kind::File,
                Some(self.0.len() as u64),
            )])
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
            assert_eq!(path, Path::new("/remote/отчёт.demo"));
            Ok(Box::new(io::Cursor::new(self.0.clone())))
        }
    }

    #[derive(Default, Clone)]
    struct Probe(Arc<Mutex<Vec<Vec<u8>>>>);
    impl PreviewHandler for Probe {
        fn preview(&self, path: &Path, prefix: &[u8], truncated: bool) -> Option<(String, String)> {
            assert_eq!(path.file_name().unwrap(), "отчёт.demo");
            assert!(truncated);
            self.0.lock().unwrap().push(prefix.to_vec());
            Some(("Demo".into(), "preview".into()))
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let bytes = "Общий просмотр".repeat(2048).into_bytes();
    std::fs::write(temp.path().join("отчёт.demo"), &bytes).unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let remote = Location {
        source: Arc::new(Remote(bytes.clone())),
        path: "/remote".into(),
    };
    let probe = Probe::default();
    let mut viewer = Viewer::default();
    viewer.register(probe.clone());
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| {
                    let mut w = Workspace::new(local, win, cx);
                    w.viewer = Arc::new(viewer);
                    let id = w.split_leaf(0, super::SplitAxis::Columns);
                    w.add_files(id, remote, win, cx);
                    w
                })
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(
            workspace
                .read(cx)
                .files
                .values()
                .all(|slot| slot.pane.read(cx).on_parent())
        )
    });
    for key in [
        "down", "ctrl-q", "escape", "tab", "down", "ctrl-q", "escape",
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(w.preview.is_none());
        assert!(w.active_pane(cx).folder().source.is_remote());
        assert_eq!(w.destination(cx).unwrap().path, temp.path());
    });
    let calls = probe.0.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], bytes[..PREVIEW_LIMIT]);
    assert_eq!(calls[0], calls[1]);
}

#[gpui_kit::test]
async fn ctrl_b_keeps_distinct_paths_and_restores_the_original_folder(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let nested = root.join("sub");
    std::fs::create_dir(&nested).unwrap();
    for dir in [root, &nested] {
        std::fs::write(dir.join("same.txt"), b"text").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(root, nested.join("loop")).unwrap();
    let location = Location {
        source: Arc::new(LocalFiles),
        path: root.to_owned(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(location, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for branch in [true, false] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press("ctrl-b", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let pane = w.read(cx).files[&0].pane.clone();
            pane.update(cx, |p, cx| {
                assert_eq!(p.folder().path, root);
                assert_eq!(p.branch_view(), branch);
                p.mark_all(cx);
                let items = p.selected_items();
                assert_eq!(items.len(), 2);
                assert!(items.iter().any(|e| e.path == root.join("same.txt")));
                assert!(items.iter().any(|e| e.path
                    == if branch {
                        nested.join("same.txt")
                    } else {
                        nested.clone()
                    }));
                p.mark_all(cx);
            });
        })
        .unwrap();
    }
}
