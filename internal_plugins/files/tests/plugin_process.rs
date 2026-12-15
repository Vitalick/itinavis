//! The same executable acts as a mock provider in a second process.
use itinavis_plugin_sdk::{json, run};
use std::io::{self, Read};

fn main() -> io::Result<()> {
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-compat")) {
        return installed_compat();
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-examples")) {
        return installed_examples();
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("itinavis-plugin-v1")) {
        return run(|request| match request["op"].as_str() {
            Some("list") if request["path"] == "/" => {
                Ok(json!([{"name":"résumé.txt","kind":"file","size":4}])
                    .to_string()
                    .into_bytes())
            }
            Some("read") if request["path"] == "/résumé.txt" => Ok(vec![0, 255, 1, 2]),
            Some("menu") => Ok(b"action".to_vec()),
            _ => Err(io::Error::other("unexpected request")),
        });
    }
    let addon: itinavis_plugins::Addon = serde_json::from_value(json!({
        "id":"sample","kind":"filesystem","api":1,"program":std::env::current_exe()?
    }))?;
    assert_eq!(addon.invoke(json!({"op":"menu"}), 6)?, b"action");
    assert!(addon.invoke(json!({"op":"menu"}), 3).is_err());
    let root = itinavis_files::addon::open(addon, None)?;
    let listing = root.source.list(&root.path)?;
    assert_eq!(listing.len(), 1);
    let mut result = Vec::new();
    root.source
        .open(&listing[0].path)?
        .read_to_end(&mut result)?;
    assert_eq!(result, [0, 255, 1, 2]);
    Ok(())
}

#[cfg(windows)]
fn installed_compat() -> io::Result<()> {
    let registry = itinavis_plugins::registry();
    let get = |id: &str| {
        registry
            .addons()
            .iter()
            .find(|a| a.id == id)
            .unwrap()
            .clone()
    };
    let archive = registry.directory.with_file_name("猫.txt");
    for (id, source) in [
        ("wcx-demo", Some(archive.with_extension("arc"))),
        ("wfx-demo", None),
    ] {
        let mount = itinavis_files::addon::open(get(id), source)?;
        assert_eq!(
            mount.source.publication(),
            itinavis_files::Publication::ReadOnly
        );
        let first = mount.source.list(&mount.path)?;
        let folder = first.iter().find(|e| e.path.ends_with("dir")).unwrap();
        let entries = mount.source.list(&folder.path)?;
        let entry = entries
            .iter()
            .find(|e| e.path.ends_with("заметка.txt"))
            .unwrap();
        let mut bytes = Vec::new();
        mount.source.open(&entry.path)?.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"a\0b");
    }
    let fields = get("wdx-demo").invoke(json!({"op":"content","path":archive}), 65536)?;
    assert!(String::from_utf8_lossy(&fields).contains("Текст 猫"));
    let viewer = get("wlx-demo");
    assert!(viewer.invoke(json!({}), 1024).is_err());
    Ok(())
}

// packaging/Test-PluginSdk.ps1 runs this binary in an isolated installation.
fn installed_examples() -> io::Result<()> {
    let registry = itinavis_plugins::registry();
    for (id, filename, expected) in [
        (
            "example-virtual-files",
            "Welcome.txt",
            b"Welcome to an Itinavis filesystem extension.\n".as_slice(),
        ),
        ("example-zip", "test.txt", b"zip example".as_slice()),
    ] {
        let provider = registry
            .addons()
            .iter()
            .find(|a| a.id == id)
            .unwrap()
            .clone();
        let archive =
            (provider.kind == "archive").then(|| registry.directory.with_file_name("test.zip"));
        let root = itinavis_files::addon::open(provider, archive)?;
        assert_eq!(
            root.source.publication(),
            itinavis_files::Publication::ReadOnly
        );
        let entries = root.source.list(&root.path)?;
        let item = entries
            .iter()
            .find(|entry| entry.path.ends_with(filename))
            .unwrap();
        let mut data = Vec::new();
        root.source.open(&item.path)?.read_to_end(&mut data)?;
        assert_eq!(data, expected);
    }
    Ok(())
}
