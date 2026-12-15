//! Read-only WFX adapter. The user never supplies a local write destination.
use std::io;
use std::path::Path;

use libloading::{Library, Symbol};
use serde_json::Value;
use windows_sys::Win32::Foundation::{
    ERROR_NO_MORE_FILES, ERROR_SUCCESS, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    SetLastError,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, WIN32_FIND_DATAA, WIN32_FIND_DATAW,
};

use crate::archive::virtual_files::{
    Listing, MAX_ROWS, Request, Unit, check_size, read_output, valid_name,
};
use crate::common::{load, set_defaults};

// WIN32_FIND_DATAA / WIN32_FIND_DATAW, parameterized by the chosen ABI.
#[repr(C)]
struct FindData<C> {
    attributes: u32,
    created: FILETIME,
    accessed: FILETIME,
    modified: FILETIME,
    size_high: u32,
    size_low: u32,
    reserved: [u32; 2],
    name: [C; 260],
    alternate: [C; 14],
}

const _: () = {
    assert!(size_of::<FindData<u8>>() == size_of::<WIN32_FIND_DATAA>());
    assert!(size_of::<FindData<u16>>() == size_of::<WIN32_FIND_DATAW>());
};

impl<C: Unit> Default for FindData<C> {
    fn default() -> Self {
        Self {
            attributes: 0,
            created: FILETIME::default(),
            accessed: FILETIME::default(),
            modified: FILETIME::default(),
            size_high: 0,
            size_low: 0,
            reserved: [0; 2],
            name: [C::default(); 260],
            alternate: [C::default(); 14],
        }
    }
}

#[repr(C)]
struct RemoteInfo {
    size_low: u32,
    size_high: u32,
    modified: FILETIME,
    attributes: u32,
}

type Progress<C> = extern "system" fn(i32, *mut C, *mut C, i32) -> i32;
type Log<C> = extern "system" fn(i32, i32, *mut C);
type Prompt<C> = extern "system" fn(i32, i32, *mut C, *mut C, *mut C, i32) -> i32;
type Init<C> = unsafe extern "system" fn(i32, Progress<C>, Log<C>, Prompt<C>) -> i32;
type First<C> = unsafe extern "system" fn(*mut C, *mut FindData<C>) -> HANDLE;
type Next<C> = unsafe extern "system" fn(HANDLE, *mut FindData<C>) -> i32;
type Close = unsafe extern "system" fn(HANDLE) -> i32;
type Get<C> = unsafe extern "system" fn(*mut C, *mut C, i32, *mut RemoteInfo) -> i32;
type Status<C> = unsafe extern "system" fn(*mut C, i32, i32);

extern "system" fn progress<C>(_: i32, _: *mut C, _: *mut C, _: i32) -> i32 {
    0
}
extern "system" fn log<C>(_: i32, _: i32, _: *mut C) {}
extern "system" fn decline_prompt<C>(
    _: i32,
    _: i32,
    _: *mut C,
    _: *mut C,
    _: *mut C,
    _: i32,
) -> i32 {
    0
}

struct Api<'lib, C> {
    init: Symbol<'lib, Init<C>>,
    first: Symbol<'lib, First<C>>,
    next: Symbol<'lib, Next<C>>,
    close: Symbol<'lib, Close>,
    get: Option<Symbol<'lib, Get<C>>>,
    status: Option<Symbol<'lib, Status<C>>>,
}

impl<'lib, C: Unit> Api<'lib, C> {
    fn resolve(lib: &'lib Library) -> Result<Self, libloading::Error> {
        // SAFETY: these are the documented WFX signatures with consistent
        // string widths. The close function is shared by both variants.
        unsafe {
            Ok(Self {
                init: lib.get(C::symbol(b"FsInit", b"FsInitW"))?,
                first: lib.get(C::symbol(b"FsFindFirst", b"FsFindFirstW"))?,
                next: lib.get(C::symbol(b"FsFindNext", b"FsFindNextW"))?,
                close: lib.get(b"FsFindClose")?,
                get: lib.get(C::symbol(b"FsGetFile", b"FsGetFileW")).ok(),
                status: lib.get(C::symbol(b"FsStatusInfo", b"FsStatusInfoW")).ok(),
            })
        }
    }

    fn run(&self, lib: &Library, request: &Request<'_>, temp: &Path) -> io::Result<Vec<u8>> {
        let (parent, wanted) = if request.read {
            let (parent, name) = request
                .path
                .rsplit_once('/')
                .ok_or(io::ErrorKind::InvalidInput)?;
            (if parent.is_empty() { "/" } else { parent }, Some(name))
        } else {
            (request.path, None)
        };
        let mut path = C::path(&parent.replace('/', "\\"))?;
        // SAFETY: static, non-interactive callbacks. WFX uses zero to
        // continue progress and FALSE to decline input/confirmation requests.
        let code = unsafe { (self.init)(1, progress::<C>, log::<C>, decline_prompt::<C>) };
        if code != 0 {
            return Err(io::Error::other(format!("FsInit returned {code}")));
        }
        set_defaults(lib, b"FsSetDefaultParams", temp, (2, 0))?;
        let operation = if request.read { 2 } else { 1 };
        let status = |path: &mut [C], state| {
            if let Some(notify) = &self.status {
                // SAFETY: the source directory buffer lives throughout both calls.
                unsafe { notify(path.as_mut_ptr(), state, operation) };
            }
        };
        status(&mut path, 0);
        let result = self
            .enumerate(&mut path, parent, wanted)
            .and_then(|(listing, info)| {
                if request.read {
                    self.download(request.path, info.ok_or(io::ErrorKind::NotFound)?, temp)
                } else {
                    listing.finish()
                }
            });
        status(&mut path, 1);
        result
    }

    fn enumerate(
        &self,
        path: &mut [C],
        parent: &str,
        wanted: Option<&str>,
    ) -> io::Result<(Listing, Option<RemoteInfo>)> {
        let mut data = FindData::default();
        // SAFETY: path is a NUL-terminated WFX directory, data is a writable
        // WIN32_FIND_DATA record of the corresponding character width.
        let handle = unsafe {
            SetLastError(ERROR_SUCCESS);
            (self.first)(path.as_mut_ptr(), &mut data)
        };
        if handle == INVALID_HANDLE_VALUE {
            // SAFETY: read the error on the same thread, before any other API call.
            let error = unsafe { GetLastError() };
            return match error {
                ERROR_NO_MORE_FILES => Ok((Listing::default(), None)),
                ERROR_SUCCESS => Err(io::ErrorKind::NotFound.into()),
                _ => Err(io::Error::from_raw_os_error(error as i32)),
            };
        }
        // Zero is a valid WFX find handle. End the loop before FsGetFile.
        let result = self.scan(handle, &mut data, parent, wanted);
        // SAFETY: exactly one matching close, even for an invalid returned name.
        unsafe { (self.close)(handle) };
        result
    }

    fn scan(
        &self,
        handle: HANDLE,
        data: &mut FindData<C>,
        parent: &str,
        wanted: Option<&str>,
    ) -> io::Result<(Listing, Option<RemoteInfo>)> {
        let mut listing = Listing::default();
        let mut found = None;
        for _ in 0..MAX_ROWS + 2 {
            let name = C::name(&data.name)?;
            let unix_link =
                data.attributes & 0x8000_0000 != 0 && data.reserved[0] & 0o170000 == 0o120000;
            if valid_name(&name)
                && data.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
                && !unix_link
            {
                let folder = data.attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
                let size = (u64::from(data.size_high) << 32) | u64::from(data.size_low);
                if wanted.is_none() {
                    listing.insert(parent, &name, (!folder).then_some(size))?;
                } else if wanted == Some(name.as_str()) {
                    if found.is_some() {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    if folder {
                        return Err(io::ErrorKind::IsADirectory.into());
                    }
                    check_size(size)?;
                    found = Some(RemoteInfo {
                        size_low: data.size_low,
                        size_high: data.size_high,
                        modified: data.modified,
                        attributes: data.attributes,
                    });
                }
            }
            *data = FindData::default();
            // SAFETY: handle is owned by this enumeration, with the same
            // character width as the original FsFindFirst call.
            if unsafe { (self.next)(handle, data) } == 0 {
                return Ok((listing, found));
            }
        }
        Err(io::ErrorKind::FileTooLarge.into())
    }

    fn download(&self, path: &str, mut info: RemoteInfo, temp: &Path) -> io::Result<Vec<u8>> {
        let get = self.get.as_ref().ok_or(io::ErrorKind::Unsupported)?;
        let output = temp.join("payload");
        let mut remote = C::path(&path.replace('/', "\\"))?;
        let mut local = C::path(output.to_str().ok_or(io::ErrorKind::InvalidInput)?)?;
        // SAFETY: both paths are writable and NUL-terminated. RemoteInfo
        // comes from the same directory entry. No overwrite, resume or move.
        let code = unsafe { get(remote.as_mut_ptr(), local.as_mut_ptr(), 0, &mut info) };
        if code != 0 {
            return Err(io::Error::other(format!("FsGetFile returned {code}")));
        }
        read_output(&output)
    }
}

pub fn invoke(plugin: &Path, request: &Value) -> io::Result<Vec<u8>> {
    let request = Request::parse(request)?;
    let temp = tempfile::tempdir()?;
    let lib = load(plugin)?;
    if let Ok(api) = Api::<u16>::resolve(&lib) {
        api.run(&lib, &request, temp.path())
    } else {
        Api::<u8>::resolve(&lib)
            .map_err(io::Error::other)?
            .run(&lib, &request, temp.path())
    }
}
