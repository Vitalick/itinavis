use super::{Path, RecycleBin, SystemTrash, io};
mod recycle_guard;

impl RecycleBin for SystemTrash {
    fn recycle(path: &Path) -> io::Result<()> {
        use std::{
            os::windows::ffi::OsStrExt,
            path::{Component, Prefix},
        };
        use windows::{
            Win32::{
                System::Com::{
                    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance,
                    CoInitializeEx, CoUninitialize,
                },
                UI::Shell::{
                    FOF_NOERRORUI, FOF_SILENT, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE,
                    FileOperation, IFileOperation, IFileOperationProgressSink, IShellItem,
                    SHCreateItemFromParsingName, SHQUERYRBINFO, SHQueryRecycleBinW,
                },
            },
            core::PCWSTR,
        };
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return Err(io::ErrorKind::Unsupported.into());
        };
        let drive = match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) if path.is_absolute() => letter,
            _ => return Err(io::ErrorKind::Unsupported.into()),
        };
        let root = [u16::from(drive), 58, 92, 0];
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: root and wide are terminated, the output struct carries its exact size.
        // COM is initialized on the dedicated worker and released after all interfaces.
        unsafe {
            if windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) != 3 {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let mut info = SHQUERYRBINFO {
                cbSize: size_of::<SHQUERYRBINFO>() as u32,
                ..Default::default()
            };
            SHQueryRecycleBinW(PCWSTR(root.as_ptr()), &mut info).map_err(io::Error::other)?;
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(io::Error::other)?;
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    // SAFETY: this guard only exists after a successful CoInitializeEx on this thread.
                    unsafe { CoUninitialize() };
                }
            }
            let _apartment = Apartment;
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
                .map_err(io::Error::other)?;
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)
                    .map_err(io::Error::other)?;
            operation
                .SetOperationFlags(
                    FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE | FOF_NOERRORUI | FOF_SILENT,
                )
                .map_err(io::Error::other)?;
            let guard: IFileOperationProgressSink = recycle_guard::RecycleOnly.into();
            operation
                .DeleteItem(&item, &guard)
                .map_err(io::Error::other)?;
            operation.PerformOperations().map_err(io::Error::other)?;
            if operation
                .GetAnyOperationsAborted()
                .map_err(io::Error::other)?
                .as_bool()
                || path.try_exists()?
            {
                return Err(io::ErrorKind::Unsupported.into());
            }
        }
        Ok(())
    }
}
