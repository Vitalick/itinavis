//! The same executable acts as a mock provider in a second process.
use itinavis_plugin_sdk::{json, run};
use std::io::{self, Read};

fn main() -> io::Result<()> {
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
