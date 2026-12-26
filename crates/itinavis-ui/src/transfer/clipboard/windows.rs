//! gpui-fast reads CF_HDROP but discards ExternalPaths when writing.
use std::{io, os::windows::ffi::OsStrExt, path::PathBuf};

mod drag;
mod target;

// DROPFILES contains five 32-bit fields (offset, x, y, nonclient, wide),
// followed by absolute UTF-16 paths and an extra terminating NUL.
fn encode<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> io::Result<Vec<u16>> {
    let mut data = vec![20, 0, 0, 0, 0, 0, 0, 0, 1, 0];
    let header = data.len();
    for path in paths {
        if !path.is_absolute() || path.as_os_str().encode_wide().any(|w| w == 0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        data.extend(path.as_os_str().encode_wide());
        data.push(0);
    }
    if data.len() == header {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    data.push(0);
    Ok(data)
}

struct DropFiles(windows_sys::Win32::Foundation::HGLOBAL);

impl DropFiles {
    fn new<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> io::Result<Self> {
        let words = encode(paths)?;
        // SAFETY: u16 has no padding and the words are live until copied.
        Self::from_bytes(unsafe {
            std::slice::from_raw_parts(words.as_ptr().cast(), words.len() * 2)
        })
    }

    fn from_bytes(data: &[u8]) -> io::Result<Self> {
        use windows_sys::Win32::System::Memory::{
            GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
        };
        // SAFETY: GlobalLock exposes the requested allocation until GlobalUnlock.
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(data));
            if mem.is_null() {
                return Err(io::Error::last_os_error());
            }
            let owner = Self(mem);
            let dst = GlobalLock(mem).cast::<u8>();
            if dst.is_null() {
                return Err(io::Error::last_os_error());
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
            GlobalUnlock(mem);
            Ok(owner)
        }
    }
}

impl Drop for DropFiles {
    fn drop(&mut self) {
        // SAFETY: Only a still-owned, unlocked allocation is freed here.
        unsafe {
            windows_sys::Win32::Foundation::GlobalFree(self.0);
        }
    }
}

#[cfg(not(test))]
pub(super) struct Clipboard;

#[cfg(not(test))]
impl super::FileClipboard for Clipboard {
    fn write(paths: &super::ExternalPaths, _: &mut super::App) -> io::Result<()> {
        write_paths(paths.paths())
    }
}

#[cfg(not(test))]
fn write_paths(paths: &[PathBuf]) -> io::Result<()> {
    use windows_sys::Win32::{
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Ole::CF_HDROP,
        },
        UI::Input::KeyboardAndMouse::GetActiveWindow,
    };
    let data = DropFiles::new(paths)?;
    // SAFETY: This runs on the window thread. Ownership passes to the OS
    // only on success. Never empty the clipboard without a valid owner.
    unsafe {
        let hwnd = GetActiveWindow();
        if hwnd.is_null() || OpenClipboard(hwnd) == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = if EmptyClipboard() == 0 || SetClipboardData(CF_HDROP.into(), data.0).is_null()
        {
            Err(io::Error::last_os_error())
        } else {
            std::mem::forget(data);
            Ok(())
        };
        CloseClipboard();
        result
    }
}

#[test]
fn explorer_dropfiles_has_wide_paths_and_double_terminator() {
    use windows_sys::Win32::UI::Shell::DragQueryFileW;
    let paths = [
        PathBuf::from(r"C:\папка\файл с пробелами.txt"),
        PathBuf::from(r"D:\2026"),
    ];
    let data = DropFiles::new(&paths).unwrap();
    // Read the exact native HDROP using Explorer's ABI, without touching
    // the user's clipboard. No filesystem access is needed.
    unsafe {
        assert_eq!(DragQueryFileW(data.0, u32::MAX, std::ptr::null_mut(), 0), 2);
        for (i, path) in paths.iter().enumerate() {
            let mut buf = [0u16; 256];
            let length = DragQueryFileW(data.0, i as u32, buf.as_mut_ptr(), buf.len() as u32);
            assert_eq!(
                String::from_utf16(&buf[..length as usize]).unwrap(),
                path.to_str().unwrap()
            );
        }
    }
    assert!(DropFiles::new(&[PathBuf::from("a")]).is_err());
}
