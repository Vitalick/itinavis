use super::{Channels, ConnectError, Live, Preferences, Workspace, terminal_location};
use crate::{SplitAxis, bind_keys};
use gpui_kit::{
    App, AppContext, TestAppContext, Window, component::WindowExt, px, size, test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::FileDesign;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Refused(Arc<AtomicUsize>);

impl Channels for Refused {
    fn terminal(&self, _: &Preferences) -> Result<itinavis_ssh::Terminal, ConnectError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(ConnectError::Rejected("no-shell".into()))
    }

    fn files(&self) -> Result<Location, ConnectError> {
        panic!("the file channel is already open")
    }
}

#[gpui_kit::test]
async fn file_command_strip_keeps_its_position_and_never_runs_sftp_drafts_locally(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(local, true, win, cx))
            })
        })
        .await
        .unwrap();
    let attempts = Arc::new(AtomicUsize::default());
    let remote = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                let folder = terminal_location().at("/remote".into());
                let mut session = Live::for_test("Example", folder.clone());
                Arc::get_mut(&mut session).unwrap().connection =
                    Some(Box::new(Refused(attempts.clone())));
                let id = w.split_leaf(0, SplitAxis::Columns);
                w.add_files(id, folder, win, cx);
                let scope = w.files[&id].bookmarks.clone();
                w.bind_session(id, session, scope, None, cx);
                w.select_tab(0, win, cx);
                id
            })
        })
        .unwrap();
    cx.run_until_parked();
    let act = |cx: &mut TestAppContext, action: &dyn Fn(&mut Window, &mut App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let controls = |win: &mut Window, id| {
        [
            win.find("command-input-slot").bounds(),
            win.find(("terminal-options", id)).bounds(),
            win.find(("command-history", id)).bounds(),
        ]
    };
    let (baseline, original_size) = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(("local-command", 0usize)).visible());
            assert!(win.find(("local-terminal", 0usize)).visible());
            (controls(win, 0usize), win.viewport_size())
        })
        .unwrap();
    act(cx, &|win, cx| win.press("tab", cx));
    for design in FileDesign::ALL {
        act(cx, &|_, cx| {
            workspace.update(cx, |w, cx| {
                assert_eq!(w.active, remote);
                assert!(!w.run_command("cd ..", cx));
                w.update_pane(cx, |p, cx| p.set_design(Some(design), cx));
            });
        });
        act(cx, &|win, _| {
            assert_eq!(controls(win, remote), baseline);
            assert!(win.find(("ssh-command", remote)).visible());
            assert!(win.try_find(("local-terminal", remote)).is_none());
        });
        let check_header = |win: &mut Window, _: &mut App| {
            assert_eq!(
                win.find(("tab-terminal", remote)).label(),
                Some(itinavis::label("terminal.layout.open_ssh").as_str())
            );
            assert_eq!(
                win.find(("tab-cd", remote)).label(),
                Some(itinavis::label("terminal.directory.cd_here").as_str())
            );
            let body = win.find(("body", remote)).bounds();
            let tools = win.find(("file-session", remote)).bounds();
            assert!(tools.bottom() < body.center().y);
            assert!(
                tools.left() >= body.left() && tools.right() <= body.right(),
                "{design:?} {tools:?} in {body:?}"
            );
            for key in ["tab-terminal", "tab-cd", "sftp-sudo"] {
                assert!(win.find((key, remote)).visible(), "{design:?} {key}");
            }
        };
        act(cx, &check_header);
        cx.simulate_window_resize(window, size(px(740.), px(310.)));
        act(cx, &check_header);
        cx.simulate_window_resize(window, original_size);
    }
    for source in ["title", "right", "options"] {
        act(cx, &|win, cx| match source {
            "title" => win.click("command-targets", cx),
            "right" => win.right_click(("ssh-command", remote), cx),
            _ => win.click(("terminal-options", remote), cx),
        });
        act(cx, &|win, cx| {
            assert!(!win.has_active_dialog(cx));
            assert!(win.find("popup-menu").visible(), "{source}");
            win.press("escape", cx);
        });
    }
    assert_eq!(attempts.load(Ordering::SeqCst), 0);
    // Click before the remote listing completes. The path in the menu
    // must use exactly the same pending destination as the footer.
    act(cx, &|win, cx| {
        workspace.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| p.go_to(p.folder().path.join("two words"), cx));
        });
        win.render_frame(cx);
        assert_eq!(
            win.find(("cwd", remote)).label(),
            Some("Example · /remote/two words")
        );
        win.right_click(("ssh-command", remote), cx);
    });
    act(cx, &|win, cx| {
        win.click(("command-copy-path", remote), cx);
    });
    cx.update(|cx| {
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("/remote/two words")
        )
    });
    act(cx, &|win, cx| {
        win.click(("ssh-command", remote), cx);
        win.input("cd ..", cx);
        win.press("enter", cx);
        win.press("enter", cx);
    });
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    act(cx, &|win, cx| {
        let w = workspace.read(cx);
        assert_eq!(w.active, remote);
        assert_eq!(w.files.len(), 2);
        assert!(w.notice.as_ref().is_some_and(|s| s.contains("no-shell")));
        assert_eq!(win.find(w.command_input_id(remote)).value(), Some("cd .."));
        win.click(("tab-terminal", remote), cx);
    });
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}
