//! Discovery never runs foreign library code in the application process.
use super::{Addon, Entry, PluginHost, init_worker, worker_environment};
use crate::Plugin;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{ERROR_BAD_EXE_FORMAT, ERROR_EXE_MACHINE_TYPE_MISMATCH},
    System::{
        Diagnostics::Debug::{
            IMAGE_FILE_DLL, IMAGE_NT_OPTIONAL_HDR32_MAGIC, IMAGE_NT_OPTIONAL_HDR64_MAGIC,
        },
        SystemInformation::{
            IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64, IMAGE_FILE_MACHINE_ARMNT,
            IMAGE_FILE_MACHINE_I386,
        },
    },
};
// Compare with the host process, which may itself be running under emulation.
fn host_machine() -> io::Result<u16> {
    match std::env::consts::ARCH {
        "x86" => Ok(IMAGE_FILE_MACHINE_I386),
        "x86_64" => Ok(IMAGE_FILE_MACHINE_AMD64),
        "aarch64" => Ok(IMAGE_FILE_MACHINE_ARM64),
        "arm" => Ok(IMAGE_FILE_MACHINE_ARMNT),
        _ => Err(io::ErrorKind::Unsupported.into()),
    }
}

fn format(path: &Path) -> Option<(&'static str, &'static str)> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "wcx" | "wcx64" => Some(("wcx", "archive")),
        "wfx" | "wfx64" => Some(("wfx", "filesystem")),
        "wlx" | "wlx64" => Some(("wlx", "viewer")),
        "wdx" | "wdx64" => Some(("wdx", "content")),
        _ => None,
    }
}

fn candidates(directory: &Path, nested: bool, files: &mut Vec<PathBuf>) {
    let Ok(items) = fs::read_dir(directory) else {
        return;
    };
    for item in items.flatten().take(4096) {
        if files.len() == 1024 {
            break;
        }
        let Ok(ty) = item.file_type() else { continue };
        let path = item.path();
        if ty.is_file() && format(&path).is_some() {
            files.push(path);
        } else if nested && ty.is_dir() && !path.join("plugin.json").exists() {
            candidates(&path, false, files);
        }
    }
}

pub(crate) struct Host;

impl PluginHost for Host {
    const SUPPORTS_COMPAT: bool = true;

    fn resolve_program(path: &Path, program: &mut PathBuf) -> Result<(), &'static str> {
        if program.extension().is_none() {
            program.set_extension("exe");
        }
        if program.extension() != Some(std::ffi::OsStr::new("exe")) {
            return Err("invalid");
        }
        super::resolve_regular(path, program)
    }

    fn is_legacy_viewer(path: &Path) -> bool {
        matches!(format(path), Some(("wlx", _)))
    }

    /// Read only the DOS header, PE signature, COFF header and optional header magic.
    fn check_architecture(path: &Path) -> io::Result<()> {
        let mut file = std::fs::File::open(path)?;
        let mut dos = [0; 64];
        file.read_exact(&mut dos)?;
        let offset = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]);
        if &dos[..2] != b"MZ" || offset < 64 {
            return Err(io::Error::from_raw_os_error(ERROR_BAD_EXE_FORMAT as i32));
        }
        let mut pe = [0; 26];
        file.seek(SeekFrom::Start(u64::from(offset)))?;
        file.read_exact(&mut pe)?;
        let word = |i: usize| u16::from_le_bytes([pe[i], pe[i + 1]]);
        let optional_size = word(20);
        if &pe[..4] != b"PE\0\0"
            || optional_size < 2
            || word(22) & IMAGE_FILE_DLL == 0
            || u64::from(offset) + 24 + u64::from(optional_size) > file.metadata()?.len()
        {
            return Err(io::Error::from_raw_os_error(ERROR_BAD_EXE_FORMAT as i32));
        }
        let magic = if cfg!(target_pointer_width = "64") {
            IMAGE_NT_OPTIONAL_HDR64_MAGIC
        } else {
            IMAGE_NT_OPTIONAL_HDR32_MAGIC
        };
        if word(4) != host_machine()? || word(24) != magic {
            return Err(io::Error::from_raw_os_error(
                ERROR_EXE_MACHINE_TYPE_MISMATCH as i32,
            ));
        }
        Ok(())
    }

    fn discover(
        directory: &Path,
        disabled: &BTreeSet<String>,
        entries: &mut Vec<Entry>,
        addons: &mut Vec<Addon>,
    ) {
        let mut files = vec![];
        candidates(directory, true, &mut files);
        files.sort();
        let mut found = BTreeMap::new();
        for path in files {
            let Some((adapter, kind)) = format(&path) else {
                continue;
            };
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let mut slug = stem
                .to_ascii_lowercase()
                .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
            if slug.len() > 59 || slug.trim_matches('-').is_empty() {
                let hash = stem.bytes().fold(0x811c9dc5u32, |h, b| {
                    (h ^ u32::from(b)).wrapping_mul(0x01000193)
                });
                slug = format!("{hash:08x}");
            }
            let id = format!("{adapter}-{slug}");
            if entries.iter().any(|e| e.id == id) {
                continue;
            }
            let status = match Self::check_architecture(&path) {
                Err(e) if e.raw_os_error() == Some(ERROR_EXE_MACHINE_TYPE_MISMATCH as i32) => {
                    "incompatible"
                }
                Err(_) => "invalid",
                Ok(()) if disabled.contains("*") || disabled.contains(&id) => "disabled",
                Ok(()) => "dependency",
            };
            // One distribution can contain several CPU variants. Never let a
            // foreign binary shadow a matching DLL, regardless of its suffix.
            if found.get(&id).is_some_and(|(entry, _): &(Entry, Addon)| {
                matches!(entry.status, "dependency" | "disabled")
            }) {
                continue;
            }
            let mut requires = vec!["compat".into(), "files".into()];
            if kind == "viewer" {
                requires.push("viewer".into());
            }
            let title = format!("{} · {stem}", adapter.to_ascii_uppercase());
            let addon = Addon {
                api: 1,
                id: id.clone(),
                program: path,
                kind: kind.into(),
                title,
                name: Default::default(),
                description: Default::default(),
                settings: vec![],
                requires: requires.clone(),
                optional: vec![],
                extensions: vec![],
                adapter: Some(adapter.into()),
                syntax: None,
            };
            let entry = Entry {
                id: id.clone(),
                kind,
                builtin: false,
                enabled: false,
                status,
                version: 1,
                requires,
                optional: vec![],
                blocked_by: vec![],
                metadata: addon.metadata(),
            };
            found.insert(id, (entry, addon));
        }
        for (entry, addon) in found.into_values() {
            if entry.status == "dependency" {
                addons.push(addon);
            }
            entries.push(entry);
        }
    }

    fn command(addon: &Addon) -> io::Result<std::process::Command> {
        let mut command = if let Some((adapter, _)) = format(&addon.program) {
            if adapter == "wlx" || addon.adapter.as_deref() != Some(adapter) {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let cli = crate::directory()?
                .parent()
                .ok_or(io::ErrorKind::NotFound)?
                .join("itinavis-cli.exe");
            let mut cmd = crate::helper_command(&cli);
            worker_environment(&mut cmd);
            cmd.arg("--itinavis-compat").arg(&addon.id);
            cmd
        } else {
            super::addon_command(addon)
        };
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
        Ok(command)
    }

    fn run_worker(id: &str) -> io::Result<u8> {
        use std::os::windows::ffi::OsStrExt;
        init_worker()?;
        let addon = crate::registry()
            .addons()
            .iter()
            .find(|a| a.id == id && matches!(a.adapter.as_deref(), Some("wcx" | "wfx" | "wdx")))
            .ok_or(io::ErrorKind::Unsupported)?;
        let path: Vec<_> = addon.program.as_os_str().encode_wide().collect();
        type Invoke = unsafe extern "C" fn(*const u16, usize) -> u8;
        // SAFETY: this is the v1 adapter's exact signature and it borrows the
        // validated, absolute path synchronously for the life of this worker.
        unsafe {
            let invoke = crate::native_symbol::<Invoke>(Plugin::Compat, b"itinavis_compat_v1\0")
                .ok_or(io::ErrorKind::Unsupported)?;
            Ok(invoke(path.as_ptr(), path.len()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wlx_compatibility_uses_the_dll_header_not_the_suffix() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("viewer.wlx");
        let check = |bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            Host::check_architecture(&path)
        };
        let machine = host_machine().unwrap();
        let other_machine = match machine {
            IMAGE_FILE_MACHINE_AMD64 => IMAGE_FILE_MACHINE_ARM64,
            IMAGE_FILE_MACHINE_ARM64 => IMAGE_FILE_MACHINE_AMD64,
            IMAGE_FILE_MACHINE_ARMNT => IMAGE_FILE_MACHINE_I386,
            _ => IMAGE_FILE_MACHINE_ARMNT,
        };
        let (magic, wrong_magic) = if cfg!(target_pointer_width = "64") {
            (IMAGE_NT_OPTIONAL_HDR64_MAGIC, IMAGE_NT_OPTIONAL_HDR32_MAGIC)
        } else {
            (IMAGE_NT_OPTIONAL_HDR32_MAGIC, IMAGE_NT_OPTIONAL_HDR64_MAGIC)
        };
        let mut bytes = [0; 512];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60..64].copy_from_slice(&256_u32.to_le_bytes());
        bytes[256..260].copy_from_slice(b"PE\0\0");
        bytes[260..262].copy_from_slice(&machine.to_le_bytes());
        bytes[276..278].copy_from_slice(&224_u16.to_le_bytes());
        bytes[278..280].copy_from_slice(&IMAGE_FILE_DLL.to_le_bytes());
        bytes[280..282].copy_from_slice(&magic.to_le_bytes());
        check(&bytes).unwrap();
        for (index, word) in [(260, other_machine), (280, wrong_magic)] {
            let mut foreign = bytes;
            foreign[index..index + 2].copy_from_slice(&word.to_le_bytes());
            assert_eq!(
                check(&foreign).unwrap_err().raw_os_error(),
                Some(ERROR_EXE_MACHINE_TYPE_MISMATCH as i32)
            );
        }
        assert!(check(&bytes[..281]).is_err());
        assert!(check(&bytes[..300]).is_err());
        for index in [0, 256, 279] {
            let mut malformed = bytes;
            malformed[index] = 0;
            assert_eq!(
                check(&malformed).unwrap_err().raw_os_error(),
                Some(ERROR_BAD_EXE_FORMAT as i32)
            );
        }
        bytes[60..64].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(check(&bytes).is_err());
    }
}
