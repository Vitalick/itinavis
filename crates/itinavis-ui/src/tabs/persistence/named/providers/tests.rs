use super::{
    Arc, BTreeMap, Emulation, LocalFiles, Location, Plugin, Resume, SavedTab, Workspace, remote,
};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

fn server(plugin: Option<&str>, terminal: bool, files: bool) -> Resume {
    Resume::Server {
        profile: Some(987654321),
        plugin: plugin.map(str::to_owned),
        terminal,
        files,
        folder: None,
        caption: None,
    }
}

#[test]
fn restored_modes_require_the_original_connector() {
    for (plugin, terminal, files) in [
        (Plugin::Ssh, true, false),
        (Plugin::Sftp, false, true),
        (Plugin::Sftp, true, true),
        (Plugin::S3, false, true),
        (Plugin::Ftp, false, true),
        (Plugin::WebDav, false, true),
        (Plugin::Http, false, true),
        (Plugin::Rclone, false, true),
    ] {
        let resume = server(Some(plugin.id()), terminal, files);
        assert_eq!(
            resume.server_blocker_with(|p| p != plugin),
            Some(plugin.id())
        );
        assert_eq!(resume.server_blocker_with(|_| true), None);
        assert_eq!(
            resume.server_blocker_with(|p| p != Plugin::Terminal),
            terminal.then_some("terminal"),
        );
        assert_eq!(
            resume.server_blocker_with(|p| p != Plugin::Ssh),
            matches!(plugin, Plugin::Sftp | Plugin::Ssh).then_some("ssh"),
        );
    }
    let both = server(Some("ssh"), true, true);
    assert_eq!(
        both.server_blocker_with(|p| p != Plugin::Sftp),
        Some("sftp")
    );
    let unknown = server(Some("future-storage"), false, true);
    assert_eq!(
        unknown.server_blocker_with(|_| true),
        Some("future-storage")
    );
}

#[test]
fn legacy_server_layout_resolves_the_catalogue_once_and_retains_its_plugin_id() {
    let mut resume: Resume =
        serde_json::from_str(r#"{"type":"server","profile":17,"files":true,"terminal":false}"#)
            .unwrap();
    assert_eq!(resume.server_blocker_with(|_| false), None);
    resume.refresh_profile(&BTreeMap::from([(
        17,
        remote::ProfileLabel {
            name: "private-profile-name".into(),
            storage: Some("FTPS"),
            storage_plugin: Some("ftp".into()),
        },
    )]));
    let bytes = serde_json::to_string(&resume).unwrap();
    assert!(!bytes.contains("private-profile-name"));
    let mut resumed: Resume = serde_json::from_str(&bytes).unwrap();
    resumed.refresh_profile(&BTreeMap::new());
    assert_eq!(resumed.server_blocker_with(|_| false), Some("ftp"));
    assert_eq!(resumed.server_blocker_with(|p| p == Plugin::Ftp), None);
}

#[gpui_kit::test]
async fn unavailable_plugins_survive_cold_start_and_resave_without_running(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let local = local.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(local, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let archive = temp.path().join("offline.zip");
    let resumes = [
        server(Some("test-offline-storage"), false, true),
        Resume::AddonFiles {
            plugin: "test-offline-fs".into(),
            archive: None,
            folder: "/docs".into(),
        },
        Resume::AddonFiles {
            plugin: "test-offline-zip".into(),
            archive: Some(archive),
            folder: "/photos".into(),
        },
        Resume::AddonTerminal {
            plugin: "test-offline-terminal".into(),
            folder: Some(temp.path().into()),
            emulation: Emulation::Vt220,
        },
    ];
    let ids = [
        "test-offline-storage",
        "test-offline-fs",
        "test-offline-zip",
        "test-offline-terminal",
    ];
    let expected = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                let mut saved = w.snapshot(cx);
                let active = saved.groups.get_mut(&saved.active).unwrap();
                active.tabs.truncate(1);
                for (i, resume) in resumes.into_iter().enumerate() {
                    let mut tab = SavedTab::local(active.tabs[0].navigation);
                    tab.title = Some(format!("tab-{i}"));
                    tab.pinned = true;
                    tab.locked = true;
                    if matches!(resume, Resume::AddonFiles { .. }) {
                        tab.filter = "*.txt".into();
                    }
                    tab.resume = Some(resume);
                    if i == 3 {
                        tab.linked_files = Some((saved.active, 0));
                    }
                    active.tabs.push(tab);
                }
                active.selected = 1;
                w.install_layout(saved, false, win, cx);
                w.save_layout(cx);
                let result = w.snapshot(cx);
                assert!(result.valid());
                result
            })
        })
        .unwrap();
    cx.update_window(window, |_, win, _| win.remove_window())
        .unwrap();
    drop(owner);
    cx.run_until_parked();
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(local, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            assert!(w.restored);
            w.settings.startup_profile = Some(987654321);
            w.startup(win, cx);
            assert!(w.notice.is_none() && !w.connecting && w.server_queue.is_empty());
            let saved = w.snapshot(cx);
            let actual = &saved.groups[&saved.active];
            assert_eq!(actual.selected, 1);
            assert_eq!(actual.tabs.len(), 5);
            assert_eq!(actual.tabs[4].linked_files, Some((saved.active, 0)));
            assert_eq!(actual.tabs[2].filter, "*.txt");
            assert_eq!(
                serde_json::to_value(&actual.tabs[1..]).unwrap(),
                serde_json::to_value(&expected.groups[&expected.active].tabs[1..]).unwrap(),
            );
            w.save_layout(cx);
        });
        for (i, expected) in ids.into_iter().enumerate() {
            let id = owner.update(cx, |w, cx| {
                let group = w.group(w.active);
                let id = w.groups[&group].tabs[i + 1];
                w.select_tab(id, win, cx);
                w.connect_restored_tab(id, win, cx);
                w.resume_addon(id, win, cx);
                let slot = &w.files[&id];
                assert_eq!(slot.resume.as_ref().unwrap().blocker(), Some(expected));
                assert!(slot.title.is_some() && slot.pinned && slot.pane.read(cx).path_locked());
                assert!(slot.session.is_none() && slot.attempt.is_none() && slot.shell.is_none());
                assert!(slot.resume_state.get().is_none());
                id
            });
            win.render_frame(cx);
            assert!(win.find(("snapshot-plugin", id)).visible());
            assert!(win.try_find(("snapshot-connect", id)).is_none());
            assert!(win.try_find(("snapshot-review", id)).is_none());
            assert!(owner.read(cx).tab_hint_text(id, cx).contains(expected));
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = owner.read(cx);
        assert!(w.notice.is_none() && !w.connecting && w.server_queue.is_empty());
    });
}
