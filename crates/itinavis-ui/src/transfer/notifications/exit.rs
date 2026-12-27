use super::*;
use crate::{Settings, remote::Live};
use gpui_kit::{VisualTestContext, component::ActiveTheme};

async fn sessions(
    cx: &mut TestAppContext,
    temp: &tempfile::TempDir,
) -> [(AnyWindowHandle, Entity<Workspace>); 2] {
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let first = workspace(cx, &folder).await;
    let second = cx
        .update(|cx| Workspace::workspace_window(folder.clone(), cx))
        .await
        .unwrap();
    cx.run_until_parked();
    for (owner, name) in [(&first.1, "alpha"), (&second.1, "beta")] {
        cx.update(|cx| {
            owner.update(cx, |w, _| {
                w.settings.restore_layout = false;
                w.files.get_mut(&w.active).unwrap().session =
                    Some(Live::for_test(name, folder.clone()));
            });
        });
    }
    [first, second]
}

#[gpui_kit::test]
async fn exit_quit_is_one_decision_for_all_windows_even_when_window_prompts_are_off(
    cx: &mut TestAppContext,
) {
    cx.set_platform_info(gpui_kit::PlatformInfo {
        os: gpui_kit::OperatingSystem::Mac,
        target: gpui_kit::PlatformTarget::Native,
    });
    let temp = tempfile::tempdir().unwrap();
    let [(first, w), (second, other)] = sessions(cx, &temp).await;
    cx.update(|cx| {
        w.update(cx, |w, cx| {
            w.settings.confirm_close_window = false;
            w.save_settings(cx);
        });
    });
    for action in ["exit-cancel", "exit-confirm"] {
        cx.update_window(second, |_, win, cx| {
            win.activate_window();
            win.render_frame(cx);
            win.press("cmd-q", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(first, |_, win, cx| assert!(!win.has_active_dialog(cx)))
            .unwrap();
        cx.update_window(second, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            win.click("dont-ask-again", cx);
            win.render_frame(cx);
            win.click(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
        let cancelled = action == "exit-cancel";
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), if cancelled { 2 } else { 0 });
            assert_eq!(other.read(cx).settings.confirm_quit, cancelled);
        });
        let saved = Settings::read();
        assert!(saved.confirm_close_tab && !saved.confirm_close_window);
        assert_eq!(saved.confirm_quit, cancelled);
    }
}

#[gpui_kit::test]
async fn exit_activates_only_target_and_restores_focus_then_remembers_the_right_scope(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let [(remaining, other), (target, w)] = sessions(cx, &temp).await;
    cx.update_window(remaining, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    cx.update_window(target, |_, win, cx| {
        win.render_frame(cx);
        win.focus(&w.read(cx).focus.clone(), cx);
        assert_eq!(cx.active_window(), Some(remaining));
    })
    .unwrap();
    assert!(!VisualTestContext::from_window(target, cx).simulate_close());
    cx.update_window(target, |_, win, cx| {
        assert!(!w.read(cx).focus.is_focused(win));
        assert_eq!(cx.active_window(), Some(target));
        win.render_frame(cx);
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(target, |_, win, cx| {
        assert!(!win.has_active_dialog(cx));
        assert!(w.read(cx).focus.is_focused(win));
        assert!(w.read(cx).settings.confirm_close_window);
    })
    .unwrap();
    VisualTestContext::from_window(target, cx).deactivate_window();
    assert!(!VisualTestContext::from_window(target, cx).simulate_close());
    cx.update_window(target, |_, win, cx| {
        assert_eq!(cx.active_window(), Some(target));
        win.render_frame(cx);
        win.click("dont-ask-again", cx);
        win.render_frame(cx);
        win.click("exit-confirm", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let saved = Settings::read();
    assert!(!saved.confirm_close_window && saved.confirm_quit && saved.confirm_close_tab);
    cx.update_window(remaining, |_, win, cx| {
        assert_eq!(cx.windows(), [remaining]);
        assert!(!other.read(cx).settings.confirm_close_window);
        other.update(cx, |w, cx| assert!(!w.request_exit(win, cx)));
        win.render_frame(cx);
        win.click("dont-ask-again", cx);
        win.render_frame(cx);
        win.click("exit-confirm", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let saved = Settings::read();
    assert!(!saved.confirm_close_window && !saved.confirm_quit && saved.confirm_close_tab);
    cx.update(|cx| assert!(cx.windows().is_empty()));
}

#[gpui_kit::test]
async fn exit_settings_apply_to_open_windows_and_reset_to_enabled(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    let temp = tempfile::tempdir().unwrap();
    let [(first, w), (second, other)] = sessions(cx, &temp).await;
    cx.simulate_window_resize(first, size(px(1400.), px(1100.)));
    cx.run_until_parked();
    cx.update_window(first, |_, win, cx| {
        win.activate_window();
        win.render_frame(cx);
        win.press("ctrl-,", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(first, |_, win, cx| {
        for id in [
            "settings.sections.tabs",
            "settings.tabs.confirm_close_tab",
            "settings.tabs.confirm_close_window",
            "settings.tabs.confirm_quit",
            "settings.tabs.confirm_saved_broadcast",
            "apply",
        ] {
            win.render_frame(cx);
            win.click(id, cx);
        }
        let saved = Settings::read();
        let live = &other.read(cx).settings;
        assert!(!saved.confirm_close_tab && !saved.confirm_close_window && !saved.confirm_quit);
        assert!(!live.confirm_close_tab && !live.confirm_close_window && !live.confirm_quit);
        assert!(!live.confirm_saved_broadcast && !saved.confirm_saved_broadcast);
        for id in ["reset-section", "apply"] {
            win.render_frame(cx);
            win.click(id, cx);
        }
        let saved = Settings::read();
        assert!(saved.confirm_close_tab && saved.confirm_close_window && saved.confirm_quit);
        assert!(saved.confirm_saved_broadcast);
        for id in [
            "settings.tabs.confirm_close_window",
            "settings.tabs.confirm_quit",
            "ok",
        ] {
            win.render_frame(cx);
            win.click(id, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    for (window, owner) in [(first, w), (second, other)] {
        cx.update_window(window, |_, win, cx| {
            owner.update(cx, |w, cx| assert!(w.request_exit(win, cx)));
            assert!(!win.has_active_dialog(cx));
            win.remove_window();
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn exit_tab_choice_does_not_weaken_batch_or_pinned_protection(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, owner) = workspace(cx, &folder).await;
    let id = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                w.create_tab(w.active, Some(folder.clone()), win, cx);
                w.files.get_mut(&w.active).unwrap().session =
                    Some(Live::for_test("demo", folder.clone()));
                w.active
            })
        })
        .unwrap();
    cx.run_until_parked();
    for action in ["cancel", "ok"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(("tab-close", id), cx);
            assert!(win.has_active_dialog(cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let choice = win.find("dont-ask-again");
            let row = choice.bounds().scale(win.scale_factor());
            assert_eq!(choice.focused(), Some(true));
            assert!(!win.painted_quads().iter().any(|q| {
                q.bounds == row && q.background.as_solid() == Some(cx.theme().accent)
            }));
            win.press("tab", cx);
            assert_eq!(win.find("cancel").focused(), Some(true));
            win.press("shift-tab", cx);
            assert_eq!(win.find("dont-ask-again").focused(), Some(true));
            assert!(win.painted_quads().iter().any(|q| {
                q.bounds == row && q.border_color == cx.theme().ring && q.border_widths.top.0 > 0.
            }));
            win.press("space", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            assert!(!win.has_active_dialog(cx));
            assert_eq!(owner.read(cx).files.contains_key(&id), action == "cancel");
        })
        .unwrap();
        let saved = Settings::read();
        assert_eq!(saved.confirm_close_tab, action == "cancel");
        assert!(saved.confirm_quit && saved.confirm_close_window);
    }
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            assert!(!w.files.contains_key(&id));
            let id = w.active;
            let tab = w.files.get_mut(&id).unwrap();
            tab.session = Some(Live::for_test("last", folder.clone()));
            tab.pinned = true;
            w.close_tab(id, win, cx);
            assert!(w.files.contains_key(&id));
            w.files.get_mut(&id).unwrap().pinned = false;
            w.create_tab(id, Some(folder.clone()), win, cx);
            w.close_active(win, cx);
        });
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert!(win.try_find("dont-ask-again").is_none());
        win.click("cancel", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            w.close_tab(w.active, win, cx);
            let last = w.active;
            w.close_tab(last, win, cx);
            assert!(!w.files.contains_key(&last));
            assert!(!win.has_active_dialog(cx));
        });
    })
    .unwrap();
}
