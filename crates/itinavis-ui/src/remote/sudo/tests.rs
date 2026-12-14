use super::{ConnectError, Live, Preferences, Workspace, channels::Channels};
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

struct Mock(Arc<AtomicUsize>);

impl Channels for Mock {
    fn terminal(&self, _: &Preferences) -> Result<itinavis_ssh::Terminal, ConnectError> {
        panic!("no terminal is involved")
    }
    fn files(&self) -> Result<Location, ConnectError> {
        panic!("the ordinary file channel already exists")
    }
    fn sudo_files(&self) -> Result<Location, ConnectError> {
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(ConnectError::SudoUnavailable);
        }
        Ok(Location {
            source: Arc::new(Remote(true)),
            path: "/root".into(),
        })
    }
}

#[gpui_kit::test]
async fn sudo_requires_confirmation_and_stays_with_its_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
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
    let attempts = Arc::new(AtomicUsize::new(0));
    let regular = Location {
        source: Arc::new(Remote(false)),
        path: "/srv/data".into(),
    };
    let live = Arc::new(Live {
        title: "root@example.test:22".into(),
        profile: Some(1),
        files: OnceLock::from(regular.clone()),
        connection: Some(Box::new(Mock(attempts.clone()))),
        prefs: Preferences::default(),
        diagnostics: Default::default(),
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
    for (button, count) in [("cancel", 0), ("ok", 1), ("ok", 2)] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let slot = &workspace.read(cx).files[&base];
            assert!(!slot.is_elevated(cx));
            assert!(win.try_find(("sudo-badge", base)).is_none());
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
