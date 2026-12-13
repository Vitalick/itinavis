use super::*;
use std::fs;

fn remote(profile: &str, host: &str) -> Owner {
    Owner::Sftp {
        profile: profile.into(),
        host: host.into(),
        port: 2222,
        user: "me".into(),
    }
}

#[test]
fn serialized_owner_matches_the_saved_schema() {
    let owner = remote("test", "example.org");
    let value = serde_json::json!({
        "sftp": {"profile": "test", "host": "example.org", "port": 2222, "user": "me"}
    });
    assert_eq!(serde_json::to_value(&owner).unwrap(), value);
    assert_eq!(serde_json::from_value::<Owner>(value).unwrap(), owner);
    assert_eq!(serde_json::to_value(Owner::Local).unwrap(), "local");
}

#[test]
fn each_profile_and_endpoint_keeps_its_own_paths_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bookmarks.json");
    let first = remote("Сервер", "example.org");
    let second = remote("Другой", "example.org");
    let local = [dir.path().join("a b").to_str().unwrap().to_owned()];
    let remote_paths = ["/архив/ два пробела ".into(), "/".into()];
    save(&file, Owner::Local, &[], &local).unwrap();
    save(&file, first.clone(), &[], &remote_paths).unwrap();
    save(&file, second.clone(), &[], &["/logs".into()]).unwrap();
    assert_eq!(load(&file, &first).unwrap(), remote_paths);
    assert!(
        load(&file, &remote("Сервер", "other.org"))
            .unwrap()
            .is_empty()
    );
    save(&file, first.clone(), &remote_paths, &[]).unwrap();
    assert!(load(&file, &first).unwrap().is_empty());
    assert_eq!(load(&file, &second).unwrap(), ["/logs"]);
    assert_eq!(load(&file, &Owner::Local).unwrap(), local);
}

#[test]
fn stale_reorder_or_delete_keeps_the_newer_list() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bookmarks.json");
    let owner = remote("build", "example.org");
    let old = ["/a".into(), "/b".into()];
    let new = ["/b".into(), "/a".into()];
    save(&file, owner.clone(), &[], &old).unwrap();
    save(&file, owner.clone(), &old, &new).unwrap();
    let error = save(&file, owner.clone(), &old, &[]).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ResourceBusy);
    assert_eq!(load(&file, &owner).unwrap(), new);
}

#[test]
fn invalid_paths_are_never_loaded_or_written() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bookmarks.json");
    let server = remote("test", "example.org");
    for (owner, bad) in [
        (&Owner::Local, "relative"),
        (&server, "relative"),
        (&server, "//share"),
        (&server, "/home/../logs"),
        (&server, "/a/./b"),
        (&server, r"/a\b"),
        (&server, r"C:\home"),
        (&server, "/a\0b"),
    ] {
        let paths = vec![bad.to_owned()];
        let err = save(&file, owner.clone(), &[], &paths).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        write_json(
            &file,
            &[Group {
                owner: owner.clone(),
                paths,
            }],
        )
        .unwrap();
        let bytes = fs::read(&file).unwrap();
        assert_eq!(
            load(&file, owner).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(save(&file, Owner::Local, &[], &[]).is_err());
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
}

#[test]
fn reject_duplicate_owners_and_paths() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bookmarks.json");
    fs::write(
        &file,
        r#"[{"owner":"local","paths":[]},{"owner":"local","paths":[]}]"#,
    )
    .unwrap();
    assert_eq!(
        load(&file, &Owner::Local).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    let owner = remote("test", "example.org");
    assert!(!owner.accepts(&["/a".into(), "/a".into()]));
}
