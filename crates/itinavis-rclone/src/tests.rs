use super::*;
use std::fs;
mod azure;

#[test]
fn no_inline_options_or_traversal() {
    for name in [
        "",
        "c",
        ":local:",
        "bucket:a",
        "my,secret=x",
        "--version",
        " profile",
        "profile\nother",
    ] {
        assert!(validate_mount(name, "").is_err(), "{name:?}");
    }
    for path in [
        "/",
        "/abs",
        "C:/user",
        "..",
        "a//b",
        "a/../b",
        "a\\b",
        "a/.",
        "a/.. ",
        "bucket:path",
    ] {
        assert!(validate_mount("test", path).is_err(), "{path:?}");
    }
    assert!(validate_mount("my-files", "папка с пробелами/объекты/").is_ok());
    assert!(matches!(connect("test", "", false),Err(e) if e.kind()==ErrorKind::Unsupported));
}

#[test]
fn named_local_fixture_exposes_only_the_selected_root() {
    let mut program = match Program::locate() {
        Ok(tool) => tool,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("External rclone binary is not installed");
            return;
        }
        Err(e) => panic!("Invalid rclone installation: {e}"),
    };
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("store");
    let root = data.join("folder");
    let sub = root.join("каталог");
    fs::create_dir_all(&sub).unwrap();
    fs::write(data.join("outside"), b"private").unwrap();
    fs::write(sub.join("alpha & # name.txt"), b"contents").unwrap();
    fs::write(sub.join("beta"), b"other").unwrap();
    let config = temp.path().join("rclone.conf");
    fs::write(
        &config,
        format!(
            "[itinavis_fixture]\ntype = alias\nremote = {}\n[photos]\ntype = azureblob\ndescription = invisible\n[backup]\ntype = google cloud storage\n",
            data.display()
        ),
    )
    .unwrap();
    program.config = Some(config);
    let remotes = program.remotes().unwrap();
    assert_eq!(
        remotes
            .iter()
            .map(|r| (r.name.as_str(), r.backend.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("itinavis_fixture", "alias"),
            ("photos", "azureblob"),
            ("backup", "google cloud storage")
        ]
    );
    assert!(!format!("{remotes:?}").contains("invisible"));
    let Location { source, path } = mount("itinavis_fixture", "folder", program);
    assert!(source.publication() == Publication::ReadOnly);
    let items = source.list(&path).unwrap();
    assert_eq!(items.len(), 1);
    let directory = &items[0].path;
    assert_eq!(items[0].kind, Kind::Folder);
    let entries = source.list(directory).unwrap();
    assert_eq!(entries.len(), 2);
    let file = directory.join("alpha & # name.txt");
    assert_eq!(source.transfer_info(&file).unwrap().unwrap().size, Some(8));
    let mut sample = Vec::new();
    source
        .preview(&file, 4)
        .unwrap()
        .read_to_end(&mut sample)
        .unwrap();
    assert_eq!(sample, b"cont");
    let mut text = String::new();
    source
        .open(&file)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "contents");
    let tree = source.flat_tree(&path, &|| Ok(())).unwrap().unwrap();
    assert_eq!(tree[&path].len(), 1);
    assert_eq!(tree[directory].len(), 2);
    assert!(source.open(directory).is_err());
    assert!(source.open(Path::new("/../outside")).is_err());
    assert!(source.write_new(&file, &mut io::empty()).is_err());
    assert!(source.remove(&file, Kind::File).is_err());
    assert_eq!(
        fs::read(sub.join("alpha & # name.txt")).unwrap(),
        b"contents"
    );
    assert!(
        matches!(source.list_checked(&path,&|| Err(ErrorKind::ConnectionAborted.into())),Err(e) if e.kind()==ErrorKind::ConnectionAborted)
    );
}
