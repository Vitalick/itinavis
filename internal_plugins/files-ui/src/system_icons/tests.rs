use super::{Cached, IconKey, Icons, MAX_PENDING, MAX_READY};
#[cfg(windows)]
use super::{drives, load};
use std::{cell::RefCell, ffi::OsString, path::Path};

#[test]
fn remote_keys_never_contain_a_path_or_a_filename() {
    for name in ["/var/private/one.TxT", r"C:\remote\one.txt", "a.txt"] {
        assert_eq!(
            IconKey::from_path(Path::new(name), false, false),
            IconKey::File("txt".into())
        );
        assert_eq!(
            IconKey::from_path(Path::new(name), true, false),
            IconKey::Folder
        );
    }
    for name in [".profile", "file", "trailing.", "file.txt:secret", "a.b\0c"] {
        assert_eq!(
            IconKey::by_type(Path::new(name), false),
            IconKey::File(OsString::new())
        );
    }
}

#[test]
fn cache_coalesces_views_and_bounds_pending_work() {
    let (jobs, requests) = async_channel::bounded(MAX_PENDING);
    let icons = Icons {
        _receiver: gpui_kit::Task::ready(()),
        state: RefCell::default(),
        jobs,
    };
    let mut state = icons.state.borrow_mut();
    let folder = (IconKey::Folder, 16);
    for id in [1u64, 2, 1] {
        assert!(icons.lookup(&mut state, &folder, id.into()).is_none());
    }
    assert_eq!(requests.len(), 1);
    assert_eq!(state.pending[&folder].len(), 2);
    for i in 0..MAX_PENDING {
        let request = (IconKey::File(i.to_string().into()), 32);
        icons.lookup(&mut state, &request, 3u64.into());
    }
    assert_eq!(state.pending.len(), MAX_PENDING);
    assert_eq!(state.deferred.len(), 1);
    state.pending.remove(&folder);
    state.ready.insert(folder.clone(), Cached::new(None));
    requests.try_recv().unwrap();
    icons.lookup(&mut state, &folder, 1u64.into());
    assert_eq!(
        requests.len(),
        MAX_PENDING - 1,
        "negative result must also be cached"
    );
    state.pending.clear();
    for i in 0..MAX_READY - 1 {
        state
            .ready
            .insert((IconKey::File(i.to_string().into()), 16), Cached::new(None));
    }
    icons.lookup(&mut state, &(IconKey::File("new".into()), 16), 1u64.into());
    assert!(
        state.pending.is_empty(),
        "a full visible cache must not churn"
    );
}

#[cfg(windows)]
#[test]
fn windows_separates_path_specific_icons_from_shared_associations() {
    let key = |name| IconKey::from_path(Path::new(name), false, true);
    for name in [r"C:\a.exe", r"C:\b.LnK", r"C:\folder\icon.ico"] {
        assert_eq!(key(name), IconKey::Local(name.into(), false));
    }
    assert_eq!(key(r"C:\a.JpG"), key(r"D:\b.jpg"));
    assert_eq!(key(r"\\server\share\app.exe"), IconKey::File("exe".into()));
    assert_eq!(
        IconKey::from_path(Path::new(r"\\server\share\docs"), true, true),
        IconKey::Folder
    );
}

#[cfg(windows)]
#[test]
fn shell_returns_visible_folder_document_and_program_images_at_each_scale() {
    let _apartment = drives::shell::Apartment::new();
    let directory = tempfile::tempdir().unwrap();
    let app = std::env::current_exe().unwrap();
    for edge in [16, 32, 48, 96] {
        let read = |key| {
            let image = load(&key, edge).unwrap_or_else(|| panic!("missing {key:?} at {edge}"));
            let bytes = image.as_bytes(0).unwrap();
            assert_eq!(bytes.len(), (edge * edge * 4) as usize);
            assert!(bytes.as_chunks::<4>().0.iter().any(|p| p[3] > 128));
            bytes.to_owned()
        };
        let folder = read(IconKey::Folder);
        let document = read(IconKey::File("txt".into()));
        let local = read(IconKey::Local(directory.path().to_owned(), true));
        let program = read(IconKey::Local(app.clone(), false));
        assert!(folder != document && local != program);
    }
}
