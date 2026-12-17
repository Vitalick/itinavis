use super::metadata::{Access, Snapshot, parse_mode};
use crate::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files::{Entry, EntryMetadata, FileSource, Kind, LocalFiles, Location, Publication};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Remote {
    pub mode: Mutex<u32>,
    pub id: Mutex<u128>,
    pub writes: Mutex<u32>,
    pub link: Mutex<Option<std::path::PathBuf>>,
    pub read_only: bool,
}

impl FileSource for Remote {
    fn publication(&self) -> Publication {
        if self.read_only {
            Publication::ReadOnly
        } else {
            Publication::Staged
        }
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
        let mut entry = Entry::posix("/data/file".into(), Kind::File, Some(41));
        entry.metadata.permissions = Some(*self.mode.lock().unwrap());
        entry.metadata.uid = Some(22);
        entry.metadata.gid = Some(60);
        Ok(vec![entry])
    }
    fn open(&self, _: &Path) -> io::Result<Box<dyn io::Read + Send>> {
        panic!("Property inspection must not fetch file contents")
    }
    fn is_link(&self, path: &Path) -> io::Result<bool> {
        Ok(self.link.lock().unwrap().as_deref() == Some(path))
    }
    fn transfer_id(&self, _: &Path) -> io::Result<Option<u128>> {
        Ok(Some(*self.id.lock().unwrap()))
    }
    fn set_file_info(
        &self,
        path: &Path,
        info: &EntryMetadata,
        time: bool,
        attrs: bool,
    ) -> io::Result<()> {
        assert_eq!(path, Path::new("/data/file"));
        assert!(!time && attrs);
        assert!(info.uid.is_none() && info.gid.is_none() && info.modified.is_none());
        *self.mode.lock().unwrap() = info.permissions.unwrap();
        *self.writes.lock().unwrap() += 1;
        Ok(())
    }
}

#[test]
fn mode_changes_are_checked_against_the_reviewed_entry_and_its_parents() {
    let source = Arc::new(Remote::default());
    *source.mode.lock().unwrap() = 0o644;
    let folder = Location {
        source: source.clone(),
        path: "/data".into(),
    };
    let entry = source.list(&folder.path).unwrap().pop().unwrap();
    let snapshot = Snapshot::read(&folder, &entry).unwrap();
    assert_eq!(snapshot.access, Some(Access::Mode(0o644)));
    assert_eq!(snapshot.entry.metadata.uid, Some(22));
    assert_eq!(snapshot.entry.metadata.gid, Some(60));
    let mode = parse_mode("0640").unwrap();
    assert_eq!(mode, Access::Mode(0o640));
    for text in ["", "7777", "888", "64", "u+x", "+12", "07777", "-1"] {
        assert!(parse_mode(text).is_none());
    }
    let outside = folder.at("/other".into());
    assert!(Snapshot::read(&outside, &entry).is_err());
    *source.id.lock().unwrap() = 1;
    assert!(snapshot.apply(&folder, mode).is_err());
    *source.id.lock().unwrap() = 0;
    for path in ["/data/file", "/data"] {
        *source.link.lock().unwrap() = Some(path.into());
        assert!(snapshot.apply(&folder, mode).is_err());
    }
    *source.link.lock().unwrap() = None;
    *source.mode.lock().unwrap() = 0o4644;
    assert!(Snapshot::read(&folder, &entry).unwrap().access.is_none());
    assert!(snapshot.apply(&folder, mode).is_err());
    *source.mode.lock().unwrap() = 0o600;
    assert!(snapshot.apply(&folder, mode).is_err());
    *source.mode.lock().unwrap() = 0o644;
    assert_eq!(*source.writes.lock().unwrap(), 0);
    snapshot.apply(&folder, mode).unwrap();
    assert_eq!(*source.writes.lock().unwrap(), 1);
    assert_eq!(*source.mode.lock().unwrap(), 0o640);
}

#[test]
fn readonly_sources_and_links_never_offer_permission_changes() {
    let folder = Location {
        source: Arc::new(Remote {
            read_only: true,
            ..Default::default()
        }),
        path: "/data".into(),
    };
    let entry = folder.source.list(&folder.path).unwrap().pop().unwrap();
    let snapshot = Snapshot::read(&folder, &entry).unwrap();
    assert_eq!(snapshot.access, None);
    assert!(snapshot.apply(&folder, Access::Mode(0o644)).is_err());

    let source = Arc::new(Remote::default());
    *source.link.lock().unwrap() = Some(entry.path.clone());
    let folder = Location { source, ..folder };
    let snapshot = Snapshot::read(&folder, &entry).unwrap();
    assert!(snapshot.link);
    assert_eq!(snapshot.access, None);
}

#[cfg(any(windows, unix))]
#[test]
fn local_permission_changes_round_trip_without_changing_content() {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().canonicalize().unwrap(),
    };
    let path = folder.path.join("example");
    std::fs::write(&path, b"example").unwrap();
    let entry = folder.source.transfer_info(&path).unwrap().unwrap();
    let original = Snapshot::read(&folder, &entry).unwrap();
    #[cfg(windows)]
    let expected = Access::Readonly(true);
    #[cfg(unix)]
    let expected = Access::Mode(0o400);
    original.apply(&folder, expected).unwrap();
    let changed = Snapshot::read(&folder, &entry).unwrap();
    assert_eq!(changed.access, Some(expected));
    changed.apply(&folder, original.access.unwrap()).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"example");
}

#[gpui_kit::test]
async fn shortcut_opens_properties_for_one_item_and_copies_native_path_and_uri(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("a #b.txt");
    std::fs::write(&file, b"example").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(workspace.read(cx).active_pane(cx).on_parent()));
    for key in ["down", "alt-enter"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    for (button, expected) in [
        ("properties.copy_path", file.display().to_string()),
        (
            "properties.copy_uri",
            url::Url::from_file_path(&file).unwrap().to_string(),
        ),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(button).visible());
            win.click(button, cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|item| item.text()),
                Some(expected)
            );
        })
        .unwrap();
        cx.run_until_parked();
    }
}
