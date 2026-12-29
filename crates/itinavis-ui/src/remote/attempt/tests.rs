use super::{Answer, Attempt, LoginEvent, Prompt, Request, Stage, Workspace, catalog, problem};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use itinavis_ssh::ConnectError;
use std::sync::Arc;

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 to create an isolated loopback fixture"]
fn live_ssh_channel_modes_and_folder() {
    use super::{AuthMethod, Mode, Opened};
    use std::{env, path::PathBuf};
    let workspace = PathBuf::from(env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(workspace.join("known_hosts").is_file());
    itinavis_config::set_workspace(workspace).unwrap();
    let profile = catalog::Profile {
        storage: None,
        id: 1,
        name: "Docker".into(),
        group: String::new(),
        favorite: false,
        host: env::var("ITINAVIS_TEST_SSH_HOST").unwrap(),
        port: env::var("ITINAVIS_TEST_SSH_PORT").unwrap().parse().unwrap(),
        user: env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
        private_key: String::new(),
        agent: None,
        prefs: catalog::Preferences::default(),
    };
    assert_eq!(profile.host, "127.0.0.1");
    let password = env::var("ITINAVIS_TEST_SSH_PASSWORD").unwrap();
    assert!(!password.is_empty());
    for mode in [None, Some(Mode::Files), Some(Mode::Both)] {
        let mut req = Request::from_profile(&profile, &catalog::Catalog::default(), 0);
        req.prefs.mode = mode;
        assert_eq!(req.tab_name(), "Docker");
        let mut unnamed = req.clone();
        unnamed.original.name.clear();
        assert_eq!(unnamed.tab_name(), req.title());
        req.method = AuthMethod::Password;
        req.options.password.clone_from(&password);
        if mode == Some(Mode::Both) {
            let port = std::net::TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port();
            req.prefs.forwards.push(itinavis_ssh::PortForward {
                enabled: true,
                remote: false,
                dynamic: false,
                listen_port: port,
                host: "127.0.0.1".into(),
                port: 2222,
            });
        }
        let (events, rx) = async_channel::unbounded();
        let result = Opened::connect(&mut req, events).unwrap();
        let terminal = mode != Some(Mode::Files);
        let files = mode.is_some();
        let stages: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| {
                if let LoginEvent::Stage(stage) = event {
                    Some(stage)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(stages.contains(&Stage::Terminal), terminal);
        assert_eq!(stages.contains(&Stage::Files), files);
        for rule in &req.prefs.forwards {
            use std::io::Read;
            assert!(stages.contains(&Stage::Forward(rule.listen_port)));
            let mut socket = std::net::TcpStream::connect(("127.0.0.1", rule.listen_port)).unwrap();
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut banner = [0; 8];
            socket.read_exact(&mut banner).unwrap();
            assert_eq!(&banner, b"SSH-2.0-");
        }
        assert_eq!(result.terminal.is_some(), terminal);
        assert_eq!(result.files.is_some(), files);
        if let Some(tty) = result.terminal {
            crate::terminal::assert_posix_directories(tty);
        }
        let location = result
            .files
            .unwrap_or_else(|| result.connection.unwrap().files().unwrap());
        assert!(location.source.list("/tmp".as_ref()).is_ok());
    }
}

#[gpui_kit::test]
async fn retry_overlay_keeps_the_disconnected_saved_session_on_restart(cx: &mut TestAppContext) {
    use crate::{
        remote::{Live, channels},
        tabs::Resume,
    };
    let (_temp, window, workspace, attempt) = login_tab(cx).await;
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            let closed = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let mut session =
                Live::for_test_connection("fixture", channels::terminal_location(), closed);
            Arc::get_mut(&mut session).unwrap().profile = attempt.read(cx).profile();
            let slot = w.files.get_mut(&w.active).unwrap();
            slot.session = Some(session);
            assert!(slot.attempt.is_some());
            w.save_layout(cx);
            assert!(w.restore_layout(false, win, cx));
            let slot = &w.files[&w.active];
            assert!(slot.attempt.is_none() && slot.session.is_none());
            assert!(matches!(
                slot.resume,
                Some(Resume::Server {
                    profile: Some(7),
                    files: true,
                    ..
                })
            ));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
async fn lost_session_reconnects_only_to_the_requested_pane(cx: &mut TestAppContext) {
    use crate::remote::{Live, channels};
    let (_temp, window, workspace, attempt) = login_tab(cx).await;
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            let mut req = attempt.read(cx).request.clone();
            let path = channels::terminal_location().at("/work".into());
            w.create_tab(w.active, Some(path.clone()), win, cx);
            let id = w.active;
            let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let slot = w.files.get_mut(&id).unwrap();
            slot.pinned = true;
            slot.session = Some(Live::for_test_connection("fixture", path, closed.clone()));
            let pane = slot.pane.entity_id();
            req.anchor = id;
            req.profile = Some(1);
            assert!(!w.resume_target(&mut req, Some(pane), cx));
            closed.store(true, std::sync::atomic::Ordering::Relaxed);
            if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Sftp) {
                return;
            }
            assert!(w.resume_target(&mut req, Some(pane), cx));
            assert_eq!(req.replace, Some(pane));
            assert_eq!(req.prefs.mode, Some(catalog::Mode::Files));
            assert_eq!(req.prefs.remote_dir.as_deref(), Some("/work"));
            assert!(w.restored_target_exists(&req, cx));
            req.profile = Some(99);
            assert!(!w.restored_target_exists(&req, cx));
        })
    })
    .unwrap();
}

#[gpui_kit::test]
async fn shared_sftp_transport_signals_loss_only_once(cx: &mut TestAppContext) {
    use crate::{
        remote::{Live, channels},
        transfer::SIGNAL_COUNT,
    };
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };
    let closed = Arc::new(AtomicBool::new(false));
    let folder = channels::terminal_location();
    let session = Live::for_test_connection("fixture", folder.clone(), closed.clone());
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            w.create_tab(0, Some(channels::terminal_location()), win, cx);
            assert_eq!(w.files.len(), 2);
            for slot in w.files.values_mut() {
                slot.session = Some(session.clone());
            }
            assert!(
                w.tab_hint_text(0, cx)
                    .contains(&itinavis::label("ssh.status.ready"))
            );
            w.watch_disconnect(&session, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let before = SIGNAL_COUNT.get();
    // A preference changed after login must apply to the existing session.
    cx.update(|cx| owner.update(cx, |w, _| w.settings.transfer.sound_disconnect = true));
    closed.store(true, Ordering::Relaxed);
    for _ in 0..3 {
        cx.background_executor.advance_clock(Duration::from_secs(3));
        cx.run_until_parked();
        assert_eq!(SIGNAL_COUNT.get(), before + 1);
    }
    cx.update(|cx| {
        let w = owner.read(cx);
        for id in w.files.keys() {
            let hint = w.tab_hint_text(*id, cx);
            assert!(
                hint.contains("SFTP")
                    && hint.contains(&itinavis::label("tabs.status.connection_lost"))
            );
        }
    });
}

// A worker thread waking the deterministic GPUI executor is a race. Hold the
// event channel open at the handshake for UI-only cancellation tests. Live SSH
// tests exercise the real transport independently.
#[derive(Default)]
pub(in crate::remote) struct PendingHandshake(
    std::cell::RefCell<Vec<async_channel::Sender<LoginEvent>>>,
);
impl gpui_kit::Global for PendingHandshake {}

#[derive(Default)]
pub(in crate::remote) struct PendingLookup(std::cell::RefCell<Vec<Lookup>>);
impl gpui_kit::Global for PendingLookup {}

struct Lookup {
    events: async_channel::Sender<LoginEvent>,
    done: async_channel::Sender<Result<super::Opened, ConnectError>>,
}

impl PendingLookup {
    pub(in crate::remote) fn fail(&self) {
        let lookup = self.0.borrow_mut().pop().unwrap();
        assert!(
            lookup
                .done
                .try_send(Err(
                    std::io::Error::from(std::io::ErrorKind::NotFound).into()
                ))
                .is_ok()
        );
    }

    pub(in crate::remote) fn resolve(&self) {
        let lookups = self.0.borrow();
        assert_eq!(lookups.len(), 1);
        lookups[0]
            .events
            .try_send(LoginEvent::Stage(Stage::Network))
            .unwrap();
    }

    pub(in crate::remote) fn check_cancelled(&self) {
        let mut lookups = self.0.borrow_mut();
        assert_eq!(lookups.len(), 1);
        assert!(lookups.pop().unwrap().events.is_closed());
    }
}

pub(super) fn pending_login(
    cx: &gpui_kit::App,
    sender: &async_channel::Sender<LoginEvent>,
    done: &async_channel::Sender<Result<super::Opened, ConnectError>>,
) -> bool {
    if let Some(pending) = cx.try_global::<PendingLookup>() {
        pending.0.borrow_mut().push(Lookup {
            events: sender.clone(),
            done: done.clone(),
        });
        return true;
    }
    let Some(pending) = cx.try_global::<PendingHandshake>() else {
        return false;
    };
    sender
        .try_send(LoginEvent::Stage(Stage::Handshake))
        .unwrap();
    pending.0.borrow_mut().push(sender.clone());
    true
}

fn loopback_profile(listener: &std::net::TcpListener) -> catalog::Profile {
    catalog::Profile {
        storage: None,
        id: 7,
        name: "Local fixture".into(),
        group: String::new(),
        favorite: false,
        host: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
        user: "test".into(),
        private_key: String::new(),
        agent: None,
        prefs: catalog::Preferences::default(),
    }
}

#[gpui_kit::test]
async fn batch_tabs_keep_request_order_and_only_failed_logins_retry(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(PendingHandshake::default()));
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            let requests = [7, 3, 5]
                .into_iter()
                .map(|id| {
                    let mut p = loopback_profile(&listener);
                    p.id = id;
                    let mut request =
                        Request::from_profile(&p, &catalog::Catalog::default(), w.active);
                    request.follow_previous = id != 7;
                    request
                })
                .collect();
            w.queue_connections(requests, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = owner.read(cx);
        let profiles: Vec<_> = w.groups[&0]
            .tabs
            .iter()
            .filter_map(|id| w.files[id].attempt.as_ref()?.read(cx).profile())
            .collect();
        assert_eq!(profiles, [7, 3, 5]);
    });
    let attempts = cx.update(|cx| {
        let w = owner.read(cx);
        w.groups[&0]
            .tabs
            .iter()
            .filter_map(|id| w.files[id].attempt.clone())
            .collect::<Vec<_>>()
    });
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            w.settings.show_tabs = true;
            w.select_tab(attempts[0].read(cx).id, win, cx);
        });
        for i in [0, 2] {
            attempts[i].update(cx, |a, cx| {
                a.problem = Some("ssh.connection_error");
                a.notify(cx);
            });
        }
        win.render_frame(cx);
        let last = attempts[2].read(cx).id;
        win.click_with_modifiers(
            ("tab", last),
            gpui_kit::Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        win.render_frame(cx);
        win.click(("tab-reconnect", last), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let channels = cx.global::<PendingHandshake>().0.borrow();
        assert_eq!(channels.len(), 5);
        assert!(channels[0].is_closed() && channels[2].is_closed());
        assert!(!channels[1].is_closed());
        assert!(attempts.iter().all(|a| a.read(cx).problem.is_none()));
    });
}

#[gpui_kit::test]
async fn empty_window_opens_only_available_channels_and_cancels_cleanly(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(PendingHandshake::default()));
    use super::{Mode, SshChannels};
    use itinavis_plugins::{Plugin, enabled};
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
            })
        })
        .await
        .unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut profile = loopback_profile(&listener);
    profile.prefs.mode = Some(Mode::Both);
    cx.update_window(window, |_, win, cx| {
        let attempt = owner.update(cx, |w, cx| {
            assert!(w.files.is_empty());
            let request = Request::from_profile(&profile, &catalog::Catalog::default(), w.active);
            w.queue_connections(vec![request], win, cx);
            if !SshChannels::current().any() {
                assert!(w.files.is_empty() && w.groups.is_empty());
                assert_eq!(w.notice, Some(itinavis::label("plugins.unavailable")));
                return None;
            }
            assert_eq!(w.files.len(), 1);
            Some(w.files[&w.active].attempt.clone().unwrap())
        });
        if let Some(attempt) = attempt {
            attempt.update(cx, |a, cx| {
                assert_eq!(
                    a.request.prefs.mode,
                    SshChannels::current().resolve(Some(Mode::Both))
                );
                assert_eq!(a.request.original.prefs.mode, Some(Mode::Both));
                a.cancel(win, cx);
            });
            let w = owner.read(cx);
            assert_eq!(w.files.len(), usize::from(enabled(Plugin::Files)));
            assert_eq!(w.groups.len(), w.files.len());
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn restored_connect_button_targets_only_the_requested_saved_tab(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(PendingHandshake::default()));
    use crate::{
        remote::{Destination, channels},
        settings,
        tabs::Resume,
        view::WorkMode,
    };
    use gpui_kit::{
        component::{ActiveTheme, WindowExt},
        px, size,
    };
    let temp = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut catalog = catalog::Catalog::default();
    catalog.profiles.push(loopback_profile(&listener));
    let path = settings::config_file("ssh-profiles.json").unwrap();
    settings::write_json(&path, &catalog).unwrap();
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(760.), px(480.)));
    let (tabs, count) = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                for files in [false, true] {
                    w.create_tab(0, Some(channels::terminal_location()), win, cx);
                    let slot = w.files.get_mut(&w.active).unwrap();
                    slot.pinned = true;
                    slot.resume = Some(Resume::Server {
                        profile: Some(7),
                        files,
                        terminal: !files,
                        folder: files.then(|| "/home/demo".into()),
                        caption: None,
                        plugin: None,
                    });
                }
                w.settings.restore_layout = true;
                w.settings.ask_at_start = false;
                w.save_layout(cx);
                assert!(w.restore_layout(false, win, cx));
                w.settings.startup.mode = WorkMode::Both;
                let tabs: Vec<_> = w
                    .files
                    .iter()
                    .filter_map(|(&id, slot)| {
                        let Resume::Server { files, .. } = slot.resume.as_ref()? else {
                            return None;
                        };
                        Some((id, *files))
                    })
                    .collect();
                assert_eq!(tabs.len(), 2);
                (tabs, w.files.len())
            })
        })
        .unwrap();
    cx.run_until_parked();
    for (id, files) in tabs {
        let provider = if files {
            itinavis_plugins::Plugin::Sftp
        } else {
            itinavis_plugins::Plugin::Ssh
        };
        let blocked = !itinavis_plugins::enabled(provider);
        cx.update_window(window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                assert!(
                    w.files
                        .values()
                        .all(|slot| slot.attempt.is_none() && slot.session.is_none())
                );
                w.select_tab(id, win, cx);
                let hint = w.tab_hint_text(id, cx);
                assert!(hint.contains(if files { "SFTP" } else { "SSH" }));
                assert!(hint.contains(&itinavis::label("snapshot.offline")));
            });
            win.render_frame(cx);
            let badge = win.find(("tab-status", id));
            assert!(badge.visible());
            let center = badge.bounds().scale(win.scale_factor()).center();
            let red = cx
                .theme()
                .danger
                .opacity(if cx.theme().is_dark() { 0.13 } else { 0.09 });
            assert!(
                win.painted_quads()
                    .iter()
                    .any(|q| q.bounds.contains(&center) && q.background.as_solid() == Some(red))
            );
            if blocked {
                assert!(win.find(("snapshot-plugin", id)).visible());
                assert!(win.try_find(("snapshot-connect", id)).is_none());
                let slot = &owner.read(cx).files[&id];
                assert_eq!(slot.resume.as_ref().unwrap().blocker(), Some(provider.id()));
                owner.update(cx, |w, cx| w.connect_restored_tab(id, win, cx));
                return;
            }
            win.click(("snapshot-connect", id), cx);
            assert!(
                owner
                    .read(cx)
                    .tab_hint_text(id, cx)
                    .contains(&itinavis::label("ssh.connecting"))
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
            let w = owner.read(cx);
            assert_eq!(w.active, id);
            assert_eq!(w.files.len(), count);
            let slot = &w.files[&id];
            if blocked {
                assert!(!w.connecting && w.server_queue.is_empty());
                assert!(slot.resume_state.get().is_none() && slot.attempt.is_none());
                return;
            }
            let attempt = slot.attempt.as_ref().unwrap().read(cx);
            assert!(matches!(attempt.stage, Stage::Handshake));
            assert!(attempt.replacing);
            assert!(
                w.tab_hint_text(id, cx)
                    .contains(&itinavis::label("ssh.connecting"))
            );
            let req = &attempt.request;
            assert_eq!(req.profile, Some(7));
            assert_eq!(req.anchor, id);
            assert_eq!(req.replace, Some(slot.pane.entity_id()));
            assert!(req.target == Destination::Active);
            let mode = if files {
                catalog::Mode::Files
            } else {
                catalog::Mode::Terminal
            };
            assert_eq!(req.prefs.mode, Some(mode));
            if files {
                assert_eq!(req.prefs.remote_dir.as_deref(), Some("/home/demo"));
            }
            win.click("ssh-cancel", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let slot = &owner.read(cx).files[&id];
            assert!(slot.attempt.is_none() && slot.pinned && slot.resume.is_some());
            if !blocked {
                assert!(
                    cx.global::<PendingHandshake>()
                        .0
                        .borrow()
                        .last()
                        .unwrap()
                        .is_closed()
                );
            }
        });
    }
}

#[gpui_kit::test]
async fn startup_reuses_pinned_sftp_tab_and_keeps_remote_folder(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(PendingHandshake::default()));
    use crate::{
        remote::{Destination, channels, saved_sftp_path},
        tabs::Resume,
        view::WorkMode,
    };
    use gpui_kit::component::WindowExt;
    let temp = tempfile::tempdir().unwrap();
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let profile = loopback_profile(&listener);
    assert!(saved_sftp_path("/home/demo".as_ref()).is_some());
    assert_eq!(
        saved_sftp_path(&std::path::Path::new("/home").join("demo"))
            .unwrap()
            .to_str(),
        Some("/home/demo")
    );
    for path in [
        "https://example.invalid",
        "/folder?token=test",
        "/../etc",
        "//server/file",
        "C:/folder",
    ] {
        assert!(saved_sftp_path(path.as_ref()).is_none());
    }
    let before = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                w.create_tab(0, Some(channels::terminal_location()), win, cx);
                let id = w.active;
                let slot = w.files.get_mut(&id).unwrap();
                slot.pinned = true;
                slot.resume = Some(Resume::Server {
                    profile: Some(7),
                    files: true,
                    terminal: false,
                    folder: Some("/home/demo".into()),
                    caption: None,
                    plugin: None,
                });
                w.select_tab(0, win, cx);
                w.settings.startup.mode = WorkMode::Both;
                let mut req =
                    Request::from_profile(&profile, &catalog::Catalog::default(), w.active);
                if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Sftp) {
                    assert!(!w.resume_target(&mut req, None, cx));
                    assert!(w.files[&id].resume.is_some() && w.files[&id].attempt.is_none());
                    return None;
                }
                assert!(w.resume_target(&mut req, None, cx));
                assert!(req.target == Destination::Active);
                assert_eq!(req.anchor, id);
                assert_eq!(req.prefs.mode, Some(catalog::Mode::Both));
                assert_eq!(req.prefs.remote_dir.as_deref(), Some("/home/demo"));
                let n = w.files.len();
                w.queue_connections(vec![req], win, cx);
                assert_eq!(w.active, id);
                assert!(w.files[&id].attempt.is_some());
                Some((id, n))
            })
        })
        .unwrap();
    let Some(before) = before else { return };
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        win.click("ssh-cancel", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = w.read(cx);
        assert_eq!(w.files.len(), before.1);
        let slot = &w.files[&before.0];
        assert!(slot.attempt.is_none() && slot.pinned && slot.resume.is_some());
    });
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| w.open_saved_profile(987654, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(w.read(cx).notice.is_some());
    })
    .unwrap();
}

#[test]
fn login_errors_remain_distinguishable() {
    assert_eq!(
        problem(&ConnectError::Authentication, Stage::Key),
        "ssh.error.rejected_key"
    );
    assert_eq!(
        problem(&ConnectError::Authentication, Stage::Password),
        "ssh.error.rejected_password"
    );
    assert_eq!(
        problem(&ConnectError::UnlockKey, Stage::Key),
        "ssh.error.unlock"
    );
    assert_eq!(
        problem(&ConnectError::ChangedKey("test".into()), Stage::HostKey),
        "ssh.host_key.changed"
    );
    assert_eq!(
        problem(&ConnectError::Rejected("PTY".into()), Stage::Terminal),
        "ssh.error.pty"
    );
    assert_eq!(
        problem(
            &ConnectError::Io(std::io::ErrorKind::ConnectionRefused.into()),
            Stage::Network
        ),
        "ssh.error.refused"
    );
}

async fn login_tab(
    cx: &mut TestAppContext,
) -> (
    tempfile::TempDir,
    gpui_kit::AnyWindowHandle,
    gpui_kit::Entity<Workspace>,
    gpui_kit::Entity<Attempt>,
) {
    let temp = tempfile::tempdir().unwrap();
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let attempt = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                let profile = catalog::Profile {
                    storage: None,
                    id: 7,
                    name: "Example server".into(),
                    group: String::new(),
                    favorite: false,
                    host: "example.invalid".into(),
                    port: 22,
                    user: "test".into(),
                    private_key: String::new(),
                    agent: None,
                    prefs: catalog::Preferences::default(),
                };
                let req = Request::from_profile(&profile, &catalog::Catalog::default(), w.active);
                let owner = cx.weak_entity();
                let a = cx.new(|cx| Attempt::idle(owner, w.active, req, true, win, cx));
                w.files.get_mut(&w.active).unwrap().attempt = Some(a.clone());
                cx.notify();
                a
            })
        })
        .unwrap();
    (temp, window, w, attempt)
}

#[gpui_kit::test]
async fn shared_key_scope_survives_a_different_host_user_and_path(cx: &mut TestAppContext) {
    use super::{AuthMethod, Lifetime, LoginKey};
    let (_temp, window, _workspace, attempt) = login_tab(cx).await;
    let ask = |id: [u8; 32], path: &str, cx: &mut TestAppContext| {
        let (send, recv) = async_channel::bounded(1);
        cx.update_window(window, |_, win, cx| {
            attempt.update(cx, |a, cx| {
                a.event(LoginEvent::EncryptedKey(id), true, win, cx);
                a.event(
                    LoginEvent::Prompt(
                        Prompt::Passphrase {
                            path: path.into(),
                            fingerprint: Some("SHA256:test".into()),
                        },
                        send,
                    ),
                    true,
                    win,
                    cx,
                );
                assert!(a.question().is_none());
            })
        })
        .unwrap();
        cx.run_until_parked();
        recv
    };
    let id = [34; 32];
    let first = ask(id, "first", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(attempt.read(cx).scope == Lifetime::Once);
        if Lifetime::Protected.is_supported() {
            win.click("ssh.prompt.protected", cx);
            assert!(attempt.read(cx).scope == Lifetime::Protected);
        }
        win.click("ssh.prompt.once", cx);
        assert!(attempt.read(cx).scope == Lifetime::Once);
        win.click("ssh.prompt.process", cx);
        assert!(attempt.read(cx).scope == Lifetime::Process);
        win.input("test passphrase", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(matches!(first.try_recv(),Ok(Answer::Secret(s)) if *s=="test passphrase"));
    let binding = cx.update(|cx| {
        attempt.update(cx, |a, _| {
            let verified = a.secret.take().unwrap();
            assert!(verified.scope == Lifetime::Process);
            assert!(LoginKey::identity(id).load().is_none());
            let binding = verified
                .persist(
                    &a.request,
                    &AuthMethod::Key("first".into()),
                    a.identity.take(),
                    None,
                )
                .unwrap();
            a.request.profile = Some(8);
            a.request.options.host = "second.invalid".into();
            a.request.options.user = "other".into();
            binding
        })
    });
    let second = ask(id, "copy", cx);
    assert!(matches!(second.try_recv(),Ok(Answer::Secret(s)) if *s=="test passphrase"));
    let rotated = ask([35; 32], "copy", cx);
    assert!(rotated.is_empty());
    cx.update(|cx| assert!(attempt.read(cx).question().is_some()));
    binding.forget_process().unwrap();
    assert!(binding.load().is_none());
}

#[gpui_kit::test]
async fn login_prompt_uses_file_tab_shortcuts_without_submitting_input(cx: &mut TestAppContext) {
    let (_temp, window, workspace, attempt) = login_tab(cx).await;
    let (send, recv) = async_channel::bounded(1);
    let (login, next, previous) = cx
        .update_window(window, |_, win, cx| {
            crate::bind_keys(cx);
            let tabs = workspace.update(cx, |w, cx| {
                let login = w.active;
                let folder = w.active_pane(cx).folder().clone();
                w.create_tab(login, Some(folder.clone()), win, cx);
                let next = w.active;
                w.create_tab(next, Some(folder), win, cx);
                let previous = w.active;
                w.select_tab(login, win, cx);
                (login, next, previous)
            });
            attempt.update(cx, |a, cx| {
                a.event(LoginEvent::Stage(Stage::Password), false, win, cx);
                a.event(
                    LoginEvent::Prompt(
                        Prompt::Password {
                            key_rejected: false,
                            second_factor: false,
                        },
                        send,
                    ),
                    false,
                    win,
                    cx,
                );
            });
            tabs
        })
        .unwrap();
    cx.run_until_parked();
    for (key, expected) in [("ctrl-tab", next), ("ctrl-shift-tab", previous)] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(("ssh-answer", 0usize), cx);
            if key == "ctrl-tab" {
                win.input("abc", cx);
            }
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(recv.is_empty());
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                assert_eq!(w.active, expected, "{key}");
                w.select_tab(login, win, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("ssh-answer", 0usize), cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let Answer::Secret(secret) = recv.try_recv().unwrap() else {
        panic!("missing password")
    };
    assert_eq!(&**secret, "abc");
}

#[gpui_kit::test]
async fn login_prompt_is_local_to_tab_and_does_not_expose_secret(cx: &mut TestAppContext) {
    let (_temp, window, w, attempt) = login_tab(cx).await;
    let (send, recv) = async_channel::bounded(1);
    cx.update_window(window, |_, win, cx| {
        attempt.update(cx, |a, cx| {
            a.event(LoginEvent::Stage(Stage::Password), false, win, cx);
            a.event(
                LoginEvent::Prompt(
                    Prompt::Password {
                        key_rejected: true,
                        second_factor: false,
                    },
                    send,
                ),
                false,
                win,
                cx,
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("ssh-login").visible());
        let owner = w.read(cx);
        assert!(
            owner
                .tab_hint_text(owner.active, cx)
                .contains(&itinavis::label("ssh.prompt.needs_reply"))
        );
        assert!(!attempt.read(cx).title().contains("credential"));
        win.click(("ssh-answer", 0usize), cx);
        win.input("credential", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let Answer::Secret(secret) = recv.try_recv().unwrap() else {
        panic!("missing password")
    };
    assert_eq!(&**secret, "credential");
    cx.update_window(window, |_, win, cx| {
        attempt.update(cx, |a, cx| {
            assert!(a.pending.is_none());
            assert!(a.request.options.password.is_empty());
            assert!(!a.title().contains("credential"));
            a.problem = Some("ssh.error.rejected_password");
            a.notify(cx);
        });
        win.render_frame(cx);
        assert!(win.find("ssh-error").visible());
        let owner = w.read(cx);
        let hint = owner.tab_hint_text(owner.active, cx);
        assert_eq!(
            hint.matches(&itinavis::label("tabs.status.connection_failed"))
                .count(),
            1
        );
        assert!(!hint.contains("credential"));
        assert!(win.find("ssh-retry").visible());
        win.click("ssh-cancel", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = w.read(cx);
        assert!(w.files[&w.active].attempt.is_none());
        assert!(w.files[&w.active].session.is_none());
    });
}

#[gpui_kit::test]
async fn retry_chooses_a_file_without_discarding_the_failed_login_on_cancel(
    cx: &mut TestAppContext,
) {
    use super::AuthMethod;
    // Keep retry pending while the UI checks the new key and cancels. A real
    // login thread can otherwise wake the test scheduler after teardown.
    cx.update(|cx| cx.set_global(PendingHandshake::default()));
    let (temp, window, _w, attempt) = login_tab(cx).await;
    cx.update_window(window, |_, win, cx| {
        attempt.update(cx, |a, cx| {
            a.request.method = AuthMethod::Password;
            a.problem = Some("ssh.error.rejected_password");
            a.notify(cx);
        });
        win.render_frame(cx);
        assert!(win.try_find("ssh-new-key").is_none());
        assert!(win.find("ssh-use-saved-key").visible());
        win.click("ssh-use-key", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        let a = attempt.read(cx);
        assert_eq!(a.problem, Some("ssh.error.rejected_password"));
        assert_eq!(a.request.method, AuthMethod::Password);
        assert!(a.worker.is_none());
        win.click("ssh-use-key", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![temp.path().join("id_ed25519.pub")]));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("ssh-retry-error").visible());
        let a = attempt.read(cx);
        assert_eq!(a.problem, Some("ssh.error.rejected_password"));
        assert_eq!(a.retry_error, Some("ssh.credentials.public_key_file"));
        assert!(a.worker.is_none());
        win.click("ssh-use-key", cx);
    })
    .unwrap();
    let selected = temp.path().join("ключ для теста");
    cx.simulate_path_prompt_response(|_| Some(vec![selected.clone()]));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        let a = attempt.read(cx);
        assert_eq!(a.request.method, AuthMethod::Key(selected));
        assert!(a.retry_error.is_none());
        assert!(a.worker.is_some());
        win.render_frame(cx);
        win.click("ssh-cancel", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn retry_groups_follow_server_methods_and_ignore_stale_file_choices(cx: &mut TestAppContext) {
    let (temp, window, _w, attempt) = login_tab(cx).await;
    cx.update_window(window, |_, win, cx| {
        attempt.update(cx, |a, cx| {
            a.problem = Some("ssh.error.rejected_password");
            a.event(
                LoginEvent::Methods {
                    password: true,
                    key: false,
                    interactive: true,
                },
                false,
                win,
                cx,
            );
        });
        win.render_frame(cx);
        assert!(win.try_find("ssh-use-key").is_none());
        assert!(win.try_find("ssh_agent").is_none());
        assert!(win.find("ssh_only_password").visible());
        assert!(win.find("ssh_interactive").visible());
        attempt.update(cx, |a, cx| {
            a.event(
                LoginEvent::Methods {
                    password: false,
                    key: true,
                    interactive: false,
                },
                false,
                win,
                cx,
            );
        });
        win.render_frame(cx);
        assert!(win.try_find("ssh_only_password").is_none());
        assert!(win.try_find("ssh_interactive").is_none());
        assert!(win.find("ssh_agent").visible());
        assert_eq!(win.try_find("ssh_pageant").is_some(), cfg!(windows));
        win.click("ssh-use-key", cx);
        attempt.update(cx, |a, cx| {
            a.problem = Some("ssh.host_key.changed");
            a.notify(cx);
        });
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![temp.path().join("unused")]));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("ssh-use-key").is_none());
        assert!(win.try_find("ssh-remember-method").is_none());
        assert!(win.try_find("ssh.authentication.auto").is_none());
        let a = attempt.read(cx);
        assert!(a.worker.is_none());
        assert_eq!(a.problem, Some("ssh.host_key.changed"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn saved_key_uses_its_opaque_identity_without_a_file_dialog(cx: &mut TestAppContext) {
    use super::{AuthMethod, SavedKeys};
    use gpui_kit::SharedString;
    let (_temp, window, _w, attempt) = login_tab(cx).await;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let id = format!("{}SHA256:fixture", itinavis_ssh::MANAGED_PREFIX);
    cx.update_window(window, |_, win, cx| {
        attempt.update(cx, |a, cx| {
            a.request.options.host = "127.0.0.1".into();
            a.request.options.port = listener.local_addr().unwrap().port();
            a.problem = Some("ssh.error.key");
            a.saved_keys = SavedKeys::Open(Ok(vec![(id.clone().into(), "Test key".into())]));
            a.notify(cx);
        });
        win.render_frame(cx);
        win.click(SharedString::from(id.clone()), cx);
        let a = attempt.read(cx);
        assert_eq!(a.request.method, AuthMethod::Key(id.into()));
        assert!(matches!(a.saved_keys, SavedKeys::Closed));
        win.render_frame(cx);
        win.click("ssh-cancel", cx);
    })
    .unwrap();
    assert!(!cx.did_prompt_for_paths());
}

#[gpui_kit::test]
async fn transport_failures_only_offer_endpoint_actions(cx: &mut TestAppContext) {
    let (_temp, window, _w, attempt) = login_tab(cx).await;
    for (stage, error) in [
        (
            Stage::Resolve,
            ConnectError::Io(std::io::ErrorKind::NotFound.into()),
        ),
        (
            Stage::Network,
            ConnectError::Io(std::io::ErrorKind::ConnectionRefused.into()),
        ),
        (
            Stage::Gateway,
            ConnectError::Io(std::io::ErrorKind::TimedOut.into()),
        ),
        (
            Stage::Handshake,
            ConnectError::Io(std::io::ErrorKind::UnexpectedEof.into()),
        ),
        (
            Stage::HostKey,
            ConnectError::Io(std::io::ErrorKind::PermissionDenied.into()),
        ),
        // A transport failure can also occur after the server offered password login.
        (
            Stage::Password,
            ConnectError::Io(std::io::ErrorKind::ConnectionReset.into()),
        ),
        (Stage::Forward(8080), ConnectError::LocalForward(8080)),
        (Stage::Terminal, ConnectError::Rejected("PTY".into())),
        (Stage::Files, ConnectError::Rejected("SFTP".into())),
    ] {
        cx.update_window(window, |_, win, cx| {
            attempt.update(cx, |a, cx| {
                a.stage = stage;
                a.previous = Some(super::LoginKey::new(7, &a.request.options, None, None));
                a.set_problem(&error);
                a.notify(cx);
            });
            win.render_frame(cx);
            for id in ["ssh-error", "ssh-retry", "ssh-edit", "ssh-copy-error"] {
                assert!(win.find(id).visible(), "{stage:?} {id}");
            }
            for id in [
                "ssh-new-user",
                "ssh_agent",
                "ssh_only_password",
                "ssh-use-key",
                "ssh-remember-method",
                "ssh.authentication.auto",
                "ssh-forget",
            ] {
                assert!(win.try_find(id).is_none(), "{stage:?} {id}");
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn unsafe_host_rotation_explains_the_block_but_cannot_be_approved(cx: &mut TestAppContext) {
    use itinavis_ssh::RotationBlock;
    let (_temp, window, _w, attempt) = login_tab(cx).await;
    for reason in [
        RotationBlock::Hashed,
        RotationBlock::Aliases,
        RotationBlock::Ambiguous,
        RotationBlock::NonRegular,
        RotationBlock::FileChanged,
        RotationBlock::StaleConfirmation,
        RotationBlock::Storage,
    ] {
        cx.update_window(window, |_, win, cx| {
            attempt.update(cx, |a, cx| {
                a.stage = Stage::HostKey;
                a.set_problem(&ConnectError::BlockedRotation {
                    fingerprint: "SHA256:fixture".into(),
                    reason,
                });
                a.notify(cx);
            });
            win.render_frame(cx);
            assert!(win.find("ssh-host-block").visible());
            assert!(win.find("ssh-copy-fingerprint").visible());
            for id in [
                "ssh-trust",
                "ssh-replace-host",
                "ssh-use-key",
                "ssh-remember-method",
            ] {
                assert!(win.try_find(id).is_none(), "{reason:?} {id}");
            }
            win.click("ssh-copy-error", cx);
            let report = cx.read_from_clipboard().unwrap().text().unwrap();
            assert!(report.contains("SHA256:fixture"));
            assert!(report.contains(&itinavis::label(
                attempt.read(cx).blocked_key.as_ref().unwrap().reason
            )));
            attempt.update(cx, |a, _| {
                a.phase_reset();
                assert!(a.blocked_key.is_none());
            });
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn rotation_needs_separate_consent_bound_to_both_keys(cx: &mut TestAppContext) {
    let (_temp, window, _w, attempt) = login_tab(cx).await;
    let (send, recv) = async_channel::bounded(1);
    cx.update_window(window, |_, win, cx| {
        attempt.update(cx, |a, cx| {
            a.event(
                LoginEvent::Prompt(
                    Prompt::ReplaceHost {
                        previous: "ssh-ed25519 SHA256:old".into(),
                        algorithm: "ssh-ed25519".into(),
                        fingerprint: "SHA256:new".into(),
                    },
                    send,
                ),
                false,
                win,
                cx,
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("ssh-trust").is_none());
        assert_eq!(win.find("ssh-replace-host").disabled(), Some(true));
        win.press("enter", cx);
        assert!(recv.is_empty());
        win.click("ssh-host-verified", cx);
        win.render_frame(cx);
        win.click("ssh-replace-host", cx);
    })
    .unwrap();
    assert!(
        matches!(recv.try_recv(),Ok(Answer::ReplaceHost{previous,fingerprint}) if previous=="ssh-ed25519 SHA256:old" && fingerprint=="SHA256:new")
    );
}

#[gpui_kit::test]
async fn storage_badge_tracks_the_listing_and_preserves_the_protocol_after_rename(
    cx: &mut TestAppContext,
) {
    use crate::remote::{Opened, Storage};
    let (temp, window, workspace, attempt) = login_tab(cx).await;
    for (name, status) in [
        ("missing", "tabs.status.folder_failed"),
        ("available", "tabs.status.folder_loaded"),
    ] {
        let path = temp.path().join(name);
        if name == "available" {
            std::fs::create_dir(&path).unwrap();
        }
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                let mut req = attempt.read(cx).request.clone();
                req.storage = Some(Storage::Ftp {
                    url: "ftps://example.invalid/".into(),
                    user: String::new(),
                });
                let opened = Opened {
                    connection: None,
                    files: Some(Location {
                        source: Arc::new(LocalFiles),
                        path,
                    }),
                    terminal: None,
                    diagnostics: Default::default(),
                };
                w.install_session(w.active, req, opened, win, cx);
                w.files.get_mut(&w.active).unwrap().title = Some("SSH".into());
                assert!(
                    w.tab_hint_text(w.active, cx)
                        .contains(&itinavis::label("tabs.status.loading_folder"))
                );
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let w = workspace.read(cx);
            let slot = &w.files[&w.active];
            let hint = w.tab_hint_text(w.active, cx);
            assert!(hint.lines().next().unwrap().contains("FTPS"), "{hint}");
            assert!(hint.contains(&itinavis::label(status)), "{hint}");
            assert!(
                slot.session
                    .as_ref()
                    .unwrap()
                    .status(slot.pane.read(cx))
                    .contains(&itinavis::label(status))
            );
        });
    }
}

#[gpui_kit::test]
async fn restored_ftp_prompts_before_connecting_and_rechecks_the_tab(cx: &mut TestAppContext) {
    use crate::{
        remote::{Login, Storage, channels},
        settings,
        tabs::Resume,
    };
    use gpui_kit::component::WindowExt;
    let temp = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut profile = loopback_profile(&listener);
    profile.storage = Some(Storage::Ftp {
        url: format!("ftp://{}/", listener.local_addr().unwrap()),
        user: "fixture".into(),
    });
    let mut data = catalog::Catalog::default();
    data.profiles.push(profile);
    settings::write_json(&settings::config_file("ssh-profiles.json").unwrap(), &data).unwrap();
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let id = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                w.files.get_mut(&w.active).unwrap().resume = Some(Resume::Server {
                    profile: Some(7),
                    files: true,
                    terminal: false,
                    folder: None,
                    caption: None,
                    plugin: None,
                });
                w.save_layout(cx);
                assert!(w.restore_layout(false, win, cx));
                w.active
            })
        })
        .unwrap();
    cx.run_until_parked();
    if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Ftp) {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(("snapshot-plugin", id)).visible());
            assert!(win.try_find(("snapshot-connect", id)).is_none());
            let slot = &owner.read(cx).files[&id];
            assert_eq!(slot.resume.as_ref().unwrap().blocker(), Some("ftp"));
            owner.update(cx, |w, cx| w.connect_restored_tab(id, win, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            assert!(!win.has_active_dialog(cx));
            let slot = &owner.read(cx).files[&id];
            assert!(slot.resume_state.get().is_none() && slot.attempt.is_none());
        })
        .unwrap();
        return;
    }
    for cancel in [true, false] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
            let hint = owner.read(cx).tab_hint_text(id, cx);
            assert!(hint.contains("FTP") && hint.contains(&itinavis::label("snapshot.offline")));
            win.click(("snapshot-connect", id), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            assert!(win.find("ssh.password").visible());
            let w = owner.read(cx);
            assert!(
                w.tab_hint_text(id, cx)
                    .contains(&itinavis::label("ssh.prompt.needs_reply"))
            );
            assert_eq!(w.files.len(), 1);
            assert!(w.files[&id].attempt.is_none() && w.files[&id].session.is_none());
            if cancel {
                win.click("cancel", cx);
            } else {
                // Hold the queue so that this test never opens a connection.
                owner.update(cx, |w, _| w.connecting = true);
                win.click("ssh.password", cx);
                win.input("fixture-only", cx);
                win.click("ok", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        assert!(!win.has_active_dialog(cx));
        owner.update(cx, |w, cx| {
            let req = w.server_queue.front().unwrap();
            assert_eq!(req.anchor, id);
            assert_eq!(req.replace, Some(w.files[&id].pane.entity_id()));
            assert!(matches!(&req.credentials, Some(Login::Web(password)) if password.as_str() == "fixture-only"));
            assert!(w.restored_target_exists(req, cx));
            let resume = w.files[&id].resume.clone();
            // Reusing the tab number for the same profile must not reuse the login.
            w.add_files(id, channels::terminal_location(), win, cx);
            w.files.get_mut(&id).unwrap().resume = resume;
            w.next_connection(win, cx);
            assert!(w.server_queue.is_empty() && !w.connecting);
            assert_eq!(w.files.len(), 1);
            assert!(w.files[&id].attempt.is_none());
        });
    }).unwrap();
}
