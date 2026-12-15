use super::*;

#[test]
fn executable_dependencies_order_optional_cycles_and_bad_manifests() {
    let tmp = tempfile::tempdir().unwrap();
    for (id, dependency) in [
        ("early", "late"),
        ("late", "files"),
        ("cycle-one", "cycle-two"),
        ("cycle-two", "cycle-one"),
        ("missing-parent", "s3"),
        ("bad-path", "files"),
        ("broken-api", "files"),
        ("ssh", "files"),
    ] {
        let dir = tmp.path().join(id);
        std::fs::create_dir(&dir).unwrap();
        let name = format!("tool{}", std::env::consts::EXE_SUFFIX);
        let program = dir.join(&name);
        std::fs::write(&program, b"not executed on discovery").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let kind = if id == "early" { "menu" } else { "interface" };
        let manifest = serde_json::json!({"api": if id=="broken-api" {2} else {1},"id":id,"kind":kind,
            "program":if id=="bad-path" {"../tool"} else {&name}, "requires":[dependency],"optional":["absent"]});
        std::fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
    }
    let loaded = Registry::load(tmp.path().into(), &BTreeSet::new());
    assert_eq!(
        loaded
            .addons
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        ["early", "late"]
    );
    let entry = |id: &str| loaded.entries.iter().find(|e| e.id == id).unwrap();
    assert_eq!(entry("import").kind, "interface");
    for addon in loaded.addons() {
        assert_eq!(addon.kind, "interface");
        assert_eq!(entry(&addon.id).kind, "interface");
    }
    assert_eq!(entry("early").requires, ["late"]);
    assert_eq!(entry("bad-path").status, "invalid");
    assert_eq!(entry("broken-api").status, "incompatible");
    assert_eq!(entry("cycle-one").blocked_by, ["cycle-two"]);
    assert_eq!(entry("missing-parent").blocked_by, ["s3"]);
    assert_eq!(entry("ssh").status, "missing");
    assert!(entry("sftp").requires.contains(&"ssh".to_owned()));
    assert!(
        Registry::load(tmp.path().into(), &BTreeSet::from(["late".into()]))
            .addons
            .is_empty()
    );
}

#[test]
fn missing_and_cyclic_prerequisites_are_isolated() {
    assert_eq!(
        resolve(&[(4, 2), (2, 1), (1, 0), (8, 16), (16, 8), (32, 64)]),
        7
    );
}

#[test]
fn empty_installation_keeps_builtins_and_source_viewer() {
    let dir = tempfile::tempdir().unwrap();
    let loaded = Registry::load(dir.path().to_owned(), &BTreeSet::new());
    for &id in Plugin::ALL {
        assert_eq!(loaded.active & id.bit() != 0, id.builtin(), "{}", id.id());
    }
    assert!(loaded.handles(Plugin::Search, sdk::CLI, "search"));
    assert!(loaded.handles(Plugin::Transfers, sdk::CLI, "copy"));
    assert!(loaded.handles(Plugin::Rclone, sdk::SCHEME, "rclone"));
    assert!(loaded.handles(Plugin::Telnet, sdk::SCHEME, "telnet"));
    assert!(loaded.handles(Plugin::Raw, sdk::SCHEME, "tcp"));
    assert!(!loaded.handles(Plugin::Ssh, sdk::SCHEME, "ssh"));
    assert!(
        loaded
            .entries
            .iter()
            .any(|e| e.id == "viewer" && e.builtin && e.enabled)
    );
    assert_eq!(
        Plugin::Json.library_name(),
        format!("lister-json.{}", std::env::consts::DLL_EXTENSION)
    );
    assert_eq!(Plugin::Analysis.kind(), "multi");
}

#[test]
fn installed_modules_route_commands_and_handle_partial_installations() {
    let directory = directory().unwrap();
    let loaded = Registry::load(directory.clone(), &BTreeSet::new());
    for e in loaded.entries() {
        assert!(e.enabled, "{directory:?}: {e:?}");
    }
    assert!(loaded.handles(Plugin::Ssh, sdk::CLI, "exec"));
    assert!(!loaded.handles(Plugin::S3, sdk::CLI, "exec"));
    assert!(loaded.handles(Plugin::Ftp, sdk::SCHEME, "ftps"));
    let partial = Registry::load(directory, &BTreeSet::from(["ssh".into()]));
    assert_eq!(partial.active & Plugin::Sftp.bit(), 0);
    assert!(partial.handles(Plugin::S3, sdk::SCHEME, "s3"));
    assert!(partial.handles(Plugin::Import, sdk::MENU, "Import"));
}
