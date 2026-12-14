use super::super::Store;
use super::*;
use crate::{Workspace, bind_keys};
use gpui_kit::{TestAppContext, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

async fn open_manager(
    cx: &mut TestAppContext,
    path: &std::path::Path,
) -> (gpui_kit::AnyWindowHandle, Entity<Manager>) {
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: path.parent().unwrap().into(),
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
    cx.simulate_window_resize(window, size(px(1050.), px(760.)));
    let owner = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.into()), cx);
            w.update(cx, |v, cx| {
                Manager::dialog(store, v.active, super::super::Page::Account, None, win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    (window, owner)
}

#[gpui_kit::test]
async fn inspect_xml_before_choosing_an_identity_and_saving(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let source = temp.path().join("sessions.xml");
    std::fs::write(&source,r#"<VanDyke><key name="Sessions">
        <key name="One"><string name="Protocol Name">SSH2</string><string name="Hostname">demo.test</string><string name="Username">me</string><string name="SSH2 Authentications V2">publickey</string></key>
        <key name="Group"><key name="Two"><string name="Protocol Name">SSH2</string><string name="Hostname">unknown.test</string><string name="Username">me</string><string name="SSH2 Authentications V2">unrecognized</string></key></key>
        </key><key name="Commands"><string name="Run">PRIVATE</string></key></VanDyke>"#).unwrap();
    let before = Catalog::default();
    let plan = Plan::read_xml(&source, &before).unwrap();
    assert_eq!(plan.rows[1].reason, Some("legacy_method_required"));
    assert_eq!(plan.excluded, ["Commands"]);
    let (window, owner) = open_manager(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("pick-managed-key", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let preview = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("key-import").visible());
            win.close_dialog(cx);
            owner.update(cx, |_, cx| {
                Preview::open(
                    owner.downgrade(),
                    before,
                    plan,
                    vec![],
                    Source::Xml,
                    win,
                    cx,
                )
            })
        })
        .unwrap();
    cx.run_until_parked();
    for index in 0..4 {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match index {
                0 => win.click("legacy-report", cx),
                1 => {
                    win.close_dialog(cx);
                }
                2 => win.click("legacy-issues", cx),
                _ => {
                    // Show issues reveals blocked sessions even in collapsed folders.
                    assert!(win.find(("legacy-group", 1usize)).visible());
                    assert!(win.try_find(("legacy-details", 0usize)).is_none());
                    win.click(("legacy-details", 1usize), cx);
                }
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("import-source", 1usize)).visible());
        win.close_dialog(cx);
        preview.update(cx, |v, cx| {
            v.set_source(None, "ssh_agent");
            assert!(!v.plan.rows[1].checked);
            v.set_source(Some(1), "ssh_agent");
            assert!(v.plan.rows.iter().all(|r| r.checked));
            v.set_source(Some(0), "");
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!path.exists());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("legacy-apply", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let saved = catalog::load(&path).unwrap();
    assert_eq!(saved.profiles.len(), 2);
    assert_eq!(saved.profiles[0].agent.as_deref(), Some("ssh_public_auto"));
    assert_eq!(saved.profiles[1].group, "Group");
    assert_eq!(saved.profiles[1].agent.as_deref(), Some("ssh_agent"));
    assert_eq!(
        catalog::before_import(&path, &saved).unwrap(),
        Catalog::default()
    );
}

#[gpui_kit::test]
async fn import_tree_groups_scroll_and_resize_without_losing_selection(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let source = temp.path().join("sessions.xml");
    let mut xml =
        String::from(r#"<VanDyke><key name="Sessions"><key name="Team"><key name="Nested">"#);
    for i in 0..100 {
        xml.push_str(&format!(r#"<key name="User{i}"><string name="Protocol Name">SSH2</string><string name="Hostname">demo{i}.test</string></key>"#));
    }
    xml.push_str(r#"<key name="Invalid"><string name="Protocol Name">Local Shell</string></key></key>
        <key name="Other"><string name="Protocol Name">SSH2</string><string name="Hostname">other.test</string></key></key></key></VanDyke>"#);
    std::fs::write(&source, xml).unwrap();
    let before = Catalog::default();
    let plan = Plan::read_xml(&source, &before).unwrap();
    assert_eq!(plan.rows.len(), 102);
    assert!(plan.rows[100].reason.is_some());
    let (window, owner) = open_manager(cx, &path).await;
    let preview = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |_, cx| {
                Preview::open(
                    owner.downgrade(),
                    before,
                    plan,
                    vec![],
                    Source::Xml,
                    win,
                    cx,
                )
            })
        })
        .unwrap();
    cx.run_until_parked();
    let initial = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find(("legacy-group", 2usize)).is_none());
            assert!(win.find("legacy-apply").bounds().bottom() <= px(760.));
            let bounds = win.find("legacy-tree").bounds();
            win.click("legacy-clear", cx);
            bounds
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(preview.read(cx).plan.rows.iter().all(|r| !r.checked));
        win.click(("legacy-group", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("legacy-details", 0usize)).is_none());
        win.click(("legacy-check-group", 2usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let rows = &preview.read(cx).plan.rows;
        assert!(rows[..100].iter().all(|r| r.checked));
        assert!(rows[100..].iter().all(|r| !r.checked));
        win.click(("legacy-group", 2usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.simulate_window_resize(window, size(px(1600.), px(1120.)));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let larger = win.find("legacy-tree").bounds();
        assert!(larger.size.height > initial.size.height + px(220.));
        assert!(larger.size.width > initial.size.width);
        assert_eq!(
            win.find(("legacy", 0usize)).bounds().left(),
            win.find(("legacy-check-group", 1usize)).bounds().left()
        );
        assert!(win.find(("legacy-details", 15usize)).visible());
        preview
            .read(cx)
            .scroll
            .scroll_to_item(103, ScrollStrategy::Bottom);
        win.refresh();
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("legacy-details", 101usize)).visible());
        assert!(win.find("legacy-apply").bounds().bottom() <= px(1120.));
        win.click("legacy-select", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let rows = &preview.read(cx).plan.rows;
        assert!(!rows[100].checked);
        assert!(rows[101].checked);
    });
    assert!(!path.exists());
}

#[gpui_kit::test]
async fn field_scope_keeps_both_servers_and_can_restore_original_colors(cx: &mut TestAppContext) {
    use options::Part;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let file = temp.path().join("profiles.xml");
    std::fs::write(&file,r#"<VanDyke><key name="Sessions">
        <key name="First"><string name="Protocol Name">SSH2</string><string name="Hostname">first.test</string><string name="Color Scheme">Solarized Light</string><dword name="Scrollback">800</dword></key>
        <key name="Second"><string name="Protocol Name">SSH2</string><string name="Hostname">second.test</string><string name="Color Scheme">Dark</string><dword name="Scrollback">900</dword></key>
    </key></VanDyke>"#).unwrap();
    let base = Catalog::default();
    let plan = Plan::read_xml(&file, &base).unwrap();
    let original = plan.apply(&base).unwrap();
    let (window, owner) = open_manager(cx, &path).await;
    let preview = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |_, cx| {
                Preview::open(owner.downgrade(), base, plan, vec![], Source::Xml, win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    let click = |key: gpui_kit::ElementId, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    click("legacy-fields".into(), cx);
    click(("legacy-target", 1usize).into(), cx);
    click(("legacy-part", Part::Scheme as usize).into(), cx);
    click("legacy-options-apply".into(), cx);
    cx.update(|cx| {
        let p = preview.read(cx);
        let imported = p.plan.apply(&p.before).unwrap();
        assert_eq!(imported.profiles.len(), 2);
        assert!(imported.profiles[0].prefs.terminal_scheme.is_none());
        assert_eq!(imported.profiles[0].prefs.scrollback, Some(800));
        assert_eq!(imported.profiles[1], original.profiles[1]);
        assert!(p.plan.rows.iter().all(|r| r.checked));
    });
    click("legacy-fields".into(), cx);
    click("legacy_fill_none".into(), cx);
    click("legacy-options-cancel".into(), cx);
    click(("legacy-details", 0usize).into(), cx);
    click("legacy-one-fields".into(), cx);
    click("legacy_fill_all".into(), cx);
    click("legacy-options-apply".into(), cx);
    cx.update(|cx| {
        let p = preview.read(cx);
        assert_eq!(p.plan.apply(&p.before).unwrap(), original);
    });
    assert!(!path.exists());
}
