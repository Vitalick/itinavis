//! Windows ABI helpers shared by the single-request legacy adapters.
use std::io;
use std::path::Path;
use std::ptr::{null, null_mut};

use libloading::Library;
use windows_sys::Win32::Globalization::{
    CP_ACP, MB_ERR_INVALID_CHARS, MultiByteToWideChar, WideCharToMultiByte,
};
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// Load a trusted module in the worker without searching the user's current folder.
pub fn load(path: &Path) -> io::Result<Library> {
    if !path.is_absolute() || !path.symlink_metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: the worker accepts trusted native modules only. Dependencies are
    // resolved next to the selected library or in the Windows system directory.
    unsafe {
        libloading::os::windows::Library::load_with_flags(
            path,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map(Into::into)
    .map_err(io::Error::other)
}

pub fn wide(input: &str) -> io::Result<Vec<u16>> {
    if input.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(input.encode_utf16().chain([0]).collect())
}

pub fn from_wide(input: &[u16]) -> io::Result<String> {
    String::from_utf16(input.split(|&v| v == 0).next().unwrap_or_default())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub fn from_ansi(input: &[u8]) -> io::Result<String> {
    let bytes = input.split(|&v| v == 0).next().unwrap_or_default();
    if bytes.is_empty() {
        return Ok(String::new());
    }
    let len = i32::try_from(bytes.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut buffer = vec![0u16; bytes.len()];
    // SAFETY: both buffers are live and non-overlapping, lengths are in
    // bytes and WCHARs respectively. Invalid byte sequences are rejected.
    let used = unsafe {
        MultiByteToWideChar(
            CP_ACP,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            len,
            buffer.as_mut_ptr(),
            len,
        )
    };
    if used == 0 {
        return Err(io::Error::last_os_error());
    }
    from_wide(&buffer[..used as usize])
}

/// Encode a NUL-terminated string with the worker's active ANSI code page.
/// Never let a best-fit replacement change the target file or directory.
pub fn ansi(input: &str) -> io::Result<Vec<u8>> {
    let units = wide(input)?;
    let len = i32::try_from(units.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: units is live for both calls. The first call queries the size
    // with an empty destination and the second uses exactly that size.
    let encode = |out, capacity| unsafe {
        WideCharToMultiByte(
            CP_ACP,
            0,
            units.as_ptr(),
            len,
            out,
            capacity,
            null(),
            null_mut(),
        )
    };
    let required = encode(null_mut(), 0);
    if required == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0u8; required as usize];
    if encode(buffer.as_mut_ptr(), required) != required {
        return Err(io::Error::last_os_error());
    }
    if from_ansi(&buffer)? != input {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path cannot be represented in the ANSI code page",
        ));
    }
    Ok(buffer)
}

#[repr(C)]
struct DefaultParams {
    size: i32,
    version_low: u32,
    version_high: u32,
    ini: [u8; 260],
}

/// Use only the worker's temporary directory for the optional default INI.
pub fn set_defaults(
    lib: &Library,
    symbol: &[u8],
    dir: &Path,
    version: (u32, u32),
) -> io::Result<()> {
    type SetDefaults = unsafe extern "system" fn(*mut DefaultParams);
    if !matches!(
        symbol.strip_suffix(&[0]).unwrap_or(symbol),
        b"PackSetDefaultParams"
            | b"FsSetDefaultParams"
            | b"ContentSetDefaultParams"
            | b"ListSetDefaultParams"
    ) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: the allowed exports share this exact ABI. The symbol borrows lib.
    let Ok(set) = (unsafe { lib.get::<SetDefaults>(symbol) }) else {
        return Ok(());
    };
    let path = dir.join("plugin.ini");
    let ini = ansi(path.to_str().ok_or(io::ErrorKind::InvalidInput)?)?;
    let mut params = DefaultParams {
        size: size_of::<DefaultParams>() as i32,
        version_low: version.1,
        version_high: version.0,
        ini: [0; 260],
    };
    params
        .ini
        .get_mut(..ini.len())
        .ok_or(io::ErrorKind::InvalidInput)?
        .copy_from_slice(&ini);
    // SAFETY: params is fully initialized, including its fixed-size ANSI path.
    // The setter receives it by pointer for the duration of this call only.
    unsafe { set(&mut params) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codecs_terminate_and_reject_lossy_input() {
        for text in ["", "file", "日本語", "📁", "архив"] {
            let utf16 = wide(text).unwrap();
            assert_eq!(utf16.last(), Some(&0));
            assert_eq!(from_wide(&utf16).unwrap(), text);
            if let Ok(bytes) = ansi(text) {
                assert_eq!(bytes.last(), Some(&0));
                assert_eq!(from_ansi(&bytes).unwrap(), text);
            } else {
                assert!(!text.is_ascii());
            }
        }
        assert!(wide("a\0b").is_err());
        assert!(ansi("a\0b").is_err());
        assert!(from_wide(&[0xd800]).is_err());
        assert_eq!(from_ansi(b"a\0b").unwrap(), "a");
    }
}
