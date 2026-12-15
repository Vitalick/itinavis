use itinavis_files::{Kind, Publication};
use itinavis_rclone::{connect, remotes};
use std::io::{self, Read};
use std::path::Path;

fn bytes(mut stream: impl Read) -> io::Result<Vec<u8>> {
    let mut result = Vec::new();
    stream.read_to_end(&mut result)?;
    Ok(result)
}

pub fn check_mount(name: &str, backend: &str, expected: &str) -> io::Result<()> {
    let config = std::env::var_os("RCLONE_CONFIG").expect("isolated rclone configuration");
    assert!(
        std::fs::read_to_string(config)? == expected,
        "unexpected test configuration"
    );
    let profiles = remotes()?;
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, name);
    assert_eq!(profiles[0].backend, backend);
    let mount = connect(name, "fixture/reports", true)?;
    let source = &mount.source;
    assert_eq!(source.publication(), Publication::ReadOnly);
    let list = source.list(&mount.path)?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].kind, Kind::Folder);
    let sub = mount.path.join("архив");
    assert_eq!(list[0].path, sub);
    let file = sub.join("данные & #100%.bin");
    let content: Vec<u8> = (0..=255).cycle().take(256 * 513).collect();
    let children = source.list(&sub)?;
    assert_eq!(children.len(), 2);
    assert!(
        children
            .iter()
            .any(|e| e.path == file && e.kind == Kind::File)
    );
    assert_eq!(
        source.transfer_info(&file)?.unwrap().size,
        Some(content.len() as u64)
    );
    let tree = source.flat_tree(&mount.path, &|| Ok(()))?.unwrap();
    assert_eq!(tree.len(), 2);
    assert_eq!(tree[&sub].len(), 2);
    assert_eq!(bytes(source.preview(&file, 513)?)?, content[..513]);
    assert_eq!(bytes(source.open(&file)?)?, content);
    assert!(source.open(Path::new("/../outside.bin")).is_err());
    assert!(source.write_new(&file, &mut io::empty()).is_err());
    assert!(source.remove(&file, Kind::File).is_err());
    assert_eq!(bytes(source.open(&file)?)?, content);
    Ok(())
}
