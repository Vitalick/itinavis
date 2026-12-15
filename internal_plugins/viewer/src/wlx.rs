//! Single-document WLX host. Only the dedicated child process loads libraries.
use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library,
};
use std::{
    cell::Cell,
    io::{self, Read, Seek, SeekFrom},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_BAD_EXE_FORMAT, ERROR_BAD_FORMAT, ERROR_EXE_MACHINE_TYPE_MISMATCH,
            ERROR_NO_UNICODE_TRANSLATION, HWND, LPARAM, LRESULT, MAX_PATH, RECT, WPARAM,
        },
        Globalization::{CP_UTF8, GetACP, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte},
        System::{
            Diagnostics::Debug::{
                IMAGE_FILE_DLL, IMAGE_NT_OPTIONAL_HDR32_MAGIC, IMAGE_NT_OPTIONAL_HDR64_MAGIC,
            },
            LibraryLoader::GetModuleHandleW,
            SystemInformation::{
                IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64, IMAGE_FILE_MACHINE_ARMNT,
                IMAGE_FILE_MACHINE_I386,
            },
        },
        UI::{
            Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

// WLX uses stdcall, including the ANSI path in its initialization structure.
type LoadWide = unsafe extern "system" fn(HWND, *mut u16, i32) -> HWND;
type LoadAnsi = unsafe extern "system" fn(HWND, *mut u8, i32) -> HWND;
type Initialize = unsafe extern "system" fn(*mut Defaults);
type Close = unsafe extern "system" fn(HWND);
type Notify = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> i32;
type AnsiPath = [u8; MAX_PATH as usize];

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

/// Read only the DOS header, PE signature, COFF header and optional header magic.
pub(super) fn check_architecture(path: &Path) -> io::Result<()> {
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

pub(super) fn exit_code(error: io::Error) -> i32 {
    // libloading wraps the OS error. Keep it intact so the parent can report
    // missing dependencies and incompatible architectures in the OS locale.
    error
        .raw_os_error()
        .or_else(|| {
            error
                .get_ref()?
                .source()?
                .downcast_ref::<io::Error>()?
                .raw_os_error()
        })
        .unwrap_or(ERROR_BAD_FORMAT as i32)
}

#[repr(C)]
struct Defaults {
    size: i32,
    minor: u32,
    major: u32,
    ini: AnsiPath,
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn ansi(path: &Path) -> io::Result<AnsiPath> {
    let source = wide(path);
    let mut result = [0; MAX_PATH as usize];
    let mut lossy = 0;
    // SAFETY: GetACP has no preconditions.
    let codepage = unsafe { GetACP() };
    let (flags, replaced) = if codepage == CP_UTF8 {
        (0, null_mut())
    } else {
        (WC_NO_BEST_FIT_CHARS, &raw mut lossy)
    };
    // SAFETY: source includes a terminator. The destination length is in bytes.
    // The UTF-8 code page requires a null replacement indicator.
    let length = unsafe {
        WideCharToMultiByte(
            codepage,
            flags,
            source.as_ptr(),
            -1,
            result.as_mut_ptr(),
            MAX_PATH as i32,
            null(),
            replaced,
        )
    };
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    if lossy != 0 {
        return Err(io::Error::from_raw_os_error(
            ERROR_NO_UNICODE_TRANSLATION as i32,
        ));
    }
    Ok(result)
}

fn load(library: &Library, parent: HWND, file: &Path) -> io::Result<HWND> {
    const FIT: i32 = 2;
    const ANSI: i32 = 4;
    // SAFETY: this process only opens explicitly configured WLX modules. The
    // symbols use their published ABI and stay within the library lifetime.
    if let Ok(initialize) = unsafe { library.get::<Initialize>(b"ListSetDefaultParams") } {
        let ini = crate::plugin_config_path()?.with_file_name("viewers.ini");
        let mut defaults = Defaults {
            size: size_of::<Defaults>() as i32,
            minor: 50,
            major: 1,
            ini: ansi(&ini).unwrap_or([0; MAX_PATH as usize]),
        };
        // SAFETY: the C-layout structure is writable for this synchronous call.
        unsafe { initialize(&mut defaults) };
    }
    // SAFETY: both exports get our own live parent and a writable, terminated
    // path for the duration of ListLoad. Prefer the Unicode API when present.
    let child = unsafe {
        if let Ok(open) = library.get::<LoadWide>(b"ListLoadW") {
            open(parent, wide(file).as_mut_ptr(), FIT | ANSI)
        } else {
            let open = library
                .get::<LoadAnsi>(b"ListLoad")
                .map_err(io::Error::other)?;
            open(parent, ansi(file)?.as_mut_ptr(), FIT | ANSI)
        }
    };
    // SAFETY: IsChild accepts arbitrary window handles, including null.
    if unsafe { IsChild(parent, child) } == 0 {
        return Err(io::Error::from_raw_os_error(ERROR_BAD_FORMAT as i32));
    }
    Ok(child)
}

// Window messages run on the helper's only UI thread, including nested calls.
// Detach the callback before unloading the module.
thread_local! {
    static VIEW: Cell<Option<(HWND, Option<Notify>)>> = const { Cell::new(None) };
}

fn resize(parent: HWND, child: HWND) {
    let mut area = RECT::default();
    // SAFETY: both windows belong to the UI thread and area is a valid output.
    unsafe {
        if GetClientRect(parent, &mut area) != 0 {
            MoveWindow(child, 0, 0, area.right, area.bottom, 1);
        }
    }
}

/// # Safety
/// Called only by the window manager with a valid window message.
unsafe extern "system" fn window_proc(parent: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(msg, WM_CLOSE | WM_DESTROY) {
        // SAFETY: end our message loop before disposing of the plugin window.
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    if let Some((child, notify)) = VIEW.get() {
        match msg {
            WM_SIZE => resize(parent, child),
            WM_SETFOCUS => {
                // SAFETY: child is the embedded viewer on this UI thread.
                unsafe { SetFocus(child) };
            }
            WM_COMMAND | WM_NOTIFY | WM_MEASUREITEM | WM_DRAWITEM => {
                if let Some(notify) = notify {
                    // SAFETY: forward the original message synchronously while
                    // the plugin and the sender's message buffers are still live.
                    return unsafe { notify(child, msg, w, l) } as LRESULT;
                }
            }
            _ => {}
        }
    }
    // SAFETY: forward unchanged parameters from the window manager.
    unsafe { DefWindowProcW(parent, msg, w, l) }
}

fn host_window(file: &Path) -> io::Result<HWND> {
    // SAFETY: a null module name requests the current executable.
    let instance = unsafe { GetModuleHandleW(null()) };
    let class = WNDCLASSW {
        hInstance: instance,
        lpszClassName: w!("ItinavisViewer"),
        lpfnWndProc: Some(window_proc),
        ..Default::default()
    };
    // SAFETY: the window procedure and class name have static lifetime.
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let title = format!(
        "{} - Itinavis",
        file.file_name().unwrap_or_default().to_string_lossy()
    );
    // SAFETY: the class was just registered. Both strings are terminated
    // and valid during creation. We do not pass window-specific user data.
    let window = unsafe {
        CreateWindowExW(
            0,
            class.lpszClassName,
            wide(Path::new(&title)).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            960,
            720,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    };
    if window.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(window)
}

fn pump() -> io::Result<()> {
    let mut event = MSG::default();
    loop {
        // SAFETY: GetMessage writes to event for the current thread.
        match unsafe { GetMessageW(&mut event, null_mut(), 0, 0) } {
            -1 => return Err(io::Error::last_os_error()),
            0 => return Ok(()),
            _ if event.message == WM_KEYDOWN && event.wParam == VK_ESCAPE as usize => return Ok(()),
            _ => {
                // SAFETY: event came directly from GetMessageW.
                unsafe {
                    TranslateMessage(&event);
                    DispatchMessageW(&event);
                }
            }
        }
    }
}

pub(super) fn show(program: &Path, file: &Path) -> io::Result<()> {
    // The host resolves the association again after the download.
    check_architecture(program)?;
    // SAFETY: program is an absolute, explicitly trusted config entry, never
    // a name supplied by the viewed file. Restrict its dependency lookup.
    let library = unsafe {
        Library::load_with_flags(
            program,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
    }
    .map_err(io::Error::other)?;
    let parent = host_window(file)?;
    let result = load(&library, parent, file).and_then(|child| {
        // SAFETY: the callback matches the optional export, which remains
        // loaded until VIEW is cleared and the windows have been destroyed.
        let notify = unsafe { library.get::<Notify>(b"ListNotificationReceived") }
            .ok()
            .map(|f| *f);
        VIEW.set(Some((child, notify)));
        resize(parent, child);
        // SAFETY: both handles are live on this thread.
        unsafe {
            ShowWindow(child, SW_SHOW);
            ShowWindow(parent, SW_SHOW);
            SetFocus(child);
        }
        let result = pump();
        VIEW.set(None);
        // SAFETY: pass the handle returned by ListLoad once, before unloading
        // the library. Plugins with no close callback use normal destruction.
        unsafe {
            if IsWindow(child) != 0 {
                if let Ok(close) = library.get::<Close>(b"ListCloseWindow") {
                    close(child);
                } else {
                    DestroyWindow(child);
                }
            }
        }
        result
    });
    // SAFETY: our host window belongs to this thread; the module is still loaded.
    unsafe { DestroyWindow(parent) };
    result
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
            check_architecture(&path)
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

    #[test]
    fn paths_match_the_wlx_abi() {
        let path = Path::new(r"C:\demo.txt");
        assert_eq!(size_of::<Defaults>(), 272);
        assert_eq!(&ansi(path).unwrap()[..12], b"C:\\demo.txt\0");
        assert_eq!(wide(Path::new("Я.txt")), [1071, 46, 116, 120, 116, 0]);
        assert!(ansi(Path::new(&"a".repeat(260))).is_err());
    }
}
