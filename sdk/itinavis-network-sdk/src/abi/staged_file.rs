//! Staged uploads use a borrowed native file identifier in the v1 ABI.
use std::{fs::File, io};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

pub(super) struct NativeFile;

pub(super) trait StagedFile {
    fn borrow(file: &File) -> io::Result<isize>;

    /// # Safety
    /// The caller must keep the file passed to `borrow` open until this returns.
    unsafe fn duplicate(raw: isize) -> io::Result<File>;
}

#[cfg(not(any(unix, windows)))]
impl StagedFile for NativeFile {
    fn borrow(_: &File) -> io::Result<isize> {
        Err(io::ErrorKind::Unsupported.into())
    }

    unsafe fn duplicate(_: isize) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
