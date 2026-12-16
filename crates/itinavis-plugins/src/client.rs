//! Lightweight calls for native providers. An unbound DLL cannot fall back
//! to loading a second registry, even if it is run from a different profile.
pub use super::Plugin;
use super::bridge;
use std::{
    ffi::{CStr, c_void},
    io,
    path::Path,
    sync::OnceLock,
};

struct Local {
    dispatch: bridge::Dispatch,
    resolve: fn(Plugin, &CStr) -> Option<*const c_void>,
}

static LOCAL: OnceLock<Local> = OnceLock::new();

// Only hosts initialize this table. It also lets a standalone host call
// an SDK client directly without embedding the discovery code in each DLL.
pub(super) fn install_local() {
    LOCAL.get_or_init(|| Local {
        dispatch: |id, op, key, data| match (op, data) {
            (0, _) => super::require(id).map(|()| 0),
            (_, Some(bytes)) => super::dispatch_bytes(id, op, bytes),
            _ => super::dispatch(id, op, key),
        },
        resolve: |id, name| {
            let registry = super::registry();
            if registry.active & id.bit() == 0 {
                return None;
            }
            super::services::resolve(registry, id, name)
        },
    });
}

pub(super) fn local_symbol(id: Plugin, name: &CStr) -> Option<*const c_void> {
    (LOCAL.get()?.resolve)(id, name)
}

fn host() -> io::Result<bridge::Dispatch> {
    bridge::host()
        .or_else(|| LOCAL.get().map(|local| local.dispatch))
        .ok_or_else(|| io::ErrorKind::Unsupported.into())
}

pub fn require(id: Plugin) -> io::Result<()> {
    host()?(id, 0, 0, None).map(|_| ())
}

pub fn dispatch(id: Plugin, op: u32, key: u64) -> io::Result<u64> {
    host()?(id, op, key, None)
}

pub fn dispatch_bytes(id: Plugin, op: u32, data: &[u8]) -> io::Result<u64> {
    host()?(id, op, 0, Some(data))
}

/// Start with the same restricted environment as the host. A native
/// provider receives helper settings explicitly through its operation ABI.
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
    command
}
