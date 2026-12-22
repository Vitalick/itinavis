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
