use super::super::Store;
use super::*;
use crate::{Workspace, bind_keys};
use gpui_kit::{TestAppContext, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn inspect_xml_before_choosing_an_identity_and_saving(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let source = temp.path().join("sessions.xml");
    std::fs::write(&source,r#"<VanDyke><key name="Sessions">
        <key name="One"><string name="Protocol Name">SSH2</string><string name="Hostname">demo.test</string><string name="Username">me</string><string name="SSH2 Authentications V2">publickey</string></key>
        <key name="Two"><string name="Protocol Name">SSH2</string><string name="Hostname">unknown.test</string><string name="Username">me</string><string name="SSH2 Authentications V2">unrecognized</string></key>
        </key><key name="Commands"><string name="Run">PRIVATE</string></key></VanDyke>"#).unwrap();
    let before = Catalog::default();
    let plan = Plan::read_xml(&source, &before).unwrap();
    assert_eq!(plan.rows[1].reason, Some("legacy_method_required"));
    assert_eq!(plan.excluded, ["Commands"]);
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
    cx.simulate_window_resize(window, size(px(1050.), px(760.)));
    let owner = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.clone()), cx);
            w.update(cx, |v, cx| {
                Manager::dialog(store, None, None, v.active, win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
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
            let view = cx.new(|_| Preview {
                owner: owner.downgrade(),
                before,
                plan,
                fallback: None,
                identities: vec![],
                page: 0,
                issues_only: false,
            });
            let body = view.clone();
            win.open_dialog(cx, move |d, _, _| d.width(px(810.)).child(body.clone()));
            view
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
                _ => win.click(("legacy-details", 1usize), cx),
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
    assert_eq!(saved.profiles[1].agent.as_deref(), Some("ssh_agent"));
    assert_eq!(
        catalog::before_import(&path, &saved).unwrap(),
        Catalog::default()
    );
}
