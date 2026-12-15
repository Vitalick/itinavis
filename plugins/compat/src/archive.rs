//! Read-only WCX adapter. A worker opens one archive for one list/read request.
#[cfg(test)]
mod tests;
pub(crate) mod virtual_files;

use std::cell::Cell;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, Prefix};
use std::ptr::null_mut;

use libloading::{Library, Symbol};
use serde_json::Value;
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
};

use crate::common::{load, set_defaults};
use virtual_files::{Listing, READ_LIMIT, Request, Unit, check_size, read_output, valid_name};

const END_ARCHIVE: i32 = 10;
const SKIP: i32 = 0;
const EXTRACT: i32 = 2;

#[repr(C)]
struct OpenData<C> {
    archive: *mut C,
    mode: i32,
    result: i32,
    comment: *mut C,
    comment_fields: [i32; 3],
}

// Fields preceding the comment pointer are common to ANSI and Unicode WCX.
// The original ReadHeader uses shorter names and 32-bit sizes.
#[repr(C)]
struct HeaderEx<C> {
    archive: [C; 1024],
    name: [C; 1024],
    flags: i32,
    packed: [u32; 2],
    size: [u32; 2],
    os_crc_time_version_method: [i32; 5],
    attributes: u32,
    comment: *mut u8,
    comment_fields: [i32; 3],
    reserved: [u8; 1024],
}

#[repr(C)]
struct Header {
    archive: [u8; 260],
    name: [u8; 260],
    flags: i32,
    packed: u32,
    size: u32,
    os_crc_time_version_method: [i32; 5],
    attributes: u32,
    comment: *mut u8,
    comment_fields: [i32; 3],
}

type Open<C> = unsafe extern "system" fn(*mut OpenData<C>) -> HANDLE;
type ReadEx<C> = unsafe extern "system" fn(HANDLE, *mut HeaderEx<C>) -> i32;
type ReadLegacy = unsafe extern "system" fn(HANDLE, *mut Header) -> i32;
type Process<C> = unsafe extern "system" fn(HANDLE, i32, *mut C, *mut C) -> i32;
type Close = unsafe extern "system" fn(HANDLE) -> i32;
type SetCallback<C> = unsafe extern "system" fn(HANDLE, extern "system" fn(*mut C, i32) -> i32);

enum Reader<'lib, C> {
    Extended(Symbol<'lib, ReadEx<C>>),
    Legacy(Symbol<'lib, ReadLegacy>),
}

struct Member {
    path: String,
    attributes: u32,
    size: u64,
}

fn check(code: i32, operation: &str) -> io::Result<()> {
    if code != 0 {
        return Err(io::Error::other(format!("{operation} returned {code}")));
    }
    Ok(())
}

impl<C: Unit> Reader<'_, C> {
    fn next(&self, handle: HANDLE) -> io::Result<Option<Member>> {
        match self {
            Self::Extended(read) => {
                let mut header = HeaderEx {
                    archive: [C::default(); 1024],
                    name: [C::default(); 1024],
                    flags: 0,
                    packed: [0; 2],
                    size: [0; 2],
                    os_crc_time_version_method: [0; 5],
                    attributes: 0,
                    comment: null_mut(),
                    comment_fields: [0; 3],
                    reserved: [0; 1024],
                };
                // SAFETY: handle belongs to this library, and header matches
                // the character width selected when resolving ReadHeaderEx.
                let code = unsafe { read(handle, &mut header) };
                if code == END_ARCHIVE {
                    return Ok(None);
                }
                check(code, "ReadHeaderEx")?;
                Ok(Some(Member {
                    path: C::name(&header.name)?,
                    attributes: header.attributes,
                    size: u64::from(header.size[0]) | (u64::from(header.size[1]) << 32),
                }))
            }
            Self::Legacy(read) => {
                // SAFETY: all fields are integers, arrays or nullable raw pointers.
                let mut header: Header = unsafe { std::mem::zeroed() };
                // SAFETY: ReadHeader always receives the original ANSI record.
                let code = unsafe { read(handle, &mut header) };
                if code == END_ARCHIVE {
                    return Ok(None);
                }
                check(code, "ReadHeader")?;
                Ok(Some(Member {
                    path: u8::name(&header.name)?,
                    attributes: header.attributes,
                    size: u64::from(header.size),
                }))
            }
        }
    }
}

struct Api<'lib, C> {
    open: Symbol<'lib, Open<C>>,
    reader: Reader<'lib, C>,
    process: Symbol<'lib, Process<C>>,
    close: Symbol<'lib, Close>,
    progress: Option<Symbol<'lib, SetCallback<C>>>,
    volume: Option<Symbol<'lib, SetCallback<C>>>,
}

impl<'lib, C: Unit> Api<'lib, C> {
    fn resolve(lib: &'lib Library) -> Result<Self, libloading::Error> {
        // SAFETY: the documented export names match the WCX calling convention
        // and record layouts above. All symbols borrow the loaded library.
        unsafe {
            let open = lib.get(C::symbol(b"OpenArchive", b"OpenArchiveW"))?;
            let reader = match lib.get(C::symbol(b"ReadHeaderEx", b"ReadHeaderExW")) {
                Ok(read) => Reader::Extended(read),
                Err(_) if !C::WIDE => Reader::Legacy(lib.get(b"ReadHeader")?),
                Err(error) => return Err(error),
            };
            Ok(Self {
                open,
                reader,
                process: lib.get(C::symbol(b"ProcessFile", b"ProcessFileW"))?,
                close: lib.get(b"CloseArchive")?,
                progress: lib
                    .get(C::symbol(b"SetProcessDataProc", b"SetProcessDataProcW"))
                    .ok(),
                volume: lib
                    .get(C::symbol(b"SetChangeVolProc", b"SetChangeVolProcW"))
                    .ok(),
            })
        }
    }

    fn run(&self, request: &Request<'_>, archive: &str, output: &Path) -> io::Result<Vec<u8>> {
        let mut path = C::path(archive)?;
        // Some plugins defer the actual unpack until CloseArchive.
        let mut destination = if request.read {
            C::path(output.to_str().ok_or(io::ErrorKind::InvalidInput)?)?
        } else {
            Vec::new()
        };
        let mut data = OpenData {
            archive: path.as_mut_ptr(),
            mode: i32::from(request.read),
            result: 0,
            comment: null_mut(),
            comment_fields: [0; 3],
        };
        // SAFETY: data and its NUL-terminated archive path outlive the handle.
        let handle = unsafe { (self.open)(&mut data) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::other(format!(
                "OpenArchive failed ({})",
                data.result
            )));
        }
        // SAFETY: callbacks have static lifetime and receive no borrowed state.
        unsafe {
            if let Some(set) = &self.progress {
                set(handle, progress::<C>);
            }
            if let Some(set) = &self.volume {
                set(handle, refuse_volume::<C>);
            }
        }
        PROCESSED.set(None);
        let result = self.scan(handle, request, &mut destination);
        // SAFETY: this is the unique matching close, including on scan errors.
        let closed = unsafe { (self.close)(handle) };
        let listing = result?;
        check(closed, "CloseArchive")?;
        if request.read {
            read_output(output)
        } else {
            listing.finish()
        }
    }

    fn scan(
        &self,
        handle: HANDLE,
        request: &Request<'_>,
        destination: &mut [C],
    ) -> io::Result<Listing> {
        let mut listing = Listing::default();
        let wanted = &request.path[1..];
        let folder_prefix = if wanted.is_empty() {
            String::new()
        } else {
            format!("{wanted}/")
        };
        let mut found = wanted.is_empty();
        while let Some(member) = self.reader.next(handle)? {
            let normalized = member.path.replace('\\', "/");
            let path = normalized.strip_suffix('/').unwrap_or(&normalized);
            let folder =
                normalized.ends_with('/') || member.attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
            if member.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
                && path.split('/').all(valid_name)
            {
                if request.read && path == wanted {
                    if folder {
                        return Err(io::ErrorKind::IsADirectory.into());
                    }
                    check_size(member.size)?;
                    PROCESSED.set(Some(0));
                    // SAFETY: pass the fixed absolute destination as DestName,
                    // never a path based on the archive's member name.
                    let code = unsafe {
                        (self.process)(handle, EXTRACT, null_mut(), destination.as_mut_ptr())
                    };
                    check(code, "ProcessFile")?;
                    return Ok(listing);
                }
                if !request.read {
                    if let Some(tail) = path.strip_prefix(&folder_prefix) {
                        let (name, size) = match tail.split_once('/') {
                            Some((child, _)) => (child, None),
                            None => (tail, (!folder).then_some(member.size)),
                        };
                        listing.insert(request.path, name, size)?;
                        found = true;
                    } else if path == wanted && folder {
                        found = true;
                    }
                }
            }
            // SAFETY: each successful header read must be processed before
            // requesting another one. PK_SKIP has no destination.
            let code = unsafe { (self.process)(handle, SKIP, null_mut(), null_mut()) };
            check(code, "ProcessFile")?;
        }
        if !found {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(listing)
    }
}

thread_local! { static PROCESSED: Cell<Option<u64>> = const { Cell::new(None) }; }

extern "system" fn progress<C>(_: *mut C, bytes: i32) -> i32 {
    // Negative values encode percentages, not byte counts.
    let Some(previous) = PROCESSED.get() else {
        return 1;
    };
    let total = previous.saturating_add(bytes.max(0) as u64);
    PROCESSED.set(Some(total));
    i32::from(total <= READ_LIMIT)
}

extern "system" fn refuse_volume<C>(_: *mut C, _: i32) -> i32 {
    0
}

fn archive_path(value: &Value) -> io::Result<&str> {
    let name = value.as_str().ok_or(io::ErrorKind::InvalidInput)?;
    let name = name.strip_prefix(r"\\?\").unwrap_or(name);
    let path = Path::new(name);
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        || !name[3..].split(['\\', '/']).all(valid_name)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(name)
}

pub fn invoke(plugin: &Path, request: &Value) -> io::Result<Vec<u8>> {
    let archive = archive_path(&request["archive"])?;
    let request = Request::parse(request)?;
    let temp = tempfile::tempdir()?;
    let output = temp.path().join("payload");
    let lib = load(plugin)?;
    set_defaults(&lib, b"PackSetDefaultParams", temp.path(), (2, 20))?;
    if let Ok(api) = Api::<u16>::resolve(&lib) {
        api.run(&request, archive, &output)
    } else {
        Api::<u8>::resolve(&lib)
            .map_err(io::Error::other)?
            .run(&request, archive, &output)
    }
}
