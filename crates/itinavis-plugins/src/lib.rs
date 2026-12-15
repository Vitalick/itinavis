//! Built-in application features and optional native providers share one
//! dependency graph. Only providers need a library in the plugins directory.
mod addon;
mod bridge;
#[cfg(windows)]
pub mod compat;
#[doc(hidden)]
pub use bridge::{HostQuery, install_bridge};
#[path = "../../../sdk/native/import.rs"]
pub mod import;
mod metadata;
mod native;
mod settings;
use metadata::Metadata;
pub use metadata::{Choice, Setting};
pub use settings::{Settings, save_settings, settings, settings_json};
#[path = "../../../sdk/native/plugin.rs"]
#[allow(dead_code)]
mod sdk;
pub use addon::Addon;
pub use sdk::{Plugin, symbol};
// Metadata for missing and disabled modules only. Loaded modules supply
// their current requirements and optional integrations over the live ABI.
include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

impl Plugin {
    pub fn builtin(self) -> bool {
        use Plugin::*;
        matches!(
            self,
            Files
                | Terminal
                | LocalTerminal
                | Raw
                | Serial
                | Telnet
                | Rclone
                | Viewer
                | Editor
                | Transfers
                | Search
        )
    }

    pub fn library_name(self) -> String {
        format!(
            "{}-{}.{}",
            self.kind(),
            self.id(),
            std::env::consts::DLL_EXTENSION
        )
    }

    fn supported(self) -> bool {
        !matches!(self, Self::Pdf | Self::Compat) || cfg!(windows)
    }

    fn routes(self, op: u32, route: &str) -> bool {
        use Plugin::*;
        match (self, op) {
            (Search, sdk::CLI) => route == "search",
            (Transfers, sdk::CLI) => matches!(route, "copy" | "move" | "compare" | "sync" | "run"),
            (Rclone, sdk::SCHEME) => route == "rclone",
            (Raw, sdk::SCHEME) => route == "tcp",
            (Telnet, sdk::SCHEME) => route == "telnet",
            _ => false,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Entry {
    pub id: String,
    pub kind: &'static str,
    pub builtin: bool,
    pub version: u64,
    pub enabled: bool,
    pub status: &'static str,
    pub requires: Vec<String>,
    pub optional: Vec<String>,
    pub blocked_by: Vec<String>,
    #[serde(flatten)]
    metadata: Metadata,
}

impl Entry {
    /// Keep the ID independent of the platform filename and the displayed name.
    pub fn native_plugin(&self) -> Option<Plugin> {
        Plugin::ALL
            .iter()
            .copied()
            .find(|p| !p.builtin() && p.id() == self.id)
    }

    pub fn configurable(&self) -> bool {
        !self.builtin
            || Plugin::ALL.iter().any(|p| {
                p.id() == self.id
                    && !matches!(p, Plugin::Files | Plugin::Terminal | Plugin::LocalTerminal)
            })
    }
}

pub struct Registry {
    entries: Vec<Entry>,
    modules: Vec<(Plugin, native::Module)>,
    addons: Vec<Addon>,
    active: u64,
    pub directory: PathBuf,
}

fn names(bits: u64) -> Vec<String> {
    Plugin::ALL
        .iter()
        .filter(|p| p.bit() & bits != 0)
        .map(|p| p.id().to_owned())
        .collect()
}

fn directory() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let mut folder = exe.parent().ok_or(io::ErrorKind::NotFound)?;
    // Cargo puts test harnesses and integration binaries below the profile.
    // Installed programs always use the folder of the actual executable.
    if std::env::var_os("CARGO_MANIFEST_DIR").is_some() {
        if folder.ends_with("deps") {
            folder = folder.parent().unwrap_or(folder);
        } else if folder.ends_with("out")
            && let Some(base) = folder.ancestors().find(|p| p.ends_with("build"))
            && let Some(profile) = base.parent()
        {
            folder = profile;
        }
    }
    Ok(folder.join("plugins"))
}

pub fn disabled() -> io::Result<BTreeSet<String>> {
    itinavis_config::read_json(&itinavis_config::config_file("plugins-disabled.json")?)
}

/// Keep shell and cloud credentials out of non-terminal helpers. This
/// reduces accidental disclosure but is not an OS process sandbox.
pub fn helper_command(program: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.env_clear();
    for key in [
        "SystemRoot",
        "WINDIR",
        "SystemDrive",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "PATH",
        "TEMP",
        "TMP",
        "TMPDIR",
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    // Apply preferences only to the exact registered executable. Unrelated
    // tools never inherit the host's environment or other plugins' settings.
    if let Some(registry) = REGISTRY.get()
        && let Some(json) = registry
            .addons()
            .iter()
            .find(|a| a.program == program && a.program.is_absolute())
            .and_then(Addon::settings_json)
    {
        command.env("ITINAVIS_PLUGIN_SETTINGS", json);
    }
    command
}

pub fn save_disabled(ids: &BTreeSet<String>) -> io::Result<()> {
    itinavis_config::write_json(&itinavis_config::config_file("plugins-disabled.json")?, ids)
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(|| {
        let mut excluded = disabled().unwrap_or_else(|_| BTreeSet::from(["*".to_owned()]));
        if let Ok(value) = std::env::var("ITINAVIS_DISABLE_PLUGINS") {
            excluded.extend(value.split(',').map(|s| s.trim().to_owned()));
        }
        Registry::load(directory().unwrap_or_default(), &excluded)
    })
}

pub fn enabled(plugin: Plugin) -> bool {
    if let Some(host) = bridge::host() {
        return host(plugin, 0, 0, None).is_ok();
    }
    registry().active & plugin.bit() != 0
}

/// Resolve an operation only in an enabled, ABI-checked module retained
/// by the process registry for the full lifetime of the program.
///
/// # Safety
/// T must be the exact C function pointer type of the named SDK operation.
pub unsafe fn native_symbol<T: Copy>(plugin: Plugin, name: &[u8]) -> Option<T> {
    let module = handler(plugin, 0x100).ok()?;
    // SAFETY: caller provides the SDK signature. Registry owns the library.
    unsafe { module.symbol(name) }
}

fn handler(plugin: Plugin, op: u32) -> io::Result<&'static native::Module> {
    if op < 0x100 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    require(plugin)?;
    registry()
        .modules
        .iter()
        .find(|(id, _)| *id == plugin)
        .map(|(_, m)| m)
        .ok_or_else(|| io::ErrorKind::Unsupported.into())
}

pub fn dispatch(plugin: Plugin, op: u32, key: u64) -> io::Result<u64> {
    if let Some(host) = bridge::host() {
        return host(plugin, op, key, None);
    }
    Ok(handler(plugin, op)?.query(op, key))
}

pub fn dispatch_bytes(plugin: Plugin, op: u32, input: &[u8]) -> io::Result<u64> {
    if let Some(host) = bridge::host() {
        return host(plugin, op, 0, Some(input));
    }
    handler(plugin, op)?.bytes(op, input)
}

pub fn require(plugin: Plugin) -> io::Result<()> {
    if enabled(plugin) {
        return Ok(());
    }
    if bridge::host().is_some() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let entry = registry()
        .entries
        .iter()
        .find(|e| e.id == plugin.id())
        .ok_or(io::ErrorKind::Unsupported)?;
    let mut message = format!("plugin {}: {}", entry.id, entry.status);
    if !entry.blocked_by.is_empty() {
        message.push_str(&format!(" ({})", entry.blocked_by.join(", ")));
    }
    Err(io::Error::new(io::ErrorKind::Unsupported, message))
}

pub fn provider(scheme: &str) -> Option<Plugin> {
    let loaded = registry();
    Plugin::ALL
        .iter()
        .copied()
        .find(|&id| loaded.handles(id, sdk::SCHEME, scheme))
}

pub fn supports(plugin: Plugin, command: &str) -> bool {
    if plugin == Plugin::Files {
        return enabled(plugin)
            && matches!(
                command,
                "list" | "stat" | "mkdir" | "rename" | "chmod" | "delete"
            );
    }
    registry().handles(plugin, sdk::CLI, command)
}

pub fn menu_action(plugin: Plugin, action: &str) -> bool {
    if plugin.builtin() {
        return enabled(plugin);
    }
    registry().handles(plugin, sdk::MENU, action)
}

impl Registry {
    pub fn addons(&self) -> &[Addon] {
        &self.addons
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn handles(&self, plugin: Plugin, kind: u32, action: &str) -> bool {
        if self.active & plugin.bit() == 0 {
            return false;
        }
        if plugin.builtin() {
            return plugin.routes(kind, action);
        }
        self.modules
            .iter()
            .any(|(id, module)| *id == plugin && module.query(kind, sdk::symbol(action)) == 1)
    }

    fn load(directory: PathBuf, disabled: &BTreeSet<String>) -> Self {
        let mut entries = Vec::new();
        let mut modules = Vec::new();
        let mut pending = Vec::new();
        let supported = Plugin::ALL.iter().copied().filter(|id| id.supported());
        for id in supported.clone() {
            let (mut required, mut optional) = bundled_dependencies(id);
            let mut metadata = Metadata::builtin(id);
            let mut version = 0;
            let status = if disabled.contains(id.id()) || (!id.builtin() && disabled.contains("*"))
            {
                "disabled"
            } else if id.builtin() {
                "ready"
            } else {
                match native::Module::load(&directory, id) {
                    Ok(module) => {
                        version = module.query(sdk::REVISION, 0);
                        required = module.query(sdk::REQUIRES, 0);
                        optional = module.query(sdk::OPTIONAL, 0);
                        metadata = module.metadata.clone();
                        modules.push((id, module));
                        "ready"
                    }
                    Err(reason) => reason,
                }
            };
            if status == "ready" {
                pending.push((id.bit(), required));
            }
            entries.push(Entry {
                id: id.id().to_owned(),
                kind: id.kind(),
                metadata,
                builtin: id.builtin(),
                version,
                status,
                enabled: false,
                requires: names(required),
                optional: names(optional),
                blocked_by: Vec::new(),
            });
        }
        let active = resolve(&pending);
        for (entry, id) in entries.iter_mut().zip(supported) {
            entry.enabled = active & id.bit() != 0;
            if !entry.enabled && entry.status == "ready" {
                entry.status = "dependency";
                entry.blocked_by = entry
                    .requires
                    .iter()
                    .filter(|name| {
                        Plugin::ALL
                            .iter()
                            .any(|p| p.id() == **name && active & p.bit() == 0)
                    })
                    .cloned()
                    .collect();
            }
        }
        for (name, needs) in [
            ("itinavis-outline", Plugin::Viewer),
            ("itinavis-table", Plugin::Viewer),
        ] {
            if !directory.is_absolute()
                || directory.join(name).join("plugin.json").exists()
                || !directory
                    .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
                    .is_file()
            {
                continue;
            }
            let status = if disabled.contains(name) || disabled.contains("*") {
                "disabled"
            } else if active & needs.bit() == 0 {
                "dependency"
            } else {
                "ready"
            };
            entries.push(Entry {
                id: name.into(),
                builtin: false,
                version: 1,
                kind: "viewer",
                metadata: Metadata::fallback("viewer"),
                enabled: status == "ready",
                status,
                requires: vec![needs.id().to_owned()],
                optional: vec![],
                blocked_by: if status == "dependency" {
                    vec![needs.id().to_owned()]
                } else {
                    vec![]
                },
            });
        }
        let addons = addon::discover(&directory, disabled, &mut entries);
        Self {
            entries,
            modules,
            active,
            directory,
            addons,
        }
    }

    /// Explicit paths to third-party viewers are handled by the viewer SDK.
    pub fn viewer_enabled(&self, path: &Path) -> bool {
        if self.active & Plugin::Viewer.bit() == 0 {
            return false;
        }
        let Ok(relative) = path.strip_prefix(&self.directory) else {
            return true;
        };
        #[cfg(windows)]
        if path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("wlx") || s.eq_ignore_ascii_case("wlx64"))
        {
            return self
                .addons
                .iter()
                .any(|a| a.program == path && a.adapter.as_deref() == Some("wlx"));
        }
        if let Some(folder) = relative
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
        {
            if matches!(folder, "itinavis-outline" | "itinavis-table") {
                return self
                    .addons
                    .iter()
                    .any(|a| a.id == folder && a.program == path);
            }
            return !self
                .entries
                .iter()
                .any(|entry| entry.id == folder && !entry.enabled);
        }
        let name = relative
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        !matches!(name, "itinavis-outline" | "itinavis-table")
            || self.entries.iter().any(|e| e.id == name && e.enabled)
    }
}

// Least fixed point: missing prerequisites and cycles cannot activate a
// component. Unrelated components are independent of discovery order.
fn resolve(pending: &[(u64, u64)]) -> u64 {
    let mut active = 0;
    loop {
        let previous = active;
        for &(id, required) in pending {
            if required & !active == 0 {
                active |= id;
            }
        }
        if active == previous {
            return active;
        }
    }
}

#[cfg(test)]
mod tests;
