use super::{Location, Status, wait_for, workspace};
use crate::remote::Live;
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, px, size, test::TestWindowExt};
use itinavis::Axis;
use itinavis_ssh::{Connection, Options, Terminal};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

#[gpui_kit::test]
async fn f5_copies_both_ways_between_local_panes(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folders = ["left", "right"].map(|name| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        Location {
            path,
            source: Arc::new(itinavis_files::LocalFiles),
        }
    });
    copy_both_ways(cx, &folders, vec![]).await;
}

#[gpui_kit::test]
async fn copy_buttons_follow_the_selected_file_in_every_design(cx: &mut TestAppContext) {
    use itinavis_files_ui::FileDesign;
    let temp = tempfile::tempdir().unwrap();
    let folders = ["left", "right"].map(|name| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        for design in FileDesign::ALL {
            fs::write(path.join(format!("{design:?}-{name}.txt")), name).unwrap();
        }
        Location {
            path,
            source: Arc::new(itinavis_files::LocalFiles),
        }
    });
    let (window, w) = workspace(cx, &folders[0]).await;
    cx.simulate_window_resize(window, size(px(919.), px(664.)));
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        w.update(cx, |w, cx| {
            w.settings.buttons = true;
            let peer = w.split_leaf(0, Axis::Columns);
            w.add_files(peer, folders[1].clone(), win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    for design in FileDesign::ALL {
        cx.update(|cx| {
            for id in [0, 1] {
                let pane = w.read(cx).files[&id].pane.clone();
                pane.update(cx, |p, cx| p.set_design(Some(design), cx));
            }
        });
        cx.run_until_parked();
        for (i, j, name) in [(0, 1, "left"), (1, 0, "right")] {
            let file = format!("{design:?}-{name}.txt");
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let path = folders[i].path.join(&file);
                win.within(("body", i))
                    .click(Arc::<Path>::from(path.as_path()), cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let pane = w.read(cx).active_pane(cx);
                assert_eq!(pane.design(), design);
                assert_eq!(
                    pane.current().map(|e| &e.path),
                    Some(&folders[i].path.join(&file)),
                    "{design:?} {name}"
                );
                assert_ne!(
                    win.within("function-keys").find("common.copy").disabled(),
                    Some(true),
                    "{design:?} {name}"
                );
                if i == 0 {
                    win.within("function-keys").click("common.copy", cx);
                } else {
                    win.press("f5", cx);
                }
                win.render_frame(cx);
                assert!(win.has_active_dialog(cx), "{design:?} {name}");
                assert_eq!(win.find("tx-path").value(), folders[j].path.to_str());
                win.press("enter", cx);
            })
            .unwrap();
            super::finish(cx, &w);
            for folder in &folders {
                assert_eq!(fs::read(folder.path.join(&file)).unwrap(), name.as_bytes());
            }
        }
    }
}

#[gpui_kit::test]
async fn f5_in_duplicate_local_panes_asks_before_creating_a_copy(cx: &mut TestAppContext) {
    let source = tempfile::tempdir().unwrap();
    let folder = Location {
        path: source.path().into(),
        source: Arc::new(itinavis_files::LocalFiles),
    };
    let original = source.path().join("keep.txt");
    fs::write(&original, b"keep").unwrap();
    fs::write(source.path().join("keep (2).txt"), b"existing").unwrap();
    let (window, w) = workspace(cx, &folder).await;
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        w.update(cx, |w, cx| {
            let peer = w.split_leaf(0, Axis::Columns);
            w.add_files(peer, folder.clone(), win, cx);
            w.select_tab(0, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    for (index, expected) in ["keep (3).txt", "custom.txt"].iter().copied().enumerate() {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.within(("body", 0usize))
                .click(Arc::<Path>::from(original.as_path()), cx);
            win.press("f6", cx);
            assert!(!win.has_active_dialog(cx));
            win.press("f5", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            assert_eq!(win.find("tx-path").value(), source.path().to_str());
            assert_eq!(win.find("tx-name").value(), Some("keep.txt"));
            win.press("enter", cx);
        })
        .unwrap();
        wait_for(cx, &w, |w| {
            w.transfers
                .jobs
                .get(index)
                .is_some_and(|job| job.last_question.is_some())
        });
        assert!(!source.path().join(expected).exists());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            assert!(win.try_find("transfer.conflict.replace").is_none());
            assert!(win.find("transfer.conflict.skip").visible());
            assert!(win.find("transfer.conflict.redirect").visible());
            if index == 0 {
                win.click("transfer.conflict.both", cx);
            } else {
                win.click("tx-other-name", cx);
                win.input(expected, cx);
                win.click("transfer.conflict.rename", cx);
            }
        })
        .unwrap();
        super::finish(cx, &w);
        assert_eq!(fs::read(source.path().join(expected)).unwrap(), b"keep");
        assert_eq!(fs::read(&original).unwrap(), b"keep");
        assert_eq!(
            fs::read(source.path().join("keep (2).txt")).unwrap(),
            b"existing"
        );
    }
}

#[gpui_kit::test]
async fn same_folder_copy_only_replaces_the_named_copy_after_confirmation(cx: &mut TestAppContext) {
    let source = tempfile::tempdir().unwrap();
    let folder = Location {
        path: source.path().into(),
        source: Arc::new(itinavis_files::LocalFiles),
    };
    let original = source.path().join("original.txt");
    let copy = source.path().join("copy.txt");
    fs::write(&original, b"source data").unwrap();
    fs::write(&copy, b"earlier copy").unwrap();
    let (window, w) = workspace(cx, &folder).await;
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        w.update(cx, |w, cx| {
            w.settings.buttons = true;
            let peer = w.split_leaf(0, Axis::Columns);
            w.add_files(peer, folder.clone(), win, cx);
            w.select_tab(0, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    for (index, replace) in [false, true].into_iter().enumerate() {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.within(("body", 0usize))
                .click(Arc::<Path>::from(original.as_path()), cx);
            if replace {
                win.press("f5", cx);
            } else {
                win.within("function-keys").click("common.copy", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("tx-name").value(), Some("original.txt"));
            win.click("tx-name", cx);
            win.press("secondary-a", cx);
            win.input("copy.txt", cx);
            win.render_frame(cx);
            assert_eq!(win.find("tx-name").value(), Some("copy.txt"));
            win.click("ok", cx);
        })
        .unwrap();
        wait_for(cx, &w, |w| {
            w.transfers
                .jobs
                .get(index)
                .is_some_and(|job| job.last_question.is_some())
        });
        assert_eq!(fs::read(&copy).unwrap(), b"earlier copy");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("transfer.conflict.replace").visible());
            win.click(
                if replace {
                    "transfer.conflict.replace"
                } else {
                    "transfer.queue.cancel_job"
                },
                cx,
            );
        })
        .unwrap();
        super::finish(cx, &w);
        let expected: &[u8] = if replace {
            b"source data"
        } else {
            b"earlier copy"
        };
        assert_eq!(fs::read(&copy).unwrap(), expected);
        assert_eq!(fs::read(&original).unwrap(), b"source data");
        assert_eq!(fs::read_dir(source.path()).unwrap().count(), 2);
    }
}

#[gpui_kit::test]
async fn footer_duplicates_a_folder_and_file_without_renaming_children(cx: &mut TestAppContext) {
    let source = tempfile::tempdir().unwrap();
    let root = source.path();
    fs::create_dir(root.join("dir.v1")).unwrap();
    fs::write(root.join("dir.v1/file.txt"), b"nested").unwrap();
    fs::write(root.join("file.txt"), b"top").unwrap();
    let folder = Location {
        path: root.into(),
        source: Arc::new(itinavis_files::LocalFiles),
    };
    let (window, w) = workspace(cx, &folder).await;
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        w.update(cx, |w, cx| {
            w.settings.buttons = true;
            let peer = w.split_leaf(0, Axis::Columns);
            w.add_files(peer, folder.clone(), win, cx);
            w.select_tab(0, win, cx);
            w.update_pane(cx, |pane, cx| pane.mark_all(cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.within("function-keys").click("common.copy", cx);
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        win.press("enter", cx);
    })
    .unwrap();
    for question in 1..=2 {
        wait_for(cx, &w, |w| {
            w.transfers
                .jobs
                .first()
                .is_some_and(|job| job.last_question == Some(question))
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("transfer.conflict.merge").is_none());
            win.click("transfer.conflict.both", cx);
        })
        .unwrap();
    }
    super::finish(cx, &w);
    for name in ["file.txt", "file (2).txt"] {
        assert_eq!(fs::read(root.join(name)).unwrap(), b"top");
    }
    for name in ["dir.v1", "dir.v1 (2)"] {
        assert_eq!(
            fs::read(root.join(name).join("file.txt")).unwrap(),
            b"nested"
        );
    }
}

#[gpui_kit::test]
async fn f5_checks_the_selected_folder_and_real_parents_in_branch_view(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        path: temp.path().into(),
        source: Arc::new(itinavis_files::LocalFiles),
    };
    let child = root.at(root.path.join("child"));
    let file = child.path.join("sample.txt");
    fs::create_dir(&child.path).unwrap();
    fs::write(&file, b"keep").unwrap();
    let (window, w) = workspace(cx, &root).await;
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        w.update(cx, |w, cx| {
            let peer = w.split_leaf(0, Axis::Columns);
            w.add_files(peer, child.clone(), win, cx);
            let same = w.split_leaf(peer, Axis::Columns);
            w.add_files(same, root.clone(), win, cx);
            w.select_tab(0, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.press("down", cx);
        assert_eq!(
            w.read(cx).active_pane(cx).current().unwrap().path,
            child.path
        );
        // The other panes show the selected folder and its own parent.
        assert!(w.read(cx).destination(cx).is_none());
        w.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| p.toggle_branch_view(cx))
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.within(("body", 0usize))
            .click(Arc::<Path>::from(file.as_path()), cx);
        assert_eq!(w.read(cx).active_pane(cx).current().unwrap().path, file);
        // The file already lives in child. Only the root can receive it.
        win.press("f5", cx);
        win.render_frame(cx);
        assert_eq!(win.find("tx-path").value(), root.path.to_str());
        win.press("enter", cx);
    })
    .unwrap();
    super::finish(cx, &w);
    assert_eq!(fs::read(file).unwrap(), b"keep");
    assert_eq!(fs::read(root.path.join("sample.txt")).unwrap(), b"keep");
}

fn configure_ssh_fixture() {
    let root = PathBuf::from(env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(root.join("known_hosts").is_file());
    itinavis_config::set_workspace(root).unwrap();
    assert_eq!(env::var("ITINAVIS_TEST_SSH_HOST").unwrap(), "127.0.0.1");
}

fn test_connection() -> Connection {
    Connection::open(Options {
        host: "127.0.0.1".into(),
        port: env::var("ITINAVIS_TEST_SSH_PORT").unwrap().parse().unwrap(),
        user: env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
        password: env::var("ITINAVIS_TEST_SSH_PASSWORD").unwrap(),
        agent: None,
        private_key: None,
        trusted_fingerprint: None,
        challenges: None,
    })
    .unwrap()
}

#[gpui_kit::test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 -WithUI"]
async fn live_permanent_delete_on_sftp(cx: &mut TestAppContext) {
    configure_ssh_fixture();
    let ssh = test_connection();
    let folder = ssh.files().unwrap().at("/tmp/delete-test".into());
    folder.source.create_dir(&folder.path).unwrap();
    super::check_permanent_delete(cx, folder).await;
}

#[gpui_kit::test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 -WithUI"]
async fn live_f5_across_sftp_columns(cx: &mut TestAppContext) {
    configure_ssh_fixture();
    for columns in [2, 3] {
        let mut folders = Vec::new();
        let mut terminals = Vec::new();
        for i in 0..columns {
            let ssh = test_connection();
            let dir = ssh
                .files()
                .unwrap()
                .at(format!("/tmp/column {columns}-{i}").into());
            dir.source.create_dir(&dir.path).unwrap();
            folders.push(dir);
            terminals.push(ssh.terminal_with_size(Default::default(), 80, 24).unwrap());
        }
        copy_both_ways(cx, &folders, terminals).await;
    }
}

async fn copy_both_ways(cx: &mut TestAppContext, folders: &[Location], terminals: Vec<Terminal>) {
    let child = |i: usize, name: &str| {
        let dir = &folders[i];
        dir.source.child(&dir.path, name.as_ref()).unwrap()
    };
    for (i, dir) in folders.iter().enumerate() {
        dir.source
            .write_new(&child(i, &format!("{i}.txt")), &mut [i as u8].as_slice())
            .unwrap();
    }
    let (window, w) = workspace(cx, &folders[0]).await;
    cx.simulate_window_resize(window, size(px(1680.), px(1000.)));
    let tabs = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            w.update(cx, |w, cx| {
                let mut tabs = vec![w.active];
                for dir in &folders[1..] {
                    let id = w.split_leaf(*tabs.last().unwrap(), Axis::Columns);
                    w.add_files(id, dir.clone(), win, cx);
                    tabs.push(id);
                }
                for ((&file, dir), terminal) in tabs.iter().zip(folders).zip(terminals) {
                    let scope = w.files[&file].bookmarks.clone();
                    let tty = w.install_channels(
                        file,
                        Live::for_test("SSH", dir.clone()),
                        scope,
                        Some(terminal),
                        win,
                        cx,
                    );
                    assert!(w.layout.dock(w.group(tty), w.group(file), None));
                    w.select_tab(tty, win, cx);
                }
                tabs
            })
        })
        .unwrap();
    cx.run_until_parked();
    let last = folders.len() - 1;
    for (i, j) in [(0, last), (last, 0)] {
        let name = format!("{i}.txt");
        let path = child(i, &name);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(Arc::<Path>::from(path.as_path()), cx);
        })
        .unwrap();
        cx.run_until_parked();
        let review = |cx: &mut TestAppContext, action, decision| {
            let job = cx
                .update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    assert_eq!(w.read(cx).active, tabs[i]);
                    win.press(action, cx);
                    win.render_frame(cx);
                    if folders.len() == 3 {
                        assert!(win.find("transfer-target-picker").visible());
                        win.press(if j == 0 { "left" } else { "right" }, cx);
                        assert_eq!(w.read(cx).transfers.highlight, Some(tabs[j]));
                        win.press("enter", cx);
                        win.render_frame(cx);
                    }
                    assert_eq!(win.find("tx-path").value(), folders[j].path.to_str());
                    let job = w.read(cx).transfers.jobs.len();
                    win.press(decision, cx);
                    job
                })
                .unwrap();
            cx.run_until_parked();
            job
        };
        let job = review(cx, "f6", "escape");
        cx.update_window(window, |_, win, cx| {
            assert!(!win.has_active_dialog(cx));
            assert_eq!(w.read(cx).transfers.jobs.len(), job);
        })
        .unwrap();
        assert!(folders[i].source.transfer_info(&path).unwrap().is_some());
        assert!(
            folders[j]
                .source
                .transfer_info(&child(j, &name))
                .unwrap()
                .is_none()
        );
        assert_eq!(review(cx, "f5", "enter"), job);
        wait_for(cx, &w, |w| {
            w.transfers
                .jobs
                .get(job)
                .is_some_and(|job| matches!(job.state, Status::Done))
        });
        for index in [i, j] {
            let mut bytes = vec![];
            folders[index]
                .source
                .open(&child(index, &name))
                .unwrap()
                .read_to_end(&mut bytes)
                .unwrap();
            assert_eq!(bytes, [i as u8]);
        }
        if folders.len() == 3 {
            assert!(
                folders[1]
                    .source
                    .transfer_info(&child(1, &name))
                    .unwrap()
                    .is_none()
            );
        }
    }
}
