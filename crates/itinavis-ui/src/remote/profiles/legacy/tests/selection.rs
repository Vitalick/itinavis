use super::*;
use gpui_kit::ElementId;

const MIXED: &str = r#"<VanDyke>
    <key name="Sessions">
        <key name="Web"><string name="Protocol Name">SSH2</string><string name="Hostname">web.test</string><string name="SSH2 Authentications V2">unsupported</string><dword name="Scrollback">900</dword></key>
        <key name="DB"><string name="Protocol Name">SSH2</string><string name="Hostname">db.test</string><string name="SSH2 Authentications V2">unsupported</string></key>
    </key>
    <key name="Commands"><key name="__Commands__"><array name="Team">
        <string>SEND,new\\n  status\\n,Status,,,0,1,,</string>
    </array></key></key>
</VanDyke>"#;

fn click(cx: &mut TestAppContext, window: gpui_kit::AnyWindowHandle, id: impl Into<ElementId>) {
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let id = id.into();
        assert!(win.find(id.clone()).visible(), "{id:?}");
        win.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn rename(cx: &mut TestAppContext, window: gpui_kit::AnyWindowHandle, name: &str) {
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("legacy-name", cx);
        win.press("secondary-a", cx);
        win.input(name, cx);
        assert_eq!(win.find("legacy-name").value(), Some(name));
        win.click("legacy-rename", cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn xml_rename_conflicts_and_fix_one_sign_in_before_saving(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let file = dir.path().join("source.xml");
    let commands = dir.path().join("terminal-commands.json");
    std::fs::write(
        &file,
        r#"<VanDyke><key name="Sessions"><key name="Web">
        <string name="Protocol Name">SSH2</string><string name="Hostname">old.test</string>
        </key></key></VanDyke>"#,
    )
    .unwrap();
    let base = Catalog::default();
    let before = Plan::read_xml(&file, &base).unwrap().apply(&base).unwrap();
    let before = catalog::save(&path, &base, before).unwrap();
    std::fs::write(&file, MIXED).unwrap();
    std::fs::write(&commands, r#"{"Team/Status":"local"}"#).unwrap();
    let (window, owner) = open_manager(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |m, cx| m.request_import(Source::Xml, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|_| Some(vec![file.clone()]));
    cx.run_until_parked();

    click(cx, window, ("legacy-details", 0usize));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("import-source", 0usize)).visible());
        assert_eq!(win.find("legacy-name").value(), Some("Web"));
    })
    .unwrap();
    for invalid in ["WEB", "db", "Other/Folder"] {
        rename(cx, window, invalid);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("legacy-name-error").visible());
        })
        .unwrap();
    }
    rename(cx, window, "New Web");
    click(cx, window, ("import-source", 0usize));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let agent = menu.find_by_label(&label("ssh.authentication.agent"));
        menu.click(agent.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();

    click(cx, window, "legacy-command-section");
    click(cx, window, "legacy-issues");
    click(cx, window, ("legacy-command-details", 0usize));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("legacy-command-preview").visible());
        assert_eq!(win.find("legacy-name").value(), Some("Status"));
    })
    .unwrap();
    rename(cx, window, "New Status");
    click(cx, window, "legacy-server-section");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("legacy-apply").disabled(), Some(true));
    })
    .unwrap();
    click(cx, window, "legacy-issues");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("legacy-details", 0usize)).is_none());
        assert!(win.find(("legacy-details", 1usize)).visible());
    })
    .unwrap();
    click(cx, window, ("legacy", 1usize));
    click(cx, window, "legacy-check-fields");
    click(cx, window, "legacy-report");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(catalog::load(&path).unwrap(), before);
    click(cx, window, "legacy-apply");
    let saved = catalog::load(&path).unwrap();
    assert_eq!(saved.profiles.len(), 2);
    assert_eq!(saved.profiles[0], before.profiles[0]);
    let web = &saved.profiles[1];
    assert_eq!(web.name, "New Web");
    assert_eq!(web.host, "web.test");
    assert_eq!(web.agent.as_deref(), Some("ssh_agent"));
    assert_eq!(web.prefs.scrollback, None);
    let library = crate::terminal::Library::saved_command_bodies(&commands).unwrap();
    assert_eq!(library.len(), 2);
    assert_eq!(library["Team/Status"], "local");
    assert_eq!(library["Team/New Status"], "new\n  status\n");
}

#[gpui_kit::test]
async fn xml_commands_only_from_a_nested_folder_ignore_server_issues(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let file = dir.path().join("source.xml");
    let library = dir.path().join("terminal-commands.json");
    let xml = MIXED.replace(r#"<key name="__Commands__">"#, r#"<key name="Ops"><key name="__Commands__">"#)
        .replace("</array></key></key>", r#"<string>SEND,skip,Unused,,,0,1,,</string></array>
            <array name="Tools"><string>SEND,extra,Extra,,,0,1,,</string></array></key></key></key>"#);
    std::fs::write(&file, xml).unwrap();
    let before = Catalog::default();
    let plan = Plan::read_xml(&file, &before).unwrap();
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
    cx.simulate_window_resize(window, size(px(720.), px(540.)));
    click(cx, window, "legacy-servers");
    click(cx, window, "legacy-command-section");
    click(cx, window, "legacy-clear");
    click(cx, window, ("legacy-group", 1usize));
    click(cx, window, ("legacy-check-group", 2usize));
    click(cx, window, ("legacy-group", 2usize));
    click(cx, window, ("legacy-check-command", 0usize));
    cx.update(|cx| assert!(!preview.read(cx).plan.commands[0].checked));
    click(cx, window, ("legacy-check-command", 0usize));
    click(cx, window, ("legacy-command-details", 1usize));
    click(cx, window, "legacy-skip");
    click(cx, window, ("legacy-group", 1usize));
    click(cx, window, "legacy-server-section");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let p = preview.read(cx);
        assert!(p.plan.rows.iter().all(|r| r.reason.is_some() && !r.checked));
        assert!(p.plan.summary().selected.is_empty());
        assert_eq!(
            p.plan.selected_commands(),
            [("Ops/Team/Status".into(), "new\n  status\n".into())]
        );
        assert!(win.find("legacy-apply").bounds().bottom() <= px(540.));
    })
    .unwrap();
    click(cx, window, "legacy-apply");
    assert!(!path.exists());
    let saved = crate::terminal::Library::saved_command_bodies(&library).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved["Ops/Team/Status"], "new\n  status\n");
}

#[test]
fn command_names_are_reserved_only_by_selected_entries_in_the_destination_folder() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("terminal-commands.json");
    std::fs::write(&library, r#"{"Ops/Status":"local","Ops/Existing":{"body":"same","language":"sh"},"Other/Free":"other"}"#).unwrap();
    let mut plan = Plan {
        xml: true,
        commands: [
            ("Ops/Status", "new"),
            ("Ops/Existing", "same"),
            ("Ops/Chosen", "other"),
            ("Ops/Twin", "a"),
            ("Ops/Twin", "b"),
        ]
        .map(|(key, text)| CommandChoice::from((key.to_owned(), text.to_owned())))
        .into(),
        ..Default::default()
    };
    let before = Catalog::default();
    plan.check_library(&library, &before);
    assert!(!plan.commands[1].checked && !plan.commands[1].selectable());
    for name in [
        "Chosen",
        "Existing",
        "Status",
        "bad/name",
        "..",
        "",
        &"я".repeat(127),
    ] {
        assert!(plan.rename(&before, Entry::Command(0), name).is_err());
    }
    plan.rename(&before, Entry::Command(0), "Free").unwrap();
    assert_eq!(plan.commands[0].path(), "Ops/Free");
    assert!(plan.commands[3].reason.is_some() && plan.commands[4].reason.is_some());
    plan.commands[4].checked = false;
    plan.refresh_names(&before);
    assert!(plan.commands[3].reason.is_none());
    plan.apply(&before).unwrap();
    plan.commands[2].checked = false;
    plan.rename(&before, Entry::Command(0), "Chosen").unwrap();
    assert!(plan.commands[2].reason.is_some());
    plan.commands[2].checked = true;
    plan.refresh_names(&before);
    assert!(plan.apply(&before).is_err());
}
