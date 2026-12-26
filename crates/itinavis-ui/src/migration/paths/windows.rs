use super::*;

pub(super) struct Native;
impl ImportPaths for Native {
    #[cfg(not(test))]
    fn suggested() -> String {
        use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
        for root in [CURRENT_USER, LOCAL_MACHINE] {
            if let Ok(value) = root
                .open(r"Software\Ghisler\Total Commander")
                .and_then(|k| k.get_string("IniFileName"))
                && !value.is_empty()
            {
                let path = crate::migration::reader::expand(&value);
                if path.is_file() {
                    return path.display().to_string();
                }
            }
        }
        std::env::var_os("APPDATA")
            .map(|p| {
                std::path::PathBuf::from(p)
                    .join(r"GHISLER\wincmd.ini")
                    .display()
                    .to_string()
            })
            .unwrap_or_default()
    }

    fn local_root(path: &Path) -> bool {
        use std::path::Prefix;
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return false;
        };
        let root = [letter as u16, 58, 92, 0];
        // SAFETY: root is a NUL-terminated drive root, valid for this call.
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) } != 3 {
            return false;
        }
        if path.to_string_lossy()[2..].contains(':') {
            return false;
        }
        true
    }

    fn directory(meta: &fs::Metadata) -> bool {
        use std::os::windows::fs::MetadataExt;
        meta.is_dir() && meta.file_attributes() & 0x400 == 0
    }
}
