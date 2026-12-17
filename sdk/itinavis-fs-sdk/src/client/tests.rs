use super::*;
use std::time::{Duration, UNIX_EPOCH};

const ID: u128 = u128::MAX - 1;

struct Fixture;
impl FileSource for Fixture {
    fn is_remote(&self) -> bool {
        true
    }
    fn is_elevated(&self) -> bool {
        true
    }
    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        Some(("unit-test", 22))
    }
    fn transfer_id(&self, _: &Path) -> io::Result<Option<u128>> {
        Ok(Some(ID))
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        let mut item = Entry::posix(folder.join("данные.txt"), Kind::File, Some(3));
        item.metadata.modified = Some(UNIX_EPOCH - Duration::new(1, 23));
        item.metadata.permissions = Some(0o600);
        Ok(vec![item])
    }
    fn list_page_checked(
        &self,
        folder: &Path,
        token: Option<&str>,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Listing> {
        check()?;
        if folder.ends_with("blocked") {
            return Err(ErrorKind::PermissionDenied.into());
        }
        self.list_page(folder, token)
    }
    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(&b"abc"[..]))
    }
    fn publish(&self, _: &Path, expected: Option<u128>, input: &mut dyn Read) -> io::Result<()> {
        if expected != Some(ID) {
            return Err(ErrorKind::AlreadyExists.into());
        }
        let mut buf = Vec::new();
        input.read_to_end(&mut buf)?;
        if buf != b"abc" {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }
    fn copy_from_session(
        &self,
        source: &dyn FileSource,
        _: &Path,
        _: &Path,
        advance: &mut dyn FnMut(u64) -> io::Result<()>,
    ) -> io::Result<bool> {
        if !(source as &dyn std::any::Any).is::<Fixture>() {
            return Ok(false);
        }
        advance(2)?;
        advance(1)?;
        Ok(true)
    }
    fn search_text(
        &self,
        root: &Path,
        paths: &[PathBuf],
        text: &str,
        case: bool,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<std::collections::HashMap<PathBuf, bool>>> {
        check()?;
        assert_eq!(root, Path::new("/"));
        assert_eq!(text, "пример");
        assert!(!case);
        Ok(Some(
            paths.iter().take(2).cloned().zip([true, false]).collect(),
        ))
    }
    fn du_summary(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<FolderSummary>> {
        assert_eq!(root, Path::new("/"));
        check()?;
        Ok(Some(FolderSummary {
            bytes: 42,
            files: 2,
            folders: 3,
            skipped: 0,
        }))
    }

    fn flat_tree(
        &self,
        _: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<TreeListing>> {
        check()?;
        Ok(Some(TreeListing::default()))
    }
    fn flat_tree_observed(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
        report: &mut dyn FnMut(TreeUpdate),
    ) -> io::Result<Option<TreeListing>> {
        check()?;
        let branch = TreeUpdate {
            name: "папка\n1".into(),
            kind: Kind::Folder,
            bytes: 42,
            files: 1,
            folders: 2,
            complete: false,
        };
        report(branch.clone());
        report(TreeUpdate {
            name: "данные.txt".into(),
            kind: Kind::File,
            bytes: 3,
            files: 1,
            folders: 0,
            complete: true,
        });
        check()?;
        if root.ends_with("blocked") {
            return Err(io::Error::new(ErrorKind::PermissionDenied, "blocked"));
        }
        report(TreeUpdate {
            bytes: 63,
            files: 2,
            complete: true,
            ..branch
        });
        Ok(Some(TreeListing::from([(root.into(), self.list(root)?)])))
    }
}

unsafe extern "C" fn invoke(call: *mut Call) -> u32 {
    // SAFETY: this test is both halves of a synchronous provider call.
    unsafe { dispatch(call, |_, data| Ok(Reply::Json(data.to_vec()))) }
}

fn client(plugin: Plugin) -> Client {
    Client { plugin, invoke }
}

fn mount(plugin: Plugin) -> (u64, Location) {
    let id = store(Location {
        path: "/".into(),
        source: Arc::new(Fixture),
    });
    (
        id,
        client(plugin).handle(id).unwrap().into_location().unwrap(),
    )
}

#[test]
fn listing_callback_stops_a_provider_inside_one_page() {
    let (_, loc) = mount(Plugin::Sftp);
    let calls = std::cell::Cell::new(0);
    let result = loc.source.list_checked(Path::new("/blocked"), &|| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            Ok(())
        } else {
            Err(ErrorKind::Interrupted.into())
        }
    });
    assert!(matches!(result, Err(error) if error.kind() == ErrorKind::Interrupted));
    assert_eq!(calls.get(), 2);
    assert_eq!(
        loc.source
            .list_checked(Path::new("/"), &|| Ok(()))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn tree_frames_flush_at_checks_and_before_the_final_listing() {
    let (_, loc) = mount(Plugin::Sftp);
    let checks = std::cell::Cell::new(0);
    let mut rows = Vec::new();
    let listing = loc
        .source
        .flat_tree_observed(
            &loc.path,
            &|| {
                checks.set(checks.get() + 1);
                Ok(())
            },
            &mut |row| rows.push((checks.get(), row)),
        )
        .unwrap()
        .unwrap();
    assert_eq!(listing[&loc.path][0].size, Some(3));
    assert_eq!(rows.len(), 3);
    assert_eq!((rows[0].0, rows[1].0, rows[2].0), (2, 2, 3));
    assert_eq!(rows[0].1.name, "папка\n1");
    assert_eq!(rows[0].1.kind, Kind::Folder);
    assert_eq!(rows[0].1.bytes, 42);
    assert!(!rows[0].1.complete);
    assert_eq!(rows[1].1.kind, Kind::File);
    assert_eq!(rows[2].1.name, rows[0].1.name);
    assert_eq!(rows[2].1.bytes, 63);
    assert_eq!(rows[2].1.files, 2);
    assert_eq!(rows[2].1.folders, 2);
    assert!(rows[2].1.complete);
}

#[test]
fn tree_frames_preserve_cancellation_and_provider_diagnostics() {
    let (_, loc) = mount(Plugin::Sftp);
    let count = std::cell::Cell::new(0);
    let err = loc
        .source
        .flat_tree_observed(
            &loc.path,
            &|| {
                if count.get() > 0 {
                    return Err(io::Error::new(ErrorKind::Interrupted, "cancel tree"));
                }
                Ok(())
            },
            &mut |_| count.set(count.get() + 1),
        )
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Interrupted);
    assert_eq!(err.to_string(), "cancel tree");
    assert_eq!(count.get(), 2);
    let err = loc
        .source
        .flat_tree_observed(Path::new("/blocked"), &|| Ok(()), &mut |_| {})
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
    assert_eq!(err.to_string(), "blocked");
}

#[test]
fn text_search_roundtrips_partial_results_and_cancellation() {
    let (_, loc) = mount(Plugin::Sftp);
    let files = ["/раз", "/два", "/три"].map(PathBuf::from);
    let search = |check: &dyn Fn() -> io::Result<()>| {
        loc.source
            .search_text(&loc.path, &files, "пример", false, check)
    };
    let result = search(&|| Ok(())).unwrap().unwrap();
    assert!(result[&files[0]]);
    assert!(!result[&files[1]]);
    assert!(!result.contains_key(&files[2]));
    let visits = std::cell::Cell::new(0);
    let error = search(&|| {
        visits.set(visits.get() + 1);
        if visits.get() == 2 {
            Err(ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Interrupted);
}

#[test]
fn server_total_crosses_the_plugin_boundary_and_observes_cancellation() {
    let id = store(Location {
        path: "/".into(),
        source: Arc::new(Fixture),
    });
    let handle = client(Plugin::Sftp).handle(id).unwrap();
    let descriptor = handle.call(Request::Describe).unwrap();
    let mut source = Remote(handle, descriptor);
    assert!(
        source
            .du_summary(Path::new("/"), &|| panic!("sudo"))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        source.probe_du(Path::new("/"), &|| panic!("sudo")).unwrap(),
        Err(ScanFailure::Elevated)
    );
    assert_eq!(
        source
            .probe_tree(Path::new("/"), None, &|| panic!("sudo"), None)
            .unwrap()
            .unwrap_err(),
        ScanFailure::Elevated
    );
    source.1.elevated = false;
    let mut rows = Vec::new();
    let tree = source
        .probe_tree(
            Path::new("/"),
            None,
            &|| Ok(()),
            Some(&mut |row| rows.push(row)),
        )
        .unwrap()
        .unwrap();
    assert_eq!(tree[Path::new("/")][0].size, Some(3));
    assert_eq!(rows.len(), 3);
    assert_eq!(
        source
            .probe_tree(Path::new("/"), Some(1), &|| Ok(()), None)
            .unwrap()
            .unwrap_err(),
        ScanFailure::MissingPluginSupport
    );
    let summary = source
        .du_summary(Path::new("/"), &|| Ok(()))
        .unwrap()
        .unwrap();
    assert_eq!((summary.bytes, summary.files, summary.folders), (42, 2, 3));
    let err = source
        .du_summary(Path::new("/"), &|| Err(ErrorKind::Interrupted.into()))
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Interrupted);
}

#[test]
fn older_descriptors_use_the_original_flat_request() {
    let id = store(Location {
        path: "/".into(),
        source: Arc::new(Fixture),
    });
    let handle = client(Plugin::Sftp).handle(id).unwrap();
    let mut legacy: serde_json::Value = handle.call(Request::Describe).unwrap();
    legacy.as_object_mut().unwrap().remove("tree_updates");
    legacy.as_object_mut().unwrap().remove("search_text");
    legacy.as_object_mut().unwrap().remove("du_summary");
    legacy.as_object_mut().unwrap().remove("scan_diagnostics");
    legacy["elevated"] = false.into();
    let remote = Remote(handle, serde_json::from_value(legacy).unwrap());
    assert_eq!(
        remote
            .probe_du(Path::new("/"), &|| panic!("legacy"))
            .unwrap(),
        Err(ScanFailure::MissingPluginSupport)
    );
    assert!(
        remote
            .probe_tree(Path::new("/"), None, &|| Ok(()), None)
            .unwrap()
            .is_ok()
    );
    assert!(
        remote
            .du_summary(Path::new("/"), &|| panic!("legacy"))
            .unwrap()
            .is_none()
    );
    assert!(
        remote
            .search_text(Path::new("/"), &[], "q", true, &|| panic!("legacy"))
            .unwrap()
            .is_none()
    );
    let listing = remote
        .flat_tree_observed(Path::new("/"), &|| Ok(()), &mut |_| {
            panic!("unexpected update")
        })
        .unwrap()
        .unwrap();
    assert!(listing.is_empty());
}

#[test]
fn location_metadata_streams_and_lifetimes_roundtrip() {
    let (id, loc) = mount(Plugin::Ssh);
    assert!(loc.source.is_elevated());
    assert_eq!(loc.source.transfer_endpoint(), Some(("unit-test", 22)));
    let item = loc
        .source
        .list_page(&loc.path, None)
        .unwrap()
        .entries
        .pop()
        .unwrap();
    assert_eq!(item.path, Path::new("/данные.txt"));
    assert_eq!(
        item.metadata.modified,
        Some(UNIX_EPOCH - Duration::new(1, 23))
    );
    assert_eq!(item.metadata.permissions, Some(0o600));
    let identity = loc.source.transfer_id(&item.path).unwrap();
    assert_eq!(identity, Some(ID));
    let mut reader = loc.source.open(&item.path).unwrap();
    loc.source
        .publish(&item.path, identity, &mut reader)
        .unwrap();
    assert_eq!(
        loc.source
            .publish(&item.path, None, &mut reader)
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    let remaining = loc.source.open(&item.path).unwrap();
    drop(loc);
    assert!(get::<Location>(id).is_err());
    assert_eq!(io::read_to_string(remaining).unwrap(), "abc");
}

#[test]
fn server_copy_uses_provider_side_sessions_and_propagates_cancellation() {
    let (_, source) = mount(Plugin::Ssh);
    let (_, dest) = mount(Plugin::Ssh);
    let (_, unrelated) = mount(Plugin::Ftp);
    let copy = |from: &Location, advance: &mut dyn FnMut(u64) -> io::Result<()>| {
        dest.source.copy_from_session(
            from.source.as_ref(),
            Path::new("/a"),
            Path::new("/b"),
            advance,
        )
    };
    let mut deltas = Vec::new();
    assert!(
        copy(&source, &mut |n| {
            deltas.push(n);
            Ok(())
        })
        .unwrap()
    );
    assert_eq!(deltas, [2, 1]);
    assert!(!copy(&unrelated, &mut |_| panic!("cross-provider copy")).unwrap());
    let cancel = || {
        Err(io::Error::new(
            ErrorKind::Interrupted,
            "cancelled by caller",
        ))
    };
    assert_eq!(
        copy(&source, &mut |_| cancel()).unwrap_err().to_string(),
        "cancelled by caller"
    );
    assert_eq!(
        source
            .source
            .flat_tree(&source.path, &cancel)
            .unwrap_err()
            .to_string(),
        "cancelled by caller"
    );
}

#[test]
fn binary_extensions_keep_nuls_and_reject_handles_from_other_providers() {
    let ssh = client(Plugin::Ssh);
    let id = store("opaque");
    let handle = ssh.handle(id).unwrap();
    assert_eq!(ssh.exchange(Some(&handle), b"a\0\xff").unwrap(), b"a\0\xff");
    assert!(client(Plugin::Ftp).exchange(Some(&handle), b"").is_err());
    assert!(get::<Location>(id).is_err());
    drop(handle);
    assert!(get::<&str>(id).is_err());
}
