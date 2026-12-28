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
        format!("viewer-json.{}", std::env::consts::DLL_EXTENSION)
    );
    assert_eq!(Plugin::Analysis.kind(), "multi");
    let analysis = loaded
        .entries()
        .iter()
        .find(|e| e.id == "analysis")
        .unwrap();
    assert_eq!(analysis.name("ru"), "analysis");
    assert_eq!(analysis.kinds(), ["content", "viewer", "interface"]);
}

#[test]
fn installed_modules_route_commands_and_handle_partial_installations() {
    let directory = directory().unwrap();
    let loaded = Registry::load(directory.clone(), &BTreeSet::new());
    for e in loaded.entries() {
        assert!(e.enabled, "{directory:?}: {e:?}");
        if e.native_plugin().is_some() {
            assert_ne!(e.name("en"), e.id);
            assert!(!e.description("ru").is_empty());
            assert_eq!(e.name("zh-CN"), e.metadata.name["zh"]);
            assert_eq!(e.description("zh-CN"), e.metadata.description["zh"]);
        }
    }
    let analysis = loaded
        .entries()
        .iter()
        .find(|e| e.id == "analysis")
        .unwrap();
    assert_eq!(analysis.kinds(), ["content", "viewer", "interface"]);
    assert!(
        loaded
            .entries()
            .iter()
            .any(|e| e.id == "image" && e.settings().iter().any(|s| s.key == "auto_orientation"))
    );
    assert!(loaded.handles(Plugin::Ssh, sdk::CLI, "exec"));
    assert!(!loaded.handles(Plugin::S3, sdk::CLI, "exec"));
    assert!(loaded.handles(Plugin::Ftp, sdk::SCHEME, "ftps"));
    let partial = Registry::load(directory, &BTreeSet::from(["ssh".into()]));
    assert_eq!(partial.active & Plugin::Sftp.bit(), 0);
    assert!(partial.handles(Plugin::S3, sdk::SCHEME, "s3"));
    assert!(partial.handles(Plugin::Import, sdk::MENU, "Import"));
    assert!(partial.handles(Plugin::Import, sdk::MENU, "ImportXml"));
    assert!(partial.handles(Plugin::Import, sdk::MENU, "Undo"));
    assert!(
        !partial
            .sidebar_sections()
            .any(|(id, _)| id == Plugin::Import)
    );
}

#[test]
fn corrupt_plugins_are_isolated_and_sdk_ids_cannot_be_shadowed() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let manifest = |id: &str, data: &[u8]| {
        let dir = base.join(id);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("plugin.json"), data).unwrap();
    };
    for id in [
        "ssh",
        "viewer",
        "pdf",
        "custom",
        "unrelated",
        "itinavis-outline",
    ] {
        let data = serde_json::json!({"api":1, "id":id, "kind":"viewer", "extensions":["abc"], "syntax":"python"});
        manifest(id, data.to_string().as_bytes());
    }
    manifest("broken", b"{");
    manifest("oversized", &[b' '; 65537]);
    manifest(
        "forged",
        br#"{"api":1,"id":"custom","kind":"viewer","extensions":["abc"],"syntax":"python"}"#,
    );
    std::fs::write(base.join(Plugin::Ftp.library_name()), b"not a library").unwrap();
    let loaded = Registry::load(
        base.into(),
        &BTreeSet::from(["ssh".into(), "custom".into()]),
    );
    let entry = |id: &str| loaded.entries().iter().find(|e| e.id == id).unwrap();
    for id in ["broken", "oversized", "forged", "itinavis-outline", "ftp"] {
        assert_eq!(entry(id).status, "invalid", "{id}");
    }
    for id in ["custom", "ssh"] {
        assert_eq!(entry(id).status, "disabled");
        assert_eq!(entry(id).name("ru"), id);
    }
    assert!(entry("viewer").builtin);
    assert_eq!(entry("viewer").kind, "viewer");
    assert!(entry("files").enabled);
    assert_eq!(loaded.addons().len(), 1);
    assert_eq!(loaded.addons()[0].id, "unrelated");
    assert!(!loaded.viewer_enabled(&base.join("itinavis-outline/itinavis-outline")));
    assert!(!loaded.viewer_enabled(&base.join("custom/tool")));
}

#[test]
fn builtin_names_and_schema_validation_support_all_languages() {
    for &plugin in Plugin::ALL.iter().filter(|p| p.builtin()) {
        let metadata = Metadata::builtin(plugin);
        for language in ["ru", "en", "zh"] {
            assert!(metadata.name.contains_key(language), "{}", plugin.id());
            assert!(
                metadata.description.contains_key(language),
                "{}",
                plugin.id()
            );
        }
    }
    for bad in [
        r#"{"name":{"en":"bad"},"kinds":["content"]}"#,
        r#"{"name":{"en":"bad"},"settings":[{"key":"x","name":{"en":"x"},"default":42}]}"#,
        r#"{"name":{"en":"bad"},"settings":[{"key":"x","name":{"en":"x"},"default":true},{"key":"x","name":{"en":"x"},"default":false}]}"#,
        r#"{"name":{"en":"bad"},"settings":[{"key":"x","name":{"en":"x"},"default":"ok","choices":[{"value":"no","name":{"en":"No"}}]}]}"#,
    ] {
        assert!(Metadata::read(bad.as_bytes(), "viewer").is_err());
    }
    assert!(
        Metadata::read(
            br#"{"name":{"en":"Bad"},"kinds":["viewer","viewer"]}"#,
            "multi"
        )
        .is_err()
    );
}

#[test]
fn installed_viewers_require_their_manifest_program_and_enabled_id() {
    let temp = tempfile::tempdir().unwrap();
    for (id, data) in [
        (
            "itinavis-outline",
            include_str!("../../../sdk/examples/outline/plugin.json"),
        ),
        (
            "itinavis-table",
            include_str!("../../../sdk/examples/table/plugin.json"),
        ),
    ] {
        let folder = temp.path().join(id);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("plugin.json"), data).unwrap();
        let program = folder.join(format!("{id}{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&program, b"fixture only").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let enabled = Registry::load(temp.path().into(), &BTreeSet::new());
        assert!(enabled.viewer_enabled(&program));
        assert!(!enabled.viewer_enabled(&folder.join("other")));
        let addon = enabled.addons().iter().find(|a| a.id == id).unwrap();
        assert_eq!(addon.kind, "viewer");
        assert!(addon.can_launch());
        assert_ne!(addon.name("ru"), addon.name("en"));
        assert_ne!(addon.name("zh-CN"), addon.name("en"));
        assert_eq!(addon.name("zh-CN"), addon.name("zh"));
        let disabled = Registry::load(temp.path().into(), &BTreeSet::from([id.into()]));
        assert!(!disabled.viewer_enabled(&program));
        assert!(!disabled.addons().iter().any(|a| a.id == id));
        std::fs::remove_file(&program).unwrap();
        let removed = Registry::load(temp.path().into(), &BTreeSet::new());
        assert!(!removed.viewer_enabled(&program));
    }
}
