//! Executable providers use versioned JSON requests. Discovery reads manifests
//! only. Installing a provider is a trust decision, not a sandbox boundary.
use super::{Entry, Metadata, Plugin, Setting, metadata::Translations};
#[path = "../../../sdk/itinavis-viewer-sdk/src/languages.rs"]
mod languages;
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Addon {
    pub api: u32,
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub program: PathBuf,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub(super) name: Translations,
    #[serde(default)]
    pub(super) description: Translations,
    #[serde(default)]
    pub(super) settings: Vec<Setting>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub optional: Vec<String>,
    pub adapter: Option<String>,
    /// A declarative language for the listed extensions, even in quick preview.
    pub syntax: Option<String>,
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn regular(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}

impl Addon {
    fn read(path: &Path, id: &str) -> Result<(Self, &'static str), &'static str> {
        let manifest = path.join("plugin.json");
        if !regular(&manifest) {
            return Err("invalid");
        }
        let mut bytes = vec![];
        File::open(manifest)
            .and_then(|f| f.take(65537).read_to_end(&mut bytes))
            .map_err(|_| "invalid")?;
        if bytes.len() > 65536 {
            return Err("invalid");
        }
        let mut addon: Self = serde_json::from_slice(&bytes).map_err(|_| "invalid")?;
        if addon.api != 1 {
            return Err("incompatible");
        }
        // Keep v1 manifests working and expose one name throughout the registry.
        match addon.kind.as_str() {
            "menu" => addon.kind = "interface".into(),
            "lister" => addon.kind = "viewer".into(),
            _ => {}
        }
        let kind = match addon.kind.as_str() {
            "interface" => "interface",
            "content" => "content",
            "viewer" => "viewer",
            "terminal" => "terminal",
            "filesystem" => "filesystem",
            "archive" => "archive",
            _ => return Err("incompatible"),
        };
        let name = addon.program.to_str().ok_or("invalid")?;
        if addon.id != id
            || !identifier(id)
            || (name.is_empty() && (addon.syntax.is_none() || addon.adapter.is_some()))
            || (name.is_empty() && !addon.settings.is_empty())
            || !addon.metadata().valid(kind)
            || name.len() > 128
            || name.starts_with('.')
            || name.ends_with('.')
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
            || addon.title.len() > 160
            || addon.title.contains(char::is_control)
            || addon
                .requires
                .iter()
                .chain(&addon.optional)
                .any(|s| !identifier(s))
            || addon.extensions.iter().any(|e| {
                e.is_empty()
                    || e.len() > 64
                    || !e
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
            || (kind == "archive" && addon.extensions.is_empty())
            || addon.syntax.as_ref().is_some_and(|id| {
                kind != "viewer" || addon.extensions.is_empty() || languages::language(id).is_none()
            })
            || !matches!(
                (kind, addon.adapter.as_deref()),
                (_, None) | ("content", Some("size-map")) | ("viewer", Some("syntax" | "manual"))
            )
        {
            return Err("invalid");
        }
        if addon.title.is_empty() {
            addon.title = addon.name.get("en").unwrap_or(&addon.id).clone();
        }
        if !name.is_empty() {
            addon.resolve_program(path)?;
        }
        // Legacy viewer IDs are reserved even when the previous flat binary
        // has been removed. An unrelated manifest must not claim their state.
        if matches!(id, "itinavis-outline" | "itinavis-table")
            && (kind != "viewer"
                || addon.adapter.as_deref() != Some("manual")
                || addon.program != path.join(format!("{id}{}", std::env::consts::EXE_SUFFIX)))
        {
            return Err("invalid");
        }
        let base = match kind {
            "terminal" => Some(Plugin::Terminal),
            "interface" => None,
            _ => Some(Plugin::Files),
        };
        if let Some(base) = base {
            addon.requires.push(base.id().into());
        }
        if kind == "viewer" {
            addon.requires.push(Plugin::Viewer.id().into());
        }
        if addon.adapter.as_deref() == Some("size-map") {
            addon.requires.push(Plugin::Analysis.id().into());
        }
        addon.requires.sort();
        addon.requires.dedup();
        Ok((addon, kind))
    }

    fn resolve_program(&mut self, path: &Path) -> Result<(), &'static str> {
        if cfg!(windows) {
            if self.program.extension().is_none() {
                self.program.set_extension("exe");
            }
            if self.program.extension() != Some(std::ffi::OsStr::new("exe")) {
                return Err("invalid");
            }
        }
        self.program = path.join(&self.program);
        if !regular(&self.program) {
            return Err("missing");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if fs::metadata(&self.program)
                .map_err(|_| "invalid")?
                .permissions()
                .mode()
                & 0o111
                == 0
            {
                return Err("invalid");
            }
        }
        Ok(())
    }

    /// Static aliases and providers embedded in another tool have no menu command.
    pub fn can_launch(&self) -> bool {
        !self.program.as_os_str().is_empty() && self.adapter.as_deref() != Some("size-map")
    }

    pub fn matches_path(&self, path: &Path) -> bool {
        self.extensions.is_empty()
            || path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| self.extensions.iter().any(|s| s.eq_ignore_ascii_case(ext)))
    }

    /// The process never inherits the GUI console. Use seekable files so a
    /// descendant retaining an output handle cannot block a pipe reader.
    pub fn invoke(&self, request: serde_json::Value, limit: usize) -> io::Result<Vec<u8>> {
        let bytes = serde_json::to_vec(&request)?;
        if bytes.len() > 65536 || !self.program.is_absolute() || !regular(&self.program) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let mut input = tempfile::tempfile()?;
        input.write_all(&bytes)?;
        input.rewind()?;
        let mut output = tempfile::tempfile()?;
        #[cfg(windows)]
        let mut command = super::compat::command(self)?;
        #[cfg(not(windows))]
        let mut command = {
            let mut command = super::helper_command(&self.program);
            command.arg("itinavis-plugin-v1");
            command
        };
        let mut child = command
            .current_dir(self.program.parent().unwrap())
            .stdin(input)
            .stdout(output.try_clone()?)
            .stderr(Stdio::null())
            .spawn()?;
        let start = Instant::now();
        let deadline = Duration::from_secs(15);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None)
                    if start.elapsed() < deadline
                        && output.metadata().is_ok_and(|m| m.len() <= limit as u64) =>
                {
                    thread::sleep(Duration::from_millis(10));
                }
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    result?;
                    return Err(if start.elapsed() >= deadline {
                        io::ErrorKind::TimedOut.into()
                    } else {
                        io::Error::other("plugin response too large")
                    });
                }
            }
        };
        if !status.success() {
            if matches!(self.adapter.as_deref(), Some("wcx" | "wfx" | "wdx")) {
                let kind = match status.code() {
                    Some(4) => io::ErrorKind::Unsupported,
                    Some(5) => io::ErrorKind::PermissionDenied,
                    Some(6) => io::ErrorKind::FileTooLarge,
                    Some(7) => io::ErrorKind::NotFound,
                    _ => io::ErrorKind::InvalidData,
                };
                return Err(kind.into());
            }
            return Err(io::Error::other(format!("{}: {status}", self.id)));
        }
        output.rewind()?;
        let mut data = Vec::new();
        output
            .take(limit.saturating_add(1) as u64)
            .read_to_end(&mut data)?;
        if data.len() > limit {
            return Err(io::Error::other("plugin response too large"));
        }
        Ok(data)
    }
}

pub(super) fn discover(
    directory: &Path,
    disabled: &BTreeSet<String>,
    entries: &mut Vec<Entry>,
) -> Vec<Addon> {
    if !directory.is_absolute() {
        return vec![];
    }
    let Ok(items) = fs::read_dir(directory) else {
        return vec![];
    };
    let mut paths: Vec<_> = items
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|ty| ty.is_dir()))
        .map(|e| e.path())
        .filter(|p| p.join("plugin.json").exists())
        .take(1024)
        .collect();
    paths.sort();
    let mut addons = Vec::new();
    let offset = entries.len();
    for path in paths {
        let Some(id) = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| identifier(s))
        else {
            continue;
        };
        // Reserve every SDK slot, including disabled, missing and platform-
        // specific providers that do not appear in this installation's list.
        if Plugin::ALL.iter().any(|p| p.id() == id) || entries.iter().any(|e| e.id == id) {
            continue;
        }
        let mut entry = Entry {
            id: id.into(),
            kind: "unknown",
            metadata: Metadata::default(),
            version: 0,
            builtin: false,
            enabled: false,
            status: "invalid",
            requires: vec![],
            optional: vec![],
            blocked_by: vec![],
        };
        match Addon::read(&path, id) {
            Err(status) => entry.status = status,
            Ok((addon, kind)) => {
                entry.kind = kind;
                entry.metadata = addon.metadata();
                entry.version = 1;
                entry.requires.clone_from(&addon.requires);
                entry.optional.clone_from(&addon.optional);
                entry.status = if disabled.contains(id) || disabled.contains("*") {
                    "disabled"
                } else {
                    "dependency"
                };
                addons.push(addon);
            }
        }
        entries.push(entry);
    }
    #[cfg(windows)]
    super::compat::discover(directory, disabled, entries, &mut addons);
    let mut ready: BTreeSet<_> = entries
        .iter()
        .filter(|e| e.enabled)
        .map(|e| e.id.clone())
        .collect();
    loop {
        let before = ready.len();
        for entry in &mut entries[offset..] {
            if entry.status != "dependency" {
                continue;
            }
            entry.blocked_by = entry
                .requires
                .iter()
                .filter(|id| !ready.contains(*id))
                .cloned()
                .collect();
            if entry.blocked_by.is_empty() {
                entry.enabled = true;
                entry.status = "ready";
                ready.insert(entry.id.clone());
            }
        }
        if ready.len() == before {
            break;
        }
    }
    addons.retain(|a| !disabled.contains(&a.id) && ready.contains(&a.id));
    addons
}

#[test]
fn syntax_rules_are_declarative_and_executable_providers_remain_explicit() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("dsl");
    fs::create_dir(&dir).unwrap();
    let manifest = |fields: serde_json::Value| {
        let mut data =
            serde_json::json!({"api":1, "id":"dsl", "kind":"lister", "extensions":["dsl"]});
        for (key, value) in fields.as_object().unwrap() {
            data[key] = value.clone();
        }
        fs::write(dir.join("plugin.json"), data.to_string()).unwrap();
    };
    manifest(serde_json::json!({"syntax":"python"}));
    let loaded = super::Registry::load(temp.path().into(), &BTreeSet::new());
    let addon = &loaded.addons()[0];
    assert_eq!(addon.kind, "viewer");
    assert!(addon.matches_path(Path::new("source.DSL")));
    assert!(!addon.matches_path(Path::new("file.rs")));
    assert!(!addon.can_launch());
    assert_eq!(addon.requires, ["files", "viewer"]);
    assert!(
        super::Registry::load(temp.path().into(), &BTreeSet::from(["dsl".into()]))
            .addons()
            .is_empty()
    );
    for fields in [
        serde_json::json!({}),
        serde_json::json!({"syntax":"bad"}),
        serde_json::json!({"syntax":"rust","kind":"content"}),
        serde_json::json!({"syntax":"rust","extensions":[]}),
        serde_json::json!({"syntax":"rust","adapter":"syntax"}),
        serde_json::json!({"adapter":"syntax","kind":"content","program":"tool"}),
    ] {
        manifest(fields);
        assert_eq!(Addon::read(&dir, "dsl").unwrap_err(), "invalid");
    }
    let file = format!("tool{}", std::env::consts::EXE_SUFFIX);
    let program = dir.join(&file);
    fs::write(&program, b"not run on discovery").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    }
    manifest(serde_json::json!({"adapter":"syntax","program":file,"syntax":"rust"}));
    let (addon, _) = Addon::read(&dir, "dsl").unwrap();
    assert!(addon.can_launch());
    assert_eq!(addon.requires, ["files", "viewer"]);
}
