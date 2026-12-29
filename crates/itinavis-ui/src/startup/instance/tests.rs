use super::{Instance, Open, config_file};
use crate::{Settings, Workspace};
use gpui_kit::{AppContext, TestAppContext};
use itinavis_files::{LocalFiles, Location};
use std::{fs, sync::Arc};

#[test]
fn one_writer_per_profile_and_stale_address_recovery() {
    let temp = tempfile::tempdir().unwrap();
    let address = temp.path().join("a").join("window");
    let other = temp.path().join("b").join("window");
    let owner = Instance::acquire(address.clone(), Some(Open::Empty))
        .unwrap()
        .unwrap();
    let second = Instance::acquire(other.clone(), Some(Open::Empty))
        .unwrap()
        .unwrap();
    let folder = temp.path().join("Данные 中文");
    for request in [Open::Empty, Open::Folder(folder.clone()), Open::Server(99)] {
        assert!(
            Instance::acquire(address.clone(), Some(request))
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(owner.receiver.try_recv().unwrap(), Open::Empty);
    assert_eq!(owner.receiver.try_recv().unwrap(), Open::Folder(folder));
    assert_eq!(owner.receiver.try_recv().unwrap(), Open::Server(99));
    assert!(owner.receiver.is_empty() && second.receiver.is_empty());
    assert!(
        Instance::acquire(other, Some(Open::Empty))
            .unwrap()
            .is_none()
    );
    assert_eq!(second.receiver.try_recv().unwrap(), Open::Empty);
    let previous = fs::read(&address).unwrap();
    drop(owner);
    fs::write(&address, previous).unwrap();
    assert!(
        Instance::acquire(address, Some(Open::Empty))
            .unwrap()
            .is_some()
    );
}

#[gpui_kit::test]
fn shutdown_releases_the_profile_and_removes_the_socket(cx: &mut TestAppContext) {
    let address = config_file("itinavis-window").unwrap();
    let instance = Instance::acquire(address.clone(), None).unwrap().unwrap();
    let directory = instance.directory.path().to_owned();
    cx.update(|cx| instance.listen(cx));

    cx.quit();

    assert!(!address.try_exists().unwrap());
    assert!(!directory.try_exists().unwrap());
    assert!(Instance::acquire(address, None).unwrap().is_some());
}

#[gpui_kit::test]
async fn relaunch_opens_one_empty_window_without_replaying_the_desktop(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let mut settings = Settings::read();
    settings.startup.dual = true;
    settings.save().unwrap();
    let address = config_file("itinavis-window").unwrap();
    let instance = Instance::acquire(address.clone(), Some(Open::Empty))
        .unwrap()
        .unwrap();
    let (_, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    owner.update(cx, |w, cx| w.save_layout(cx));
    // A repeat launch can arrive before the first window has been unlocked.
    assert!(
        Instance::acquire(address, Some(Open::Empty))
            .unwrap()
            .is_none()
    );
    let sender = instance.sender.clone();
    cx.update(|cx| instance.listen(cx));
    cx.run_until_parked();
    cx.update(|cx| {
        let windows: Vec<_> = Workspace::workspaces(cx).collect();
        assert_eq!(windows.len(), 2);
        assert_eq!(owner.read(cx).files.len(), 2);
        let new = windows[1].read(cx);
        assert!(new.secondary_window && new.files.is_empty() && !new.restored);
    });
    let explicit = temp.path().join("Destination");
    fs::create_dir(&explicit).unwrap();
    // The test scheduler must be woken from its own thread. The socket
    // round trip for all request types is exercised by the test above.
    sender.try_send(Open::Folder(explicit.clone())).unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let windows: Vec<_> = Workspace::workspaces(cx).collect();
        assert_eq!(windows.len(), 3);
        assert!(windows[1].read(cx).files.is_empty());
        let new = windows[2].read(cx);
        assert!(new.secondary_window && !new.restored);
        assert_eq!(new.files.len(), 1);
        assert_eq!(new.active_pane(cx).folder().path, explicit);
    });
}
