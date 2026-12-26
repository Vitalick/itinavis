use super::{ConnectError, Live, Preferences, SudoAccess, Workspace, channels::Channels};
use crate::{bind_keys, tabs::Resume};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files::{Entry, FileSource, LocalFiles, Location};
use std::{
    io,
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

struct Remote(bool);

impl FileSource for Remote {
    fn is_remote(&self) -> bool {
        true
    }
    fn is_elevated(&self) -> bool {
        self.0
    }
    fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
        Ok(vec![])
    }
    fn open(&self, _: &Path) -> io::Result<Box<dyn io::Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

struct Mock {
    calls: Arc<AtomicUsize>,
    prompt: bool,
}

impl Channels for Mock {
    fn terminal(&self, _: &Preferences) -> Result<itinavis_ssh::Terminal, ConnectError> {
        panic!("no terminal is involved")
    }
    fn files(&self) -> Result<Location, ConnectError> {
        panic!("the ordinary file channel already exists")
    }
    fn sudo_files(&self) -> Result<SudoAccess, ConnectError> {
        let folder = Location {
            source: Arc::new(Remote(true)),
            path: "/root".into(),
        };
        if self.prompt {
            let calls = self.calls.clone();
            return Ok(SudoAccess::Password(Box::new(move |password| {
                calls.fetch_add(1, Ordering::SeqCst);
                if password == "valid" {
                    Ok(folder)
                } else {
                    Err(ConnectError::SudoDenied)
                }
            })));
        }
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(ConnectError::SudoUnavailable);
        }
        Ok(SudoAccess::Ready(folder))
    }
}

async fn setup(
    dir: &Path,
    connection: Mock,
    root_login: bool,
    cx: &mut TestAppContext,
) -> (
    gpui_kit::AnyWindowHandle,
    gpui_kit::Entity<Workspace>,
    usize,
) {
    let local = Location {
        source: Arc::new(LocalFiles),
        path: dir.into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(local, win, cx))
            })
        })
        .await
        .unwrap();
    let regular = Location {
        source: Arc::new(Remote(false)),
        path: "/srv/data".into(),
    };
    let live = Arc::new(Live {
        name: "Example".into(),
        title: "root@example.test:22".into(),
        profile: Some(1),
        files: OnceLock::from(regular.clone()),
        connection: Some(Box::new(connection)),
        prefs: Preferences::default(),
        diagnostics: super::Diagnostics {
            root_login,
            ..Default::default()
        },
    });
    let base = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                let id = w.active;
                w.add_files(id, regular.clone(), win, cx);
                w.files.get_mut(&id).unwrap().session = Some(live.clone());
                cx.notify();
                id
            })
        })
        .unwrap();
    cx.run_until_parked();
    (window, workspace, base)
}

#[gpui_kit::test]
async fn privilege_badges_collapse_only_their_own_protocol(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    for root in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mock = Mock {
            calls: Arc::default(),
            prompt: false,
        };
        let (window, workspace, base) = setup(dir.path(), mock, root, cx).await;
        let (_tx, output) = async_channel::bounded(1);
        let (other, rem) = cx
            .update_window(window, |_, win, cx| {
                workspace.update(cx, |w, cx| {
                    w.settings.tab_bar.width = crate::settings::TabWidth::Equal;
                    let location = Location {
                        source: Arc::new(Remote(!root)),
                        path: "/srv/data".into(),
                    };
                    w.create_tab(base, Some(location.clone()), win, cx);
                    let other = w.active;
                    w.files.get_mut(&other).unwrap().session =
                        Some(Live::for_test("Example", location));
                    for id in [base, other] {
                        let slot = w.files.get_mut(&id).unwrap();
                        slot.title = Some("Example".into());
                        slot.terminal_tab = root;
                        if root {
                            let owner = cx.weak_entity();
                            slot.shell = Some(cx.new(|cx| {
                                crate::terminal::Shell::new(
                                    IdleTerminal(output.clone()),
                                    "Example".into(),
                                    owner,
                                    cx,
                                )
                            }));
                        }
                    }
                    (other, win.rem_size())
                })
            })
            .unwrap();
        let (marked, plain, marker) = if root {
            (base, other, "root-badge")
        } else {
            (other, base, "sudo-badge")
        };
        let mut states = Vec::new();
        for width in [44., 33., 29., 25., 44.] {
            cx.simulate_window_resize(window, size(rem * width, px(570.)));
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let badge = win.find((marker, marked)).bounds();
                let status = |id| win.find(("tab-status", id)).bounds().size.width > rem;
                assert_eq!(badge.size.height, rem);
                states.push((status(marked), status(plain)));
            })
            .unwrap();
        }
        assert_eq!(states[0], (true, true));
        assert!(states.contains(&(false, true)), "{marker}: {states:?}");
        assert_eq!(states.last(), Some(&(true, true)));
        cx.update_window(window, |_, win, _| win.remove_window())
            .unwrap();
    }
}

#[gpui_kit::test]
async fn sudo_requires_confirmation_and_stays_with_its_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let mock = Mock {
        calls: attempts.clone(),
        prompt: false,
    };
    let (window, workspace, base) = setup(dir.path(), mock, false, cx).await;
    let live = cx.update(|cx| workspace.read(cx).files[&base].session.clone().unwrap());
    let regular = live.files.get().unwrap();
    for (button, count) in [("cancel", 0), ("ok", 1), ("ok", 2)] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let slot = &workspace.read(cx).files[&base];
            assert!(!slot.is_elevated(cx));
            assert!(win.try_find(("sudo-badge", base)).is_none());
            assert!(win.try_find(("root-badge", base)).is_none());
            assert!(matches!(
                Resume::capture(slot, cx),
                Some(Resume::Server { .. })
            ));
            win.click(("sftp-sudo", base), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(button, cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(attempts.load(Ordering::SeqCst), count);
        if count < 2 {
            cx.update_window(window, |_, _, cx| {
                let w = workspace.read(cx);
                assert_eq!(w.active, base);
                assert!(w.sudo_opening.is_empty());
                if count == 1 {
                    assert!(w.notice.is_some());
                }
            })
            .unwrap();
        }
    }
    let elevated = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let id = workspace.read(cx).active;
            assert!(win.find(("sudo-badge", id)).visible());
            workspace.update(cx, |w, cx| {
                let slot = &w.files[&id];
                assert!(slot.is_elevated(cx));
                assert_eq!(slot.pane.read(cx).folder().path, regular.path);
                assert!(Resume::capture(slot, cx).is_none());
                assert!(!w.files[&base].is_elevated(cx));
                assert!(!live.files.get().unwrap().source.is_elevated());
                w.create_tab(id, None, win, cx);
                assert!(w.files[&w.active].is_elevated(cx));
                assert!(Resume::capture(&w.files[&w.active], cx).is_none());
                id
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let duplicate = workspace.read(cx).active;
        assert!(win.find(("sudo-badge", duplicate)).visible());
        win.click(("sftp-sudo", duplicate), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            assert_eq!(w.active, base);
            assert!(w.files[&elevated].is_elevated(cx));
            w.close_tab(base, win, cx);
            w.toggle_sudo(elevated, win, cx);
            assert_eq!(w.active, elevated);
            assert!(!w.files[&elevated].is_elevated(cx));
            assert!(Arc::ptr_eq(
                &w.files[&elevated].pane.read(cx).folder().source,
                &regular.source
            ));
        })
    })
    .unwrap();
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[gpui_kit::test]
async fn sudo_password_is_single_use_and_cancellation_keeps_the_ordinary_tab(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let mock = Mock {
        calls: calls.clone(),
        prompt: true,
    };
    let (window, workspace, base) = setup(dir.path(), mock, false, cx).await;
    for (input, action, sent) in [
        ("cancelled", "cancel", 0),
        ("wrong", "ok", 1),
        ("valid", "ok", 2),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(("sftp-sudo", base), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("ok", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("sudo-password").focused(), Some(true));
            win.input(input, cx);
            win.click(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(calls.load(Ordering::SeqCst), sent);
        cx.update(|cx| {
            let w = workspace.read(cx);
            assert!(!w.files[&base].is_elevated(cx));
            assert!(w.sudo_opening.is_empty());
            assert_eq!(w.files[&w.active].is_elevated(cx), input == "valid");
            if input == "wrong" {
                let notice = w.notice.as_deref().unwrap();
                assert!(notice.contains(&itinavis::label("sudo.files_denied")));
                assert!(!notice.contains(input));
            }
        });
    }
}

struct IdleTerminal(async_channel::Receiver<Vec<u8>>);
impl itinavis_terminal::Session for IdleTerminal {
    fn output(&self) -> async_channel::Receiver<Vec<u8>> {
        self.0.clone()
    }
    fn send(&self, _: Vec<u8>) -> io::Result<()> {
        Ok(())
    }
    fn resize(&self, _: u16, _: u16) -> io::Result<()> {
        Ok(())
    }
    fn can_send(&self) -> bool {
        true
    }
    fn emulation(&self) -> itinavis_terminal::Emulation {
        Default::default()
    }
    fn exit_code(&self) -> Option<u32> {
        None
    }
}

#[gpui_kit::test]
async fn root_login_is_badged_without_changing_the_sftp_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let mock = Mock {
        calls: calls.clone(),
        prompt: false,
    };
    let (window, workspace, id) = setup(dir.path(), mock, true, cx).await;
    let (_tx, output) = async_channel::bounded(1);
    let shell = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(("root-badge", id)).visible());
            assert!(win.try_find(("sftp-sudo", id)).is_none());
            workspace.update(cx, |w, cx| {
                w.toggle_sudo(id, win, cx);
                let slot = &w.files[&id];
                assert!(!slot.is_elevated(cx));
                assert_eq!(slot.privilege_marker(cx), Some("ROOT"));
                assert!(matches!(
                    Resume::capture(slot, cx),
                    Some(Resume::Server { .. })
                ));
                let tab = w.install_channels(
                    id,
                    slot.session.clone().unwrap(),
                    slot.bookmarks.clone(),
                    Some(IdleTerminal(output)),
                    win,
                    cx,
                );
                w.select_tab(tab, win, cx);
                tab
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("root-badge", id)).visible());
        assert!(win.find(("root-badge", shell)).visible());
        workspace.update(cx, |w, cx| {
            w.expanded = true;
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("root-badge", shell)).visible());
    })
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
