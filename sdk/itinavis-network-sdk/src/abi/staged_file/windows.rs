use super::{NativeFile, StagedFile};
use std::{
    fs::File,
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle},
};

impl StagedFile for NativeFile {
    fn borrow(file: &File) -> io::Result<isize> {
        Ok(file.as_raw_handle() as isize)
    }

    unsafe fn duplicate(raw: isize) -> io::Result<File> {
        // SAFETY: the owner keeps the file open for the duration of this call.
        let file = unsafe { BorrowedHandle::borrow_raw(raw as _) };
        file.try_clone_to_owned().map(File::from)
    }
}
