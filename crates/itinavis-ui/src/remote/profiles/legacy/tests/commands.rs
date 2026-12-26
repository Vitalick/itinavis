use super::{Catalog, Entry, LegacyImportPreview, Plan, Source, open_manager};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

const COMMANDS: &str = r#"<key name="Commands"><key name="__Commands__"><array name="Default">
    <string>SEND,first\\nsecond\\n,Multiline,,,0,1,,</string>
    <string>SEND,first\\nsecond\\n,Multiline,,,0,1,,</string>
    <string>SEND,echo ,Prefix,,,0,1,,</string>
    <string>RUN,EXCLUDED_SCRIPT,Ignore,,,0,1,,</string>
</array></key></key>"#;

#[gpui_kit::test]
async fn xml_commands_are_optional_and_can_be_saved_without_any_servers(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let source = temp.path().join("commands.xml");
    let commands = temp.path().join("terminal-commands.json");
    std::fs::write(&source, format!("<VanDyke>{COMMANDS}</VanDyke>")).unwrap();
    let before = Catalog::default();
    let plan = Plan::read_xml(&source, &before).unwrap();
    assert!(plan.rows.is_empty() && plan.commands.iter().all(|c| c.checked));
    assert_eq!(plan.commands.len(), 2);
    assert_eq!(plan.skipped_commands, 1);
    assert!(plan.excluded.is_empty());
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
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("legacy-clear", cx);
        assert!(preview.read(cx).plan.commands.iter().all(|c| !c.checked));
        win.render_frame(cx);
        win.click("legacy-commands", cx);
        assert!(preview.read(cx).plan.commands.iter().all(|c| c.checked));
        assert!(!commands.exists());
        win.render_frame(cx);
        win.click("legacy-apply", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let text = std::fs::read_to_string(&commands).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["Default/Multiline"], "first\nsecond\n");
    assert_eq!(saved["Default/Prefix"], "echo ");
    assert!(!text.contains("EXCLUDED_SCRIPT"));
    assert!(!path.exists());
}

#[test]
fn problems_name_the_server_even_if_it_was_skipped_or_collapsed() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("sessions.xml");
    std::fs::write(&source, format!(r#"<VanDyke>{COMMANDS}
        <key name="Sessions"><key name="Office">
        <key name="Bad"><string name="Protocol Name">SSH2</string><string name="Hostname">demo.test</string><dword name="[SSH2] Port">0</dword></key>
        <key name="Other"><string name="Protocol Name">SSH2</string><string name="Hostname">demo.test</string><string name="SSH2 Authentications V2">unsupported</string></key>
        </key></key></VanDyke>"#)).unwrap();
    let plan = Plan::read_xml(&source, &Catalog::default()).unwrap();
    assert_eq!(plan.rows[0].reason, Some("ssh.profile.invalid_port"));
    assert!(!plan.rows[0].checked);
    assert_eq!(plan.rows[1].reason, Some("legacy.review.method_required"));
    assert!(plan.rows[1].checked);
    for row in &plan.rows {
        let issue = row.named_issue().unwrap();
        assert!(issue.starts_with(&format!("Office/{} - ", row.name)));
        assert!(issue.contains(&row.issue_label().unwrap()));
        assert!(!issue.contains("demo.test"));
    }
}

#[gpui_kit::test]
async fn mixed_import_keeps_profiles_unchanged_if_the_library_cannot_be_read(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let source = temp.path().join("mixed.xml");
    let commands = temp.path().join("terminal-commands.json");
    std::fs::write(&commands, "invalid").unwrap();
    std::fs::write(
        &source,
        format!(
            r#"<VanDyke>{COMMANDS}
        <key name="Sessions"><key name="Test">
        <string name="Protocol Name">SSH2</string><string name="Hostname">demo.test</string>
        </key></key></VanDyke>"#
        ),
    )
    .unwrap();
    let before = Catalog::default();
    let mut plan = Plan::read_xml(&source, &before).unwrap();
    let next = plan.apply(&before).unwrap();
    assert_eq!(next.profiles.len(), 1);
    let (window, owner) = open_manager(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |m, cx| {
            m.commit_legacy(&before, next, Some(&plan), win, cx);
            assert_eq!(m.error, Some("legacy.xml.commands_error"));
        });
    })
    .unwrap();
    assert_eq!(super::catalog::load(&path).unwrap(), before);
    assert_eq!(std::fs::read_to_string(&commands).unwrap(), "invalid");

    std::fs::write(&commands, r#"{"Default/Prefix":"local"}"#).unwrap();
    plan.check_library(&commands, &before);
    assert_eq!(plan.apply(&before).unwrap_err(), "legacy.xml.name_taken");
    plan.rename(&before, Entry::Command(1), "Remote").unwrap();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |m, cx| {
            m.commit_legacy(&before, plan.apply(&before).unwrap(), Some(&plan), win, cx);
            assert_eq!(m.error, None);
            assert!(m.store.read(cx).can_undo_import);
        });
    })
    .unwrap();
    let imported = super::catalog::load(&path).unwrap();
    assert_eq!(imported.profiles.len(), 1);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&commands).unwrap()).unwrap();
    assert_eq!(saved["Default/Multiline"], "first\nsecond\n");
    assert_eq!(saved["Default/Prefix"], "local");
    assert_eq!(saved["Default/Remote"], "echo ");
}

#[test]
#[ignore = "Set ITINAVIS_TEST_IMPORT_XML to a local export. Preview only, prints counts."]
fn local_xml_import_preview() {
    let path = std::path::PathBuf::from(std::env::var_os("ITINAVIS_TEST_IMPORT_XML").unwrap());
    let base = Catalog::default();
    let plan = Plan::read_xml(&path, &base).unwrap();
    let mut skipped = 0;
    let mut pending = 0;
    for row in &plan.rows {
        if row.reason.is_some() {
            assert!(row.named_issue().is_some());
            if row.checked {
                pending += 1;
            } else {
                skipped += 1;
            }
        }
    }
    eprintln!(
        "Sessions {}, skipped {skipped}, pending {pending}, saved commands {}, skipped commands {}",
        plan.rows.len(),
        plan.commands.len(),
        plan.skipped_commands
    );
    assert!(!plan.commands.is_empty() && plan.commands.iter().all(|c| c.checked));
}
