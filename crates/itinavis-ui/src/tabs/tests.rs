use super::{Arc, LocalFiles, Location, Placement, Workspace, bind_keys};
use gpui_kit::{
    App, AppContext, TestAppContext, Window, component::WindowExt, px, test::TestWindowExt,
};

#[gpui_kit::test]
async fn remote_file_names_stay_distinct_when_tabs_move_close_and_reopen(cx: &mut TestAppContext) {
    use crate::remote::Live;
    let temp = tempfile::tempdir().unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(local, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            let name = "разработка отдела интеграций / Europe";
            w.settings.show_tabs = true;
            w.settings.tab_bar.hide_single = false;
            let mut tabs = Vec::new();
            for dir in ["/var/log", "/home/user/log", "/srv/log"] {
                let folder = crate::remote::channels::terminal_location().at(dir.into());
                w.create_tab(0, Some(folder.clone()), win, cx);
                let id = w.active;
                w.files.get_mut(&id).unwrap().session = Some(Live::for_test(name, folder));
                w.number_connection_tab(id);
                tabs.push(id);
            }
            let third = tabs[2];
            let expected = format!("{name} 03 · /srv/log");
            assert_eq!(w.display_name(third, cx), expected);
            assert_eq!(w.tab_tooltip(tabs[0], cx).matches("/var/log").count(), 1);
            assert_eq!(w.display_name(tabs[0], cx), format!("{name} · /var/log"));
            assert!(w.tab_tooltip(tabs[1], cx).ends_with("/home/user/log"));
            w.move_tab(third, 0, None, Placement::Right, win, cx);
            w.remove_tab(0, tabs[1], win, cx);
            assert_eq!(w.display_name(third, cx), expected);
            w.create_tab(tabs[0], None, win, cx);
            assert_eq!(
                w.display_name(w.active, cx),
                format!("{name} 02 · /var/log")
            );
            let slot = w.files.get_mut(&third).unwrap();
            slot.title = Some("архив".into());
            slot.connection_number = 1;
            assert_eq!(w.display_name(third, cx), "архив · /srv/log");
            assert_eq!(w.tab_tooltip(third, cx), format!("архив\n{name}\n/srv/log"));
            assert!(!w.display_name(0, cx).contains(name));
        })
    })
    .unwrap();
    cx.simulate_window_resize(window, gpui_kit::size(px(960.), px(640.)));
    for mode in [
        crate::settings::TabWidth::Fixed,
        crate::settings::TabWidth::Equal,
    ] {
        cx.update(|cx| {
            w.update(cx, |w, cx| {
                w.settings.tab_bar.width = mode;
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let id = w.read(cx).active;
            let tab = win.find(("tab", id));
            let badge = win.find(("tab-number", id));
            assert_eq!(badge.label(), Some("02"));
            assert!(badge.visible() && badge.bounds().size.width >= px(14.));
            assert!(tab.bounds().left() <= badge.bounds().left());
            assert!(badge.bounds().right() <= tab.bounds().right());
            let path = win.find(("tab-path", id)).bounds();
            assert!(path.left() >= badge.bounds().right());
            assert!(path.size.width > px(0.) && path.right() <= tab.bounds().right());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn long_restored_paths_share_space_with_the_connection_and_keep_the_alias(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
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
    cx.run_until_parked();
    let path = format!("/srv/{}/логи", "путь с пробелами/".repeat(24));
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.settings.show_tabs = true;
            w.settings.tab_bar.hide_single = false;
            let slot = w.files.get_mut(&0).unwrap();
            slot.title = Some("develop".into());
            slot.resume = Some(super::Resume::Server {
                profile: Some(1),
                terminal: false,
                files: true,
                folder: Some(path.clone().into()),
                plugin: Some("sftp".into()),
                caption: Some(crate::remote::ProfileLabel {
                    name: "Сервис".into(),
                    storage: None,
                    storage_plugin: None,
                }),
            });
            assert_eq!(w.display_name(0, cx), format!("develop · {path}"));
            assert_eq!(w.tab_tooltip(0, cx), format!("develop\nСервис\n{path}"));
            cx.notify();
        });
        for width in [
            crate::settings::TabWidth::Fixed,
            crate::settings::TabWidth::Title,
            crate::settings::TabWidth::Equal,
        ] {
            w.update(cx, |w, cx| {
                w.settings.tab_bar.width = width;
                cx.notify();
            });
            win.render_frame(cx);
            let profile = win.find(("tab-profile", 0usize)).bounds();
            let tail = win.find(("tab-path", 0usize)).bounds();
            assert!(
                profile.size.width > px(28.) && profile.right() < tail.left(),
                "{profile:?} {tail:?}"
            );
            assert!(
                tail.size.width > px(20.)
                    && tail.right() <= win.find(("tab", 0usize)).bounds().right()
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn close_and_switch_use_the_live_session_even_for_the_same_saved_profile(
    cx: &mut TestAppContext,
) {
    use crate::remote::Live;
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = folder.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let (first, duplicate, other) = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                let second_source = Location {
                    source: Arc::new(LocalFiles),
                    path: folder.path.clone(),
                };
                w.create_tab(0, Some(folder.clone()), win, cx);
                let first = w.active;
                let slot = w.files.get_mut(&first).unwrap();
                slot.session = Some(Live::for_test("same.test", folder.clone()));
                slot.title = Some("primary".into());
                w.create_tab(first, None, win, cx);
                let duplicate = w.active;
                w.files.get_mut(&duplicate).unwrap().title = Some("linked".into());
                w.create_tab(duplicate, Some(second_source.clone()), win, cx);
                let other = w.active;
                let slot = w.files.get_mut(&other).unwrap();
                slot.session = Some(Live::for_test("same.test", second_source.clone()));
                slot.title = Some("unrelated".into());
                w.transfers.add_test_operation(&folder.source, "upload.zip");
                w.transfers
                    .add_test_operation(&second_source.source, "another.zip");
                let primary = format!("SFTP · {}", w.display_name(first, cx));
                let linked = format!("SFTP · {}", w.display_name(duplicate, cx));
                assert_eq!(w.closing_details(&[first], cx), primary);
                assert_eq!(
                    w.closing_details(&[duplicate, first], cx),
                    format!("{linked}\n{primary}")
                );
                w.connect_dialog(win, cx);
                (first, duplicate, other)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-filter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("up", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("server-live", other)).visible());
        win.click(("server-live", first), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            assert_eq!(w.active, first);
            w.close_tab(duplicate, win, cx);
            assert!(!w.files.contains_key(&duplicate));
            w.close_tab(first, win, cx);
            assert!(w.files.contains_key(&first));
        })
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(!w.read(cx).files.contains_key(&first));
        assert!(w.read(cx).files.contains_key(&other));
        assert_eq!(w.read(cx).transfers.active_for(&folder.source).len(), 1);
    });
}

#[gpui_kit::test]
async fn equal_tabs_share_width_and_keep_separate_edges(cx: &mut TestAppContext) {
    use crate::settings::{Appearance, TabWidth};
    use gpui_kit::{component::ActiveTheme, point, size};
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            assert!(w.settings.tab_bar.width == TabWidth::Equal);
            w.settings.show_tabs = true;
            w.create_tab(0, None, win, cx);
            w.create_tab(w.active, None, win, cx);
            let last = *w.groups[&0].tabs.last().unwrap();
            w.select_tab(last, win, cx);
        });
    })
    .unwrap();
    for (mode, width) in [(Appearance::Dark, 1520.), (Appearance::Light, 1100.)] {
        cx.simulate_window_resize(window, size(px(width), px(630.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            mode.apply(win, cx);
            win.simulate_mouse_move(point(px(1.), px(1.)), cx);
            win.render_frame(cx);
            let strip = win.find(("strip", 0usize)).bounds();
            let add = win.find(("tab-add", 0usize)).bounds();
            let tabs = &w.read(cx).groups[&0].tabs;
            assert_eq!(tabs.len(), 3);
            let quads = win.painted_quads();
            let mut last = win.find(("grip", 0usize)).bounds().right();
            let mut widths = Vec::new();
            for &id in tabs {
                let tab = win.find(("tab", id)).bounds();
                let bounds = tab.scale(win.scale_factor());
                let fill = if w.read(cx).active == id {
                    cx.theme().background
                } else {
                    cx.theme().tab.opacity(0.87)
                };
                // Rounded controls paint the fill and the outline separately.
                let mut layers = quads.iter().filter(|q| {
                    q.bounds.contains(&bounds.center())
                        && (q.bounds.size.width.as_f32() - bounds.size.width.as_f32()).abs() <= 1.
                });
                assert!(
                    layers
                        .clone()
                        .any(|q| q.background.as_solid() == Some(fill))
                );
                let active = win.find(("tab", w.read(cx).active)).bounds();
                if w.read(cx).active != id {
                    assert!(active.top() < tab.top());
                }
                assert_eq!(tab.bottom(), strip.bottom());
                assert_eq!(tab.bottom(), win.find(("body", 0usize)).bounds().top());
                assert!(
                    layers.any(|q| q.border_color == cx.theme().border.opacity(0.7)
                        && q.border_widths.bottom.as_f32() == 0.
                        && q.corner_radii.top_left.as_f32() >= 9. * win.scale_factor()
                        && q.corner_radii.bottom_left.as_f32() == 0.
                        && q.border_widths.left.as_f32() > 0.
                        && q.border_widths.right.as_f32() > 0.)
                );
                assert!(tab.left() > last && tab.left() - last <= px(6.));
                widths.push(tab.size.width);
                last = tab.right();
            }
            assert!(widths.iter().all(|w| (*w - widths[0]).abs() <= px(1.)));
            assert!((add.left() - last).abs() <= px(6.));
            assert!(add.right() <= strip.right());
            assert!(win.try_find(("tab-list", 0usize)).is_none());
            let first = tabs[0];
            let second = tabs[1];
            let selected = w.read(cx).active;
            win.hover(("tab", first), cx);
            win.render_frame(cx);
            let hovered = win.find(("tab", first)).bounds();
            assert!(hovered.top() < win.find(("tab", second)).bounds().top());
            assert!(hovered.top() > win.find(("tab", selected)).bounds().top());
            assert_eq!(hovered.bottom(), strip.bottom());
            assert_eq!(w.read(cx).active, selected);
            for (id, edge, fill) in [
                (first, cx.theme().border, cx.theme().background),
                (
                    second,
                    cx.theme().border.opacity(0.70),
                    cx.theme().tab.opacity(0.87),
                ),
            ] {
                let center = win
                    .find(("tab", id))
                    .bounds()
                    .scale(win.scale_factor())
                    .center();
                let quads = win.painted_quads();
                assert!(
                    quads.iter().any(
                        |q| q.bounds.contains(&center) && q.background.as_solid() == Some(fill)
                    )
                );
                assert!(quads.iter().any(|q| q.bounds.contains(&center)
                    && q.border_color == edge
                    && q.border_widths.top.as_f32() > 0.));
            }
        })
        .unwrap();
    }
    for mode in [TabWidth::Fixed, TabWidth::Title] {
        cx.update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                w.settings.tab_bar.width = mode;
                w.settings.save().unwrap();
                cx.notify();
            });
            assert!(crate::settings::Settings::read().tab_bar.width == mode);
            win.render_frame(cx);
            let tab = win.find(("tab", 0usize)).bounds();
            let badge = win.find(("tab-status", 0usize)).bounds();
            assert!(badge.left() > tab.left() && badge.right() + px(30.) < tab.right());
            if mode == TabWidth::Fixed {
                assert!((tab.size.width - win.rem_size() * 12.5).abs() <= px(1.));
            } else {
                assert!(tab.size.width <= win.rem_size() * 16.);
            }
            assert!(
                win.find(("tab-add", 0usize)).bounds().right()
                    < win.viewport_size().width - px(120.)
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn dock_feedback_moves_but_release_uses_the_live_zone(cx: &mut TestAppContext) {
    use gpui_kit::{
        MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
        component::ActiveTheme, point,
    };
    use std::time::Duration;

    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(false);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        crate::settings::Appearance::Dark.apply(win, cx);
        workspace.update(cx, |w, cx| {
            w.create_tab(0, None, win, cx);
            w.files.get_mut(&0).unwrap().title =
                Some("Разработка отдела интеграции и конфигурации / Europe - редактор".into());
        });
    })
    .unwrap();
    cx.run_until_parked();
    let (tab, left, right, bottom, top, center, pane) = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let body = win.find(("body", 0usize)).bounds();
            (
                win.find(("tab", 0usize)).bounds().center(),
                point(body.left() + body.size.width * 0.1, body.center().y),
                point(body.right() - body.size.width * 0.1, body.center().y),
                point(body.center().x, body.bottom() - body.size.height * 0.1),
                point(body.center().x, body.top() + body.size.height * 0.1),
                body.center(),
                win.find(("pane", 0usize))
                    .bounds()
                    .scale(win.scale_factor()),
            )
        })
        .unwrap();
    let button = MouseButton::Left;
    let pressed = |cx: &mut TestAppContext, position| {
        cx.update_window(window, |_, win, cx| {
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: Some(button),
                    ..Default::default()
                }),
                cx,
            );
            win.render_frame(cx);
        })
        .unwrap();
    };
    let preview = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.painted_quads()
                .into_iter()
                .find(|q| {
                    q.border_color == cx.theme().link
                        && q.border_widths.top.as_f32() >= 1.9 * win.scale_factor()
                })
                .map(|q| q.bounds)
        })
        .unwrap()
    };
    cx.update_window(window, |_, win, cx| {
        win.simulate_mouse_move(tab, cx);
        win.render_frame(cx);
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: tab,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.render_frame(cx);
    })
    .unwrap();
    pressed(cx, left);
    let start = preview(cx).expect("left drop preview");
    cx.update_window(window, |_, win, cx| {
        assert!(cx.theme().is_dark());
        let badge = win.find(("floating-tab", 0usize)).bounds();
        assert_eq!(badge, win.find("tab-drag-title").bounds());
        assert!(badge.size.width >= win.find(("tab", 0usize)).bounds().size.width - px(1.));
        assert!(badge.right() < win.viewport_size().width);
        let painted = badge.scale(win.scale_factor());
        assert!(win.painted_quads().iter().any(|q| {
            (q.bounds.left().as_f32() - painted.left().as_f32()).abs() <= 1.
                && (q.bounds.top().as_f32() - painted.top().as_f32()).abs() <= 1.
                && q.bounds.size.width.as_f32() >= painted.size.width.as_f32() - 1.
                && q.border_widths.top.as_f32() > 0.
                && q.border_widths.bottom.as_f32() > 0.
        }));
    })
    .unwrap();
    assert_eq!(start.left(), pane.left());
    assert_eq!(start.right(), pane.center().x);
    assert_eq!(start.size.height, pane.size.height);
    pressed(cx, right);
    cx.background_executor
        .advance_clock(Duration::from_millis(32));
    let moving = preview(cx).unwrap();
    assert!(start.left() < moving.left());
    cx.update(|cx| cx.set_reduce_motion(true));
    let end = preview(cx).unwrap();
    assert!(moving.left() < end.left());
    assert_eq!(end.left(), pane.center().x);
    assert_eq!(end.right(), pane.right());
    pressed(cx, bottom);
    let snapped = preview(cx).unwrap();
    assert_eq!(snapped.top(), pane.center().y);
    assert_eq!(snapped.bottom(), pane.bottom());
    assert_eq!(snapped.size.width, pane.size.width);
    pressed(cx, top);
    let above = preview(cx).unwrap();
    assert_eq!(above.top(), pane.top());
    assert_eq!(above.bottom(), pane.center().y);
    assert_eq!(above.size.width, pane.size.width);
    pressed(cx, center);
    assert_eq!(preview(cx), Some(pane));
    cx.update(|cx| cx.set_reduce_motion(false));
    pressed(cx, left);
    cx.update_window(window, |_, win, cx| {
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.layout.panes(), [w.group(0), 0]);
        assert!(!cx.has_active_drag());
    });
    assert!(preview(cx).is_none());

    // Drop back into the original strip, this time after the last tab.
    // Only the moving tab shows the insertion point across the midpoint.
    let (other, target, scale) = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let other = workspace.read(cx).groups[&0].active;
            let target = win.find(("tab", other)).bounds();
            let source = win.find(("tab", 0usize)).bounds().center();
            win.simulate_mouse_move(source, cx);
            win.render_frame(cx);
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position: source,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.render_frame(cx);
            (other, target, win.scale_factor())
        })
        .unwrap();
    let gap = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.painted_quads().iter().any(|q| {
                q.background.as_solid() == Some(cx.theme().link)
                    && q.bounds.size.width.as_f32() == 2. * scale
                    && q.bounds.size.height
                        == win.find(("grip", 0usize)).bounds().scale(scale).size.height
            }));
            win.find(("tab-gap", 0usize)).bounds().center().x
        })
        .unwrap()
    };
    pressed(cx, point(target.left() + px(5.), target.center().y));
    assert!(gap(cx) < target.center().x);
    let after = point(target.right() - px(5.), target.center().y);
    pressed(cx, after);
    assert!(gap(cx) > target.center().x);
    cx.update_window(window, |_, win, cx| {
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: after,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.groups[&0].tabs, [other, 0]);
        assert!(!cx.has_active_drag());
    });
}

#[gpui_kit::test]
async fn mouse_navigation_uses_the_tab_under_the_pointer(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, MouseDownEvent, MouseUpEvent, NavigationDirection, PlatformInput};
    let temp = tempfile::tempdir().unwrap();
    let child = temp.path().join("child");
    std::fs::create_dir(&child).unwrap();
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
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            w.split(crate::SplitAxis::Columns, win, cx);
            w.files[&0]
                .pane
                .update(cx, |p, cx| p.go_to(child.clone(), cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_ne!(w.active, 0);
        assert_eq!(w.files[&0].pane.read(cx).folder().path, child);
    });
    for (direction, expected) in [
        (NavigationDirection::Back, temp.path()),
        (NavigationDirection::Forward, child.as_path()),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let position = win.find(("body", 0usize)).bounds().center();
            let button = MouseButton::Navigate(direction);
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let w = workspace.read(cx);
            assert_eq!(w.active, 0);
            assert_eq!(w.active_pane(cx).folder().path, expected);
            assert_eq!(w.files[&1].pane.read(cx).folder().path, temp.path());
        });
    }
}

#[gpui_kit::test]
async fn tab_buttons_and_keys_keep_the_cursor_and_drag_live_panes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("child")).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, w) = cx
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
    let act = |cx: &mut TestAppContext, action: fn(&mut Window, &mut App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    act(cx, |win, cx| win.press("down", cx));
    act(cx, |win, cx| win.click(("tab-add", 0usize), cx));
    act(cx, |win, cx| {
        assert!(!win.has_active_dialog(cx));
        let trigger = win.find(("tab-add", 0usize)).bounds();
        let menu = win.find("popup-menu").bounds();
        // An equal-width tab puts + at the right edge. The popup must stay
        // under its trigger and slide left only to fit the window margin.
        let expected = trigger
            .left()
            .min(win.viewport_size().width - menu.size.width - px(8.));
        assert!(
            (menu.left() - expected).abs() <= px(1.),
            "{menu:?} {trigger:?}"
        );
        assert!(menu.left() <= trigger.center().x && menu.right() >= trigger.center().x);
        assert!(
            (menu.top() - trigger.bottom()).abs() <= px(6.),
            "{menu:?} {trigger:?}"
        );
        assert!(menu.size.width < win.rem_size() * 19.);
        // The extra row separates address entry from the complete connection form.
        assert!(menu.size.height < win.rem_size() * 12.);
        let quick = win.find(("ssh.sidebar.quick_connect", 0usize));
        let connect = win.find(("ssh.quick.connect", 0usize));
        assert!(quick.visible() && connect.visible());
        assert!(quick.bounds().bottom() <= connect.bounds().top());
        assert!(win.find(("ssh.sidebar.servers", 0usize)).visible());
        assert!(win.find(("tabs.new_tab.files", 0usize)).visible());
        assert!(win.find(("tabs.new_tab.shell", 0usize)).visible());
        assert!(win.try_find(("tabs.new_tab.sftp", 0usize)).is_none());
        win.press("escape", cx);
    });
    cx.update_window(window, |_, win, cx| {
        assert_eq!(w.read(cx).files.len(), 1);
        assert!(w.read(cx).focus.is_focused(win));
    })
    .unwrap();
    act(cx, |win, cx| {
        assert!(win.try_find("popup-menu").is_none());
        win.click(("tab-add", 0usize), cx);
    });
    act(cx, |win, cx| {
        assert!(win.find("popup-menu").visible());
        win.click(("tab-add", 0usize), cx);
    });
    act(cx, |win, cx| {
        assert!(win.try_find("popup-menu").is_none());
        win.click(("tab-add", 0usize), cx);
    });
    act(cx, |win, cx| win.click(("tabs.new_tab.files", 0usize), cx));
    let second = cx.update(|cx| {
        let state = w.read(cx);
        assert!(state.tab_popup.is_none());
        assert_eq!(state.groups.len(), 1);
        assert!(state.active_pane(cx).on_parent());
        assert_eq!(state.groups[&0].tabs.len(), 2);
        state.active
    });
    act(cx, |win, cx| win.press("ctrl-tab", cx));
    cx.update(|cx| {
        assert_eq!(w.read(cx).active, 0);
        assert!(!w.read(cx).active_pane(cx).on_parent());
    });
    act(cx, |win, cx| win.press("ctrl-shift-tab", cx));
    cx.update(|cx| assert_eq!(w.read(cx).active, second));
    // A keyboard tab change also closes the popup of the previous tab.
    fn tab_keys(cx: &App) -> [&'static str; 2] {
        if cx.platform_info().is_mac() {
            ["cmd-1", "cmd-2"]
        } else {
            ["alt-1", "alt-2"]
        }
    }
    act(cx, |win, cx| win.click(("tab-add", 0usize), cx));
    act(cx, |win, cx| win.press(tab_keys(cx)[0], cx));
    cx.update(|cx| {
        assert_eq!(w.read(cx).active, 0);
        assert!(w.read(cx).tab_popup.is_none());
    });
    act(cx, |win, cx| win.press(tab_keys(cx)[1], cx));
    act(cx, |win, cx| win.press("ctrl-w", cx));
    cx.update(|cx| assert!(!w.read(cx).files.contains_key(&second)));
    act(cx, |win, cx| win.press("ctrl-alt-t", cx));
    let reopened = cx.update(|cx| {
        let s = w.read(cx);
        assert_eq!(s.groups[&0].tabs.len(), 2);
        assert_eq!(s.active_pane(cx).folder().path, dir.path());
        s.active
    });
    act(cx, |win, cx| win.press("ctrl-shift-t", cx));
    let other = cx.update(|cx| w.read(cx).active);
    act(cx, |win, cx| {
        assert_eq!(win.find_all("drive-selector").len(), 2);
        win.press("alt-f1", cx);
    });
    cx.update(|cx| assert_eq!(w.read(cx).active, reopened));
    act(cx, |win, cx| win.press("escape", cx));
    act(cx, |win, cx| win.press("alt-f2", cx));
    cx.update(|cx| assert_eq!(w.read(cx).active, other));
    act(cx, |win, cx| win.press("escape", cx));
    let drag = |cx: &mut TestAppContext, from: (&'static str, usize), to: (&'static str, usize)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.drag_to(from, to, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    drag(cx, ("grip", 0), ("body", other));
    cx.update(|cx| assert_eq!(w.read(cx).layout.panes()[..2], [other, 0]));
    drag(cx, ("tab", reopened), ("tab", other));
    cx.update(|cx| {
        let state = w.read(cx);
        assert_eq!(state.groups[&other].tabs, [reopened, other]);
        assert_eq!(state.active, reopened);
        assert_eq!(state.groups[&0].active, 0);
    });
    act(cx, |win, cx| win.press("ctrl-u", cx));
    cx.update(|cx| assert_eq!(w.read(cx).layout.panes()[..2], [0, other]));
    act(cx, |win, cx| win.press("alt-f2", cx));
    cx.update(|cx| assert_eq!(w.read(cx).active, reopened));
    act(cx, |win, cx| win.press("escape", cx));
    act(cx, |win, cx| win.press("alt-f1", cx));
    cx.update(|cx| assert_eq!(w.read(cx).active, 0));
    act(cx, |win, cx| win.press("escape", cx));
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.create_tab(other, None, win, cx);
            let last = w.active;
            w.move_tab(reopened, other, Some(last), Placement::Center, win, cx);
            assert_eq!(w.groups[&other].tabs, [other, reopened, last]);
            w.move_tab(0, other, None, Placement::Center, win, cx);
            assert_eq!(w.layout.panes(), [other]);
            assert_eq!(w.active, 0);
            assert_eq!(w.group(0), other);
            w.settings.legacy_pane_keys = true;
        })
    })
    .unwrap();
    act(cx, |win, cx| win.press("ctrl-t", cx));
    cx.update(|cx| assert_eq!(w.read(cx).groups.len(), 2));
    act(cx, |win, cx| win.press("ctrl-w", cx));
    cx.update(|cx| assert_eq!(w.read(cx).groups.len(), 1));
    cx.simulate_window_resize(
        window,
        gpui_kit::size(gpui_kit::px(760.), gpui_kit::px(480.)),
    );
    cx.update(|cx| {
        w.update(cx, |w, cx| {
            w.settings.tab_bar.bottom = true;
            w.settings.show_tabs = false;
            cx.notify();
        })
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("rows").is_none());
        win.click(("tab-add", other), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let menu = win.find("popup-menu").bounds();
        let trigger = win.find(("tab-add", other)).bounds();
        assert!(menu.bottom() <= trigger.top(), "{menu:?} {trigger:?}");
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| w.perform(crate::menus::Item::Rows, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    act(cx, |win, cx| win.press("down", cx));
    act(cx, |win, cx| win.press("enter", cx));
    cx.update(|cx| {
        assert!(matches!(
            w.read(cx).layout,
            crate::Layout::Split {
                axis: crate::SplitAxis::Rows,
                ..
            }
        ))
    });
    act(cx, |win, _| {
        let rows = win.find_all("parent-row");
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert!(row.visible());
        }
    });
}

#[gpui_kit::test]
async fn restore_local_tabs_after_docking_and_protect_pinned_paths(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("child");
    std::fs::create_dir(&child).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let source = folder.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(source, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.settings.configured = true;
            w.settings.save().unwrap();
            w.create_tab(0, Some(folder.at(child.clone())), win, cx);
            let id = w.active;
            w.move_tab(id, 0, None, Placement::Above, win, cx);
            let group = w.group(id);
            assert_eq!(w.layout.first(), group);
            w.create_tab(id, None, win, cx);
            let active = w.active;
            let slot = w.files.get_mut(&active).unwrap();
            slot.pinned = true;
            slot.title = Some("keep".into());
            slot.pane.update(cx, |p, cx| {
                p.set_path_locked(true, cx);
                p.set_filter_with_mode(
                    r"\.log$",
                    itinavis_files_ui::FilterMode {
                        case: true,
                        partial: false,
                        regex: true,
                    },
                    cx,
                );
                let mut columns = p.columns().clone();
                columns.local.brief = true;
                columns.local.brief_width = 240;
                p.set_columns(columns, cx);
            });
            w.close_tab(active, win, cx);
            assert_eq!(w.active, active);
            w.ratios.insert(0, 0.42);
            w.save_layout(cx);
            assert!(w.settings_error.is_none());
        })
    })
    .unwrap();
    let reopened = cx
        .update_window(window, |_, win, cx| {
            cx.new(|cx| Workspace::new(folder, win, cx))
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let state = reopened.read(cx);
        assert_eq!(state.layout, w.read(cx).layout);
        assert_eq!(state.ratios[&0], 0.42);
        assert_eq!(state.groups[&state.layout.first()].tabs.len(), 2);
        assert_eq!(state.active_pane(cx).folder().path, child);
        assert!(state.active_pane(cx).path_locked());
        assert_eq!(state.active_pane(cx).filter(), r"\.log$");
        assert!(state.active_pane(cx).filter_mode().case);
        assert!(state.active_pane(cx).filter_mode().regex);
        assert!(!state.active_pane(cx).filter_mode().partial);
        assert!(state.active_pane(cx).columns().local.brief);
        assert_eq!(state.active_pane(cx).columns().local.brief_width, 240);
        assert!(
            state
                .files
                .iter()
                .any(|(id, slot)| *id != state.active && slot.pane.read(cx).filter().is_empty())
        );
        assert!(state.files[&state.active].pinned);
        assert_eq!(state.display_name(state.active, cx), "keep");
    });
    cx.update(|cx| {
        reopened.update(cx, |w, cx| {
            w.settings
                .select_opening(Some(crate::startup::FolderMode::Pair));
            w.settings.save().unwrap();
            w.save_layout(cx);
        })
    });
    let reset = cx
        .update_window(window, |_, win, cx| {
            let location = reopened.read(cx).local.clone();
            cx.new(|cx| Workspace::new(location, win, cx))
        })
        .unwrap();
    cx.update(|cx| {
        let state = reset.read(cx);
        assert_eq!(state.files.len(), 2);
        assert_eq!(state.groups.len(), 2);
        assert!(state.files.values().all(|slot| !slot.pinned));
    });
}

mod lift;
mod navigation;
mod reorder;
