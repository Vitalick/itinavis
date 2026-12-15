//! Harmless, self-contained WCX + WFX fixture. No access to external files.
use std::cell::Cell;
use std::path::Path;
use std::ptr;

#[cfg(ansi)]
type Char = u8;
#[cfg(not(ansi))]
type Char = u16;
#[cfg(ansi)]
const FILE: &str = "note.txt";
#[cfg(not(ansi))]
const FILE: &str = "заметка.txt";

fn decode(path: *mut Char) -> String {
    let mut result = Vec::new();
    for index in 0..1024 {
        // SAFETY: the fixture is called with an allocated, terminated path.
        let unit = unsafe { *path.add(index) };
        if unit == 0 {
            break;
        }
        result.push(unit);
    }
    #[cfg(ansi)]
    {
        unsafe extern "system" {
            fn MultiByteToWideChar(
                cp: u32,
                flags: u32,
                bytes: *const u8,
                len: i32,
                out: *mut u16,
                cap: i32,
            ) -> i32;
        }
        let mut wide = vec![0; result.len()];
        // SAFETY: both arrays have result.len() elements.
        let used = unsafe {
            MultiByteToWideChar(
                0,
                0,
                result.as_ptr(),
                result.len() as i32,
                wide.as_mut_ptr(),
                wide.len() as i32,
            )
        };
        String::from_utf16_lossy(&wide[..used as usize])
    }
    #[cfg(not(ansi))]
    String::from_utf16_lossy(&result)
}

fn encode(name: &str, buf: &mut [Char]) {
    buf.fill(0);
    for (out, unit) in buf.iter_mut().zip(name.encode_utf16()) {
        *out = unit as Char;
    }
}

fn save(dest: *mut Char) -> i32 {
    let local = decode(dest);
    let path = Path::new(&local);
    if !path.is_absolute() || path.file_name().unwrap_or_default() != "payload" || path.exists() {
        return 19;
    }
    if std::fs::write(path, b"a\0b").is_ok() {
        0
    } else {
        19
    }
}

thread_local! {
    static INDEX: Cell<usize> = const { Cell::new(0) };
    static EXTRACT: Cell<bool> = const { Cell::new(false) };
    static FOLDER: Cell<bool> = const { Cell::new(false) };
    static FINDING: Cell<bool> = const { Cell::new(false) };
}

#[repr(C)]
pub struct Open {
    name: *mut Char,
    mode: i32,
    result: i32,
}

#[cfg_attr(ansi, unsafe(export_name = "OpenArchive"))]
#[cfg_attr(not(ansi), unsafe(export_name = "OpenArchiveW"))]
pub extern "system" fn open(data: &Open) -> usize {
    INDEX.set(0);
    EXTRACT.set(data.mode == 1);
    usize::from(decode(data.name).ends_with(".arc"))
}

#[cfg(legacy)]
const N: usize = 260;
#[cfg(not(legacy))]
const N: usize = 1024;

#[repr(C)]
pub struct Header {
    archive: [Char; N],
    name: [Char; N],
    flags: i32,
    compressed: u32,
    #[cfg(not(legacy))]
    compressed_high: u32,
    size: u32,
    #[cfg(not(legacy))]
    size_high: u32,
    meta: [u32; 5],
    attributes: u32,
}

#[cfg_attr(legacy, unsafe(export_name = "ReadHeader"))]
#[cfg_attr(all(ansi, not(legacy)), unsafe(export_name = "ReadHeaderEx"))]
#[cfg_attr(not(ansi), unsafe(export_name = "ReadHeaderExW"))]
pub extern "system" fn header(_: usize, header: &mut Header) -> i32 {
    let name = match INDEX.get() {
        0 => "..\\escape".into(),
        1 => "/absolute".into(),
        2 => "C:\\system.ini".into(),
        3 => "empty".into(),
        4 => "dir/nested/foo".into(),
        5 => format!("dir\\{FILE}"),
        6 => "too-big.bin".into(),
        _ => return 10,
    };
    if INDEX.get() == 3 {
        header.attributes = 16;
    }
    header.size = if INDEX.get() == 6 { 100_000_000 } else { 3 };
    #[cfg(not(legacy))]
    if INDEX.get() == 6 {
        header.size_high = 1;
    }
    encode(&name, &mut header.name);
    0
}

#[cfg_attr(ansi, unsafe(export_name = "ProcessFile"))]
#[cfg_attr(not(ansi), unsafe(export_name = "ProcessFileW"))]
pub extern "system" fn process(_: usize, op: i32, dir: *mut Char, dest: *mut Char) -> i32 {
    let index = INDEX.replace(INDEX.get() + 1);
    if !dir.is_null() {
        return 19;
    }
    match op {
        0 if dest.is_null() => 0,
        2 if EXTRACT.get() && index == 5 && !dest.is_null() => save(dest),
        _ => 19,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn CloseArchive(_: usize) -> i32 {
    0
}

#[cfg_attr(ansi, unsafe(export_name = "FsInit"))]
#[cfg_attr(not(ansi), unsafe(export_name = "FsInitW"))]
pub extern "system" fn init(
    n: i32,
    progress: extern "system" fn(i32, *mut Char, *mut Char, i32) -> i32,
    log: extern "system" fn(i32, i32, *mut Char),
    request: extern "system" fn(i32, i32, *mut Char, *mut Char, *mut Char, i32) -> i32,
) -> i32 {
    log(n, 2, ptr::null_mut());
    progress(n, ptr::null_mut(), ptr::null_mut(), 50)
        | request(n, 2, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), 0)
}

#[repr(C)]
pub struct Entry {
    attr: u32,
    created_accessed: [u32; 4],
    modified: [u32; 2],
    high: u32,
    low: u32,
    reserved: [u32; 2],
    name: [Char; 260],
    short: [Char; 14],
}

#[cfg_attr(ansi, unsafe(export_name = "FsFindFirst"))]
#[cfg_attr(not(ansi), unsafe(export_name = "FsFindFirstW"))]
pub extern "system" fn first(path: *mut Char, data: &mut Entry) -> isize {
    let path = decode(path);
    if path == "\\empty" {
        unsafe extern "system" {
            fn SetLastError(code: u32);
        }
        // SAFETY: SetLastError accepts any error code.
        unsafe {
            SetLastError(18);
        }
        return -1;
    }
    if path != "\\" && path != "\\dir" {
        return -1;
    }
    FOLDER.set(path != "\\");
    FINDING.set(true);
    INDEX.set(0);
    encode("..", &mut data.name);
    0
}

#[cfg_attr(ansi, unsafe(export_name = "FsFindNext"))]
#[cfg_attr(not(ansi), unsafe(export_name = "FsFindNextW"))]
pub extern "system" fn next(_: isize, entry: &mut Entry) -> i32 {
    match (FOLDER.get(), INDEX.replace(INDEX.get() + 1)) {
        (_, 0) => encode("..\\escape", &mut entry.name),
        (false, 1) => {
            entry.attr = 16;
            encode("dir", &mut entry.name);
        }
        (false, 2) => {
            entry.high = 1;
            encode("huge", &mut entry.name);
        }
        (true, 1) => {
            entry.low = 3;
            entry.attr = 32;
            entry.modified = [11, 12];
            encode(FILE, &mut entry.name);
        }
        _ => return 0,
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn FsFindClose(_: isize) -> i32 {
    FINDING.set(false);
    0
}

#[cfg_attr(ansi, unsafe(export_name = "FsGetFile"))]
#[cfg_attr(not(ansi), unsafe(export_name = "FsGetFileW"))]
pub extern "system" fn get(
    remote: *mut Char,
    local: *mut Char,
    flags: i32,
    info: &[u32; 5],
) -> i32 {
    if FINDING.get()
        || decode(remote) != format!("\\dir\\{FILE}")
        || *info != [3, 0, 11, 12, 32]
        || flags != 0
    {
        return 4;
    }
    save(local)
}
