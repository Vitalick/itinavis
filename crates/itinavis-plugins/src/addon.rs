//! Executable providers use versioned JSON requests. Discovery reads manifests
//! only. Installing a provider is a trust decision, not a sandbox boundary.
use super::{Entry, Plugin};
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
    pub program: PathBuf,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub optional: Vec<String>,
    pub adapter: Option<String>,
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
        if addon.kind == "menu" {
            addon.kind = "interface".into();
        }
        let kind = match addon.kind.as_str() {
            "interface" => "interface",
            "content" => "content",
            "lister" => "lister",
            "terminal" => "terminal",
            "filesystem" => "filesystem",
            "archive" => "archive",
            _ => return Err("incompatible"),
        };
        let name = addon.program.to_str().ok_or("invalid")?;
        if addon.id != id
            || !identifier(id)
            || name.is_empty()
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
            || addon
                .adapter
                .as_deref()
                .is_some_and(|adapter| adapter != "size-map" || kind != "content")
        {
            return Err("invalid");
        }
        if addon.title.is_empty() {
            addon.title.clone_from(&addon.id);
        }
        if cfg!(windows) {
            if addon.program.extension().is_none() {
                addon.program.set_extension("exe");
            }
            if addon.program.extension() != Some(std::ffi::OsStr::new("exe")) {
                return Err("invalid");
            }
        }
        addon.program = path.join(addon.program);
        if !regular(&addon.program) {
            return Err("missing");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if fs::metadata(&addon.program)
                .map_err(|_| "invalid")?
                .permissions()
                .mode()
                & 0o111
                == 0
            {
                return Err("invalid");
            }
        }
        let base = match kind {
            "terminal" => Some(Plugin::Terminal),
            "interface" => None,
            _ => Some(Plugin::Files),
        };
        if let Some(base) = base {
            addon.requires.push(base.id().into());
        }
        if kind == "lister" {
            addon.requires.push(Plugin::Viewer.id().into());
        }
        if addon.adapter.is_some() {
            addon.requires.push(Plugin::Analysis.id().into());
        }
        addon.requires.sort();
        addon.requires.dedup();
        Ok((addon, kind))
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
        let mut command = super::helper_command(&self.program);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .arg("itinavis-plugin-v1")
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
        if matches!(id, "itinavis-outline" | "itinavis-table") || entries.iter().any(|e| e.id == id)
        {
            continue;
        }
        let mut entry = Entry {
            id: id.into(),
            kind: "interface",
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
    addons.retain(|a| ready.contains(&a.id));
    addons
}
