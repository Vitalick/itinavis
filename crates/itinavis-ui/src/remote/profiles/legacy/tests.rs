use super::super::Store;
use super::*;
use crate::{Workspace, bind_keys};
use gpui_kit::{TestAppContext, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

mod commands;
mod selection;

fn normal_font_xml() -> String {
    let mut font = [0; 96];
    font[..4].copy_from_slice(&(-17_i32).to_le_bytes());
    font[16..20].copy_from_slice(&700_i32.to_le_bytes());
    font[20..23].copy_from_slice(&[1, 1, 1]);
    font[28..30].copy_from_slice(&[b'X', 0]);
    let font = font.iter().map(|b| format!("{b:02x} ")).collect::<String>();
    format!(r#"<binary name="Normal Font v2">{font}</binary>"#)
}

impl crate::remote::Live {
    /// Exercise the same parser, import plan and save/reopen path as the editor.
    pub(crate) fn for_test_export(
        title: &str,
        folder: Location,
        dir: &std::path::Path,
    ) -> Arc<Self> {
        let xml = dir.join("profile.xml");
        let file = dir.join("profile.json");
        let font = normal_font_xml();
        std::fs::write(
            &xml,
            format!(
                r#"<VanDyke><key name="Sessions"><key name="One">
            <string name="Protocol Name">SSH2</string><string name="Hostname">one.test</string>
            {font}
            <array name="Keymap v5"><string>VK_F2=VK_HOME</string></array>
            <dword name="Start Log Upon Connect">1</dword><dword name="Raw Log">1</dword>
            <string name="Log Filename V2">untrusted.log</string>
        </key></key></VanDyke>"#
            ),
        )
        .unwrap();
        let before = Catalog::default();
        let data = Plan::read_xml(&xml, &before)
            .unwrap()
            .apply(&before)
            .unwrap();
        catalog::save(&file, &before, data).unwrap();
        let mut session = Self::for_test(title, folder);
        let profile = catalog::load(&file).unwrap().profiles.remove(0);
        let live = Arc::get_mut(&mut session).unwrap();
        live.name = profile.name;
        live.prefs = profile.prefs;
        session
    }
}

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
async fn import_settings_offers_ini_xml_and_saved_sessions_before_choosing_a_file(
    cx: &mut TestAppContext,
) {
    use crate::menus::Item;
    if !enabled(Plugin::Import) {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1080.), px(760.)));
    cx.run_until_parked();
    for kind in ["ini", "xml", "toml"] {
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| w.perform(Item::Import, win, cx));
        })
        .unwrap();
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_paths());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let xml = ("pref-action", Item::ImportXml as usize);
            assert_eq!(
                win.find(xml).label(),
                Some(label("legacy.xml.title").as_str())
            );
            assert!(win.find("import-ini").visible());
            assert!(win.find("import-sessions-toml").visible());
            match kind {
                "ini" => win.click("import-ini", cx),
                "xml" => win.click(xml, cx),
                _ => win.click("import-sessions-toml", cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
        if kind == "ini" {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.find("import-path").visible());
                win.close_dialog(cx);
            })
            .unwrap();
        } else {
            assert!(cx.did_prompt_for_paths());
            cx.simulate_path_prompt_response(|_| None);
        }
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn xml_menu_waits_for_the_catalog_without_opening_a_tab(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let xml = temp.path().join("sessions.xml");
    std::fs::write(
        &xml,
        r#"<VanDyke><key name="Sessions"><key name="One">
        <string name="Protocol Name">SSH2</string><string name="Hostname">demo.test</string>
        </key></key></VanDyke>"#,
    )
    .unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1050.), px(760.)));
    cx.update_window(window, |_, win, cx| {
        let store = Store::open(Ok(path.clone()), cx);
        workspace.update(cx, |w, cx| {
            assert!(w.server_store.0.set(store).is_ok());
            w.import_server_xml(win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.did_prompt_for_paths(), enabled(Plugin::Import));
    if !enabled(Plugin::Import) {
        return;
    }
    cx.simulate_path_prompt_response(|_| Some(vec![xml.clone()]));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("legacy-apply").visible());
        assert!(workspace.read(cx).files.is_empty());
        assert!(!workspace.read(cx).servers_visible());
        win.close_dialog(cx);
    })
    .unwrap();
    assert!(!path.exists());
}

#[gpui_kit::test]
async fn import_text_previews_before_saving_only_selected_servers(cx: &mut TestAppContext) {
    if !enabled(Plugin::Import) {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let input = temp.path().join("addresses.txt");
    std::fs::write(
        &input,
        "first.test\nuser@second.test:2200\nuser:SECRET@third.test\n",
    )
    .unwrap();
    let (window, manager) = open_manager(cx, &path).await;
    for confirm in [false, true] {
        cx.update_window(window, |_, win, cx| {
            manager.update(cx, |m, cx| m.request_import(Source::Text, win, cx));
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| Some(vec![input.clone()]));
        cx.run_until_parked();
        assert!(!path.exists());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find(("legacy", 0usize)).checked(), Some(true));
            assert_eq!(win.find(("legacy", 1usize)).checked(), Some(true));
            assert_eq!(win.find(("legacy", 2usize)).disabled(), Some(true));
            assert!(
                !win.find(("legacy", 2usize))
                    .label()
                    .unwrap()
                    .contains("SECRET")
            );
            if confirm {
                win.click(("legacy", 0usize), cx);
                win.render_frame(cx);
                win.click("legacy-apply", cx);
            } else {
                win.press("escape", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    let saved = catalog::load(&path).unwrap();
    assert_eq!(saved.profiles.len(), 1);
    assert_eq!(saved.profiles[0].name, "user@second.test:2200");
    assert_eq!(
        catalog::before_import(&path, &saved).unwrap(),
        Catalog::default()
    );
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
    assert_eq!(plan.rows[1].reason, Some("legacy.review.method_required"));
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
                LegacyImportPreview::open(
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
            assert!(v.plan.rows[1].checked);
            assert_eq!(
                v.plan.apply(&v.before).unwrap_err(),
                "legacy.review.method_required"
            );
            v.set_all(false, cx);
            v.set_source(None, "ssh_agent");
            assert_eq!(v.plan.apply(&v.before).unwrap().profiles.len(), 1);
            assert!(v.plan.rows[1].reason.is_some());
            v.set_all(true, cx);
            v.set_source(None, "ssh_agent");
            assert!(v.plan.rows[1].reason.is_none());
            assert_eq!(
                v.plan.rows[0].profile.as_ref().unwrap().agent.as_deref(),
                Some("ssh_public_auto")
            );
            assert!(v.plan.rows.iter().all(|r| r.checked));
            v.issues_only = false;
            v.set_source(Some(1), "");
            assert!(v.plan.rows[1].checked);
            assert!(v.plan.rows[1].reason.is_some());
            v.set_source(None, "ssh_agent");
            assert!(v.plan.rows.iter().all(|r| r.reason.is_none()));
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
                LegacyImportPreview::open(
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
    let extra = r#"<string name="Keymap Name">xterm</string><array name="Keymap v5"><string>VK_F2=VK_HOME</string></array>
        <dword name="Start Log Upon Connect">1</dword><dword name="Raw Log">1</dword>
        <dword name="TCP No Delay">0</dword><dword name="ServerAliveCountMax">4</dword>
        <string name="Compression List">zlib@openssh.com,none</string><dword name="IP Version">6</dword>"#;
    let extra = format!("{extra}{}", normal_font_xml());
    std::fs::write(&file,format!(r#"<VanDyke><key name="Sessions">
        <key name="First"><string name="Protocol Name">SSH2</string><string name="Hostname">first.test</string><string name="Color Scheme">Solarized Light</string><dword name="Scrollback">800</dword>{extra}</key>
        <key name="Second"><string name="Protocol Name">SSH2</string><string name="Hostname">second.test</string><string name="Color Scheme">Dark</string><dword name="Scrollback">900</dword>{extra}</key>
    </key></VanDyke>"#)).unwrap();
    let base = Catalog::default();
    let plan = Plan::read_xml(&file, &base).unwrap();
    let original = plan.apply(&base).unwrap();
    let prefs = &original.profiles[0].prefs;
    assert_eq!(prefs.face.unwrap().weight, 700);
    assert_eq!(prefs.logging, Some(crate::terminal::Logging::Raw));
    assert_eq!(prefs.keymap.as_ref().unwrap().bindings["f2"], "home");
    assert_eq!(
        (
            prefs.keepalive_max,
            prefs.nodelay,
            prefs.address_family,
            prefs.compression
        ),
        (Some(4), Some(false), Some(6), Some(true))
    );
    let (window, owner) = open_manager(cx, &path).await;
    let preview = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |_, cx| {
                LegacyImportPreview::open(
                    owner.downgrade(),
                    base,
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
    let click = |key: gpui_kit::ElementId, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    click("legacy-fields".into(), cx);
    click("legacy.fields.fill_none".into(), cx);
    click("legacy-options-apply".into(), cx);
    cx.update(|cx| {
        let report = preview.read(cx).plan.summary();
        for field in [
            Part::Keymap,
            Part::Logging,
            Part::KeepaliveMax,
            Part::Delay,
            Part::AddressFamily,
            Part::Compression,
        ] {
            assert_eq!(report.omitted[field.key()], 2);
        }
    });
    click("legacy-fields".into(), cx);
    click("legacy.fields.fill_all".into(), cx);
    click(("legacy-target", 1usize).into(), cx);
    click("legacy-appearance".into(), cx);
    click("legacy-network".into(), cx);
    for part in [Part::Keymap, Part::Logging] {
        click(("legacy-part", part as usize).into(), cx);
    }
    click("legacy-options-apply".into(), cx);
    cx.update(|cx| {
        let p = preview.read(cx);
        let imported = p.plan.apply(&p.before).unwrap();
        let report = p.plan.summary();
        assert_eq!(report.selected[Part::Compression.key()], 1);
        assert_eq!(report.selected[Part::Scrollback.key()], 2);
        assert_eq!(imported.profiles.len(), 2);
        assert!(imported.profiles[0].prefs.terminal_scheme.is_none());
        assert_eq!(imported.profiles[0].prefs.scrollback, Some(800));
        let prefs = &imported.profiles[0].prefs;
        assert!(prefs.font_family.is_none() && prefs.font_size.is_none() && prefs.face.is_none());
        assert!(prefs.logging.is_none() && prefs.keymap.is_none());
        assert_eq!(
            (
                prefs.keepalive_max,
                prefs.nodelay,
                prefs.address_family,
                prefs.compression
            ),
            (None, None, None, None)
        );
        assert_eq!(imported.profiles[1], original.profiles[1]);
        assert!(p.plan.rows.iter().all(|r| r.checked));
    });
    click("legacy-fields".into(), cx);
    click("legacy.fields.fill_none".into(), cx);
    click("legacy-options-cancel".into(), cx);
    click(("legacy-details", 0usize).into(), cx);
    click("legacy-one-fields".into(), cx);
    click("legacy.fields.fill_all".into(), cx);
    click("legacy-options-apply".into(), cx);
    cx.update(|cx| {
        let p = preview.read(cx);
        assert_eq!(p.plan.apply(&p.before).unwrap(), original);
    });
    assert!(!path.exists());
    cx.update_window(window, |_, win, cx| win.close_dialog(cx))
        .unwrap();
    cx.run_until_parked();
    click("legacy-apply".into(), cx);
    assert_eq!(catalog::load(&path).unwrap(), original);
}
