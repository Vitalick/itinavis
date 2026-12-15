//! User-configurable, non-secret plugin preferences. A module only receives
//! its own declared fields. Disabled and uninstalled plugins keep their saved
//! preferences without exposing stale or unknown fields to a new version.
use super::{Entry, Plugin, registry, sdk};
use serde_json::Value;
use std::{collections::BTreeMap, io, path::Path, sync::RwLock};

type Fields = BTreeMap<String, Value>;
pub type Settings = BTreeMap<String, Fields>;
static CURRENT: RwLock<Option<Settings>> = RwLock::new(None);

fn effective(entries: &[Entry], saved: &Settings) -> Settings {
    let mut result = Settings::new();
    for entry in entries.iter().filter(|e| !e.settings().is_empty()) {
        let mut fields = Fields::new();
        for field in entry.settings() {
            let value = saved
                .get(&entry.id)
                .and_then(|values| values.get(&field.key))
                .or_else(|| {
                    let legacy = match (entry.id.as_str(), field.key.as_str()) {
                        ("markdown", "line_numbers") => "itinavis-outline",
                        ("table", "cell_width") => "itinavis-table",
                        _ => return None,
                    };
                    saved.get(legacy)?.get(&field.key)
                })
                .filter(|value| field.accepts(value))
                .unwrap_or(&field.default);
            fields.insert(field.key.clone(), value.clone());
        }
        result.insert(entry.id.clone(), fields);
    }
    result
}

fn write(path: &Path, entries: &[Entry], draft: &Settings) -> io::Result<Settings> {
    let mut saved: Settings = itinavis_config::read_json(path)?;
    for (id, fields) in draft {
        let Some(entry) = entries.iter().find(|e| e.id == *id) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        for (key, value) in fields {
            if !entry
                .settings()
                .iter()
                .any(|f| f.key == *key && f.accepts(value))
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{id}.{key}"),
                ));
            }
            saved
                .entry(id.clone())
                .or_default()
                .insert(key.clone(), value.clone());
        }
    }
    itinavis_config::write_json(path, &saved)?;
    Ok(effective(entries, &saved))
}

fn with_current<T>(f: impl FnOnce(&Settings) -> T) -> io::Result<T> {
    if let Some(current) = CURRENT.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return Ok(f(current));
    }
    let entries = registry().entries();
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    if current.is_none() {
        let path = itinavis_config::config_file("plugin-settings.json")?;
        let saved = itinavis_config::read_json(&path)?;
        *current = Some(effective(entries, &saved));
    }
    Ok(f(current.as_ref().unwrap()))
}

/// An independent draft with validated defaults and overrides.
pub fn settings() -> io::Result<Settings> {
    with_current(Clone::clone)
}

/// Publish new values only after the atomic profile write has succeeded.
pub fn save_settings(draft: &Settings) -> io::Result<()> {
    let entries = registry().entries();
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    let path = itinavis_config::config_file("plugin-settings.json")?;
    *current = Some(write(&path, entries, draft)?);
    Ok(())
}

pub fn settings_json(id: &str) -> Option<String> {
    with_current(|current| serde_json::to_string(current.get(id)?).ok()).ok()?
}

impl super::Addon {
    pub fn settings_json(&self) -> Option<String> {
        if self.settings.is_empty() {
            return None;
        }
        settings_json(&self.id)
    }
}

type Bind = unsafe extern "C" fn(sdk::SettingsQuery);

pub(super) fn bind(module: &super::native::Module) -> Result<(), &'static str> {
    // SAFETY: the SDK specifies a process-lifetime callback and a fixed C ABI.
    let bind =
        unsafe { module.symbol::<Bind>(b"itinavis_bind_settings_v1\0") }.ok_or("incompatible")?;
    // SAFETY: binding stores the callback without invoking it during discovery.
    unsafe { bind(query) };
    Ok(())
}

unsafe extern "C" fn query(
    slot: u64,
    key: *const u8,
    len: usize,
    output: *mut u8,
    capacity: usize,
) -> usize {
    if key.is_null() || len > 64 || output.is_null() || super::REGISTRY.get().is_none() {
        return usize::MAX;
    }
    // SAFETY: the module lends a readable key for this synchronous invocation.
    let Ok(key) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(key, len) }) else {
        return usize::MAX;
    };
    let Some(id) = Plugin::ALL.iter().find(|id| id.bit() == slot) else {
        return usize::MAX;
    };
    with_current(|settings| {
        let value = match settings.get(id.id())?.get(key)? {
            Value::String(s) => s.as_str(),
            Value::Bool(true) => "true",
            Value::Bool(false) => "false",
            _ => return None,
        };
        if value.len() > capacity {
            return None;
        }
        // SAFETY: the caller lends an exclusive output buffer of this capacity.
        unsafe { std::ptr::copy_nonoverlapping(value.as_ptr(), output, value.len()) };
        Some(value.len())
    })
    .ok()
    .flatten()
    .unwrap_or(usize::MAX)
}

#[test]
fn installed_native_settings_take_effect_after_save() {
    // Both the profile root and the ABI callback are process singletons.
    // A child keeps these settings entirely separate from real profiles.
    const CHILD: &str = "ITINAVIS_TEST_NATIVE_PREFERENCES";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "settings::installed_native_settings_take_effect_after_save",
            ])
            .env(CHILD, "1")
            .env_remove("ITINAVIS_DISABLE_PLUGINS")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    itinavis_config::set_workspace(temp.path().to_owned()).unwrap();
    assert!(super::enabled(Plugin::Image));
    // SAFETY: this test exercises the identical permanent callback installed
    // in the actual image module, from a private copy of the native SDK.
    unsafe { sdk::bind_settings(Plugin::Image, query) };
    assert_eq!(sdk::setting_bool("auto_orientation"), Some(true));
    assert_eq!(sdk::setting("unknown"), None);
    let mut draft = settings().unwrap();
    draft
        .get_mut("image")
        .unwrap()
        .insert("auto_orientation".into(), false.into());
    assert_eq!(sdk::setting_bool("auto_orientation"), Some(true));
    save_settings(&draft).unwrap();
    assert_eq!(sdk::setting_bool("auto_orientation"), Some(false));
    let profile = itinavis_config::config_file("plugin-settings.json").unwrap();
    assert!(profile.starts_with(temp.path().canonicalize().unwrap()));
    assert_eq!(
        itinavis_config::read_json::<Settings>(&profile).unwrap()["image"]["auto_orientation"],
        false
    );
    draft
        .get_mut("image")
        .unwrap()
        .insert("auto_orientation".into(), "invalid".into());
    assert!(save_settings(&draft).is_err());
    assert_eq!(sdk::setting_bool("auto_orientation"), Some(false));
}

#[test]
fn profile_defaults_edits_and_rejected_drafts_are_atomic() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("file-info");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(
        folder.join("plugin.json"),
        include_str!("../../../sdk/itinavis-plugin-sdk/examples/plugin.json"),
    )
    .unwrap();
    let program = folder.join(format!("file-info{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&program, b"fixture only").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    let loaded = super::Registry::load(temp.path().into(), &Default::default());
    let fields = loaded
        .entries()
        .iter()
        .find(|e| e.id == "file-info")
        .unwrap()
        .settings();
    assert_eq!(fields[0].name("ru-RU"), "Подпись перед именем");
    assert_eq!(fields[2].choices[0].name("fr"), "Bytes");
    let path = temp.path().join("settings.json");
    let old =
        serde_json::json!({"not-installed":{"old":true},"file-info":{"units":"bad","stale":true}});
    itinavis_config::write_json(&path, &old).unwrap();
    let mut draft = effective(
        loaded.entries(),
        &itinavis_config::read_json(&path).unwrap(),
    );
    assert_eq!(draft["file-info"]["units"], "bytes");
    assert!(!draft["file-info"].contains_key("stale"));
    let values = draft.get_mut("file-info").unwrap();
    values.insert("prefix".into(), "Имя ".into());
    values.insert("units".into(), "kib".into());
    values.insert("file_name_only".into(), true.into());
    let committed = write(&path, loaded.entries(), &draft).unwrap();
    assert_eq!(draft, committed);
    let disk: Settings = itinavis_config::read_json(&path).unwrap();
    assert_eq!(disk["not-installed"]["old"], true);
    assert_eq!(effective(loaded.entries(), &disk), draft);
    for (key, value) in [
        ("prefix", Value::String("x".repeat(1025))),
        ("prefix", "bad\n".into()),
        ("units", "invalid".into()),
        ("file_name_only", "true".into()),
        ("extra", true.into()),
    ] {
        let mut bad = draft.clone();
        bad.get_mut("file-info").unwrap().insert(key.into(), value);
        assert!(write(&path, loaded.entries(), &bad).is_err());
        assert_eq!(itinavis_config::read_json::<Settings>(&path).unwrap(), disk);
    }
}
