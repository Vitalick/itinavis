//! FileManager1 has no drive-menu method. Ask the desktop's GIO volume
//! monitor about this exact mount and use gio for its non-forced operations.
use libloading::Library;
use std::{
    ffi::{CStr, CString, OsStr, c_char, c_void},
    os::unix::{ffi::OsStrExt, fs::FileTypeExt},
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
    sync::OnceLock,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Open,
    Properties,
    CopyPath,
    Unmount,
    Eject,
    Stop(PathBuf),
}

impl Action {
    pub(super) fn key(&self) -> &'static str {
        match self {
            Self::Open => "files.open_desktop",
            Self::Properties => "properties.title",
            Self::CopyPath => "properties.copy_path",
            Self::Unmount => "drives.unmount",
            Self::Eject => "drives.eject",
            Self::Stop(_) => "drives.stop",
        }
    }
}

type Ptr = *mut c_void;
type Release = unsafe extern "C" fn(Ptr);
type Get = unsafe extern "C" fn(Ptr) -> Ptr;
type Check = unsafe extern "C" fn(Ptr) -> i32;

struct Object(Ptr, Release);

impl Object {
    fn owned(ptr: Ptr, release: Release) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr, release))
        }
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: every instance owns a single full reference from GIO.
        unsafe { (self.1)(self.0) }
    }
}

fn capabilities(root: &Path) -> Option<Vec<Action>> {
    if !root.is_absolute() || root.parent().is_none() {
        return None;
    }
    static GIO: OnceLock<Option<Library>> = OnceLock::new();
    let path = CString::new(root.as_os_str().as_bytes()).ok()?;
    // SAFETY: load the system ABI once and keep it for the life of GObject's
    // type registry. Signatures match GIO's C declarations. Objects stay on
    // this worker and all transfer-full results are released here.
    unsafe {
        let gio = GIO
            .get_or_init(|| Library::new("libgio-2.0.so.0").ok())
            .as_ref()?;
        let unref = *gio.get::<Release>(b"g_object_unref").ok()?;
        let new_file = gio
            .get::<unsafe extern "C" fn(*const c_char) -> Ptr>(b"g_file_new_for_path")
            .ok()?;
        let enclosing = gio
            .get::<unsafe extern "C" fn(Ptr, Ptr, *mut Ptr) -> Ptr>(b"g_file_find_enclosing_mount")
            .ok()?;
        let file = Object::owned(new_file(path.as_ptr()), unref)?;
        let mount = Object::owned(enclosing(file.0, null_mut(), null_mut()), unref)?;
        let mount_root = Object::owned(gio.get::<Get>(b"g_mount_get_root").ok()?(mount.0), unref)?;
        let equal = gio
            .get::<unsafe extern "C" fn(Ptr, Ptr) -> i32>(b"g_file_equal")
            .ok()?;
        if equal(file.0, mount_root.0) == 0 {
            return None;
        }
        let mut actions = Vec::new();
        if gio.get::<Check>(b"g_mount_can_unmount").ok()?(mount.0) != 0 {
            actions.push(Action::Unmount);
        }
        if gio.get::<Check>(b"g_mount_can_eject").ok()?(mount.0) != 0 {
            actions.push(Action::Eject);
        }
        if let Some(drive) =
            Object::owned(gio.get::<Get>(b"g_mount_get_drive").ok()?(mount.0), unref)
            && gio.get::<Check>(b"g_drive_can_stop").ok()?(drive.0) != 0
        {
            let id = gio
                .get::<unsafe extern "C" fn(Ptr, *const c_char) -> *mut c_char>(
                    b"g_drive_get_identifier",
                )
                .ok()?;
            let free = gio.get::<Release>(b"g_free").ok()?;
            let device = id(drive.0, c"unix-device".as_ptr());
            if !device.is_null() {
                let path = PathBuf::from(OsStr::from_bytes(CStr::from_ptr(device).to_bytes()));
                free(device.cast());
                if path.starts_with("/dev")
                    && path
                        .metadata()
                        .is_ok_and(|m| m.file_type().is_block_device())
                {
                    actions.push(Action::Stop(path));
                }
            }
        }
        Some(actions)
    }
}

pub(super) fn actions(root: &Path) -> Vec<Action> {
    capabilities(root).unwrap_or_default()
}

pub(super) fn remove(root: &Path, action: Action) -> Result<(), String> {
    if !actions(root).contains(&action) {
        return Err(itinavis::label("drives.disconnected"));
    }
    let mut command = Command::new("gio");
    command.arg("mount");
    match action {
        Action::Eject => command.arg("--eject").arg(root),
        Action::Unmount => command.arg("--unmount").arg(root),
        Action::Stop(device) => command.arg("--stop").arg(device),
        _ => return Err(itinavis::label("drives.disconnected")),
    };
    let output = command.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_remove_root_or_an_enclosing_mount() {
        for root in [
            Path::new("/"),
            Path::new("relative"),
            Path::new("/tmp/itinavis-missing/child"),
        ] {
            assert!(actions(root).is_empty());
        }
    }
}
