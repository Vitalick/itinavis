use super::*;

pub(super) struct Native;

impl DesktopLauncher for Native {
    fn open(path: &Path) -> io::Result<()> {
        use std::{os::windows::ffi::OsStrExt, ptr};
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // Hand a single absolute file name or known folder to the shell, without a command line.
        let result = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                ptr::null(),
                path.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        if result > 32 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(result as i32))
        }
    }

    fn editor() -> std::process::Command {
        std::process::Command::new("notepad.exe")
    }

    fn trash(_: &App) -> impl Future<Output = io::Result<()>> + 'static {
        // ShellExecute needs the UI thread's COM apartment.
        let folder = Path::new("shell:RecycleBinFolder");
        async move { Self::open(folder) }
    }

    fn private_directory() -> io::Result<TempDir> {
        tempfile::Builder::new().prefix("itinavis-open-").tempdir()
    }
}
