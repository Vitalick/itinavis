//! Read-only WDX metadata, inside the disposable compatibility worker.
use crate::common::{ansi, from_ansi, from_wide, load, set_defaults, wide};
use libloading::Library;
use serde_json::Value;
use std::{ffi::c_void, io, path::Path};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::FileTimeToSystemTime,
};

type Enumerate = unsafe extern "system" fn(i32, *mut u8, *mut u8, i32) -> i32;
type Read<T> = unsafe extern "system" fn(*mut T, i32, i32, *mut c_void, i32, i32) -> i32;
type Unload = unsafe extern "system" fn();

const MAX_FIELDS: i32 = 256;
const MAX_COLUMNS: usize = 32;
const MAX_FILES: usize = 16;
const MAX_TEXT: usize = 256 * 1024;
const MAX_VALUE: usize = 8192;

struct Session<'a>(&'a Library);
impl Drop for Session<'_> {
    fn drop(&mut self) {
        // SAFETY: the session borrows a live library for the entire call.
        if let Ok(unload) = unsafe { self.0.get::<Unload>(b"ContentPluginUnloading") } {
            unsafe { unload() };
        }
    }
}

struct Field {
    index: i32,
    unit: i32,
    key: String,
}

fn fields(lib: &Library) -> io::Result<Vec<Field>> {
    // SAFETY: WDX always uses ANSI names, even with ContentGetValueW.
    let enumerate =
        unsafe { lib.get::<Enumerate>(b"ContentGetSupportedField") }.map_err(io::Error::other)?;
    let mut fields = Vec::new();
    for index in 0..MAX_FIELDS {
        let mut name = [0; 512];
        let mut units = [0; 512];
        // SAFETY: both output buffers have the supplied capacity.
        let kind = unsafe {
            enumerate(
                index,
                name.as_mut_ptr(),
                units.as_mut_ptr(),
                name.len() as i32,
            )
        };
        match kind {
            ..=0 => break,
            1..=8 | 10 | 11 => (),
            _ => continue, // full-text streams and comparisons are not columns
        }
        let name = from_ansi(&name)?;
        if name.is_empty() || name.contains(['.', '|', ':']) || name.contains(char::is_control) {
            continue;
        }
        // For multiple choice the second buffer lists possible values, not units.
        let units = if kind == 7 {
            String::new()
        } else {
            from_ansi(&units)?
        };
        for (unit, label) in units.split('|').enumerate() {
            if label.contains(['.', ':']) || label.contains(char::is_control) {
                continue;
            }
            let key = if label.is_empty() {
                name.clone()
            } else {
                format!("{name}.{label}")
            };
            fields.push(Field {
                index,
                unit: unit as i32,
                key,
            });
            if fields.len() >= 1024 {
                return Ok(fields);
            }
        }
    }
    Ok(fields)
}

enum Reader {
    Unicode(Read<u16>),
    Ansi(Read<u8>),
}

impl Reader {
    fn resolve(lib: &Library) -> io::Result<Self> {
        // SAFETY: these are the two documented WDX entry points. The caller
        // holds the library until all read requests have completed.
        unsafe {
            if let Ok(read) = lib.get::<Read<u16>>(b"ContentGetValueW") {
                Ok(Self::Unicode(*read))
            } else {
                Ok(Self::Ansi(
                    *lib.get::<Read<u8>>(b"ContentGetValue")
                        .map_err(io::Error::other)?,
                ))
            }
        }
    }

    fn row(&self, path: &str, fields: &[Option<&Field>]) -> io::Result<Vec<Option<String>>> {
        let file = Path::new(path);
        if !file.is_absolute() || !file.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        match self {
            Self::Unicode(read) => read_row(*read, wide(path)?, fields),
            Self::Ansi(read) => read_row(*read, ansi(path)?, fields),
        }
    }
}

// The same buffer can receive a double, FILETIME, ANSI string or UTF-16.
#[repr(align(8))]
struct Buffer([u8; MAX_VALUE]);

fn read_row<T>(
    read: Read<T>,
    mut path: Vec<T>,
    fields: &[Option<&Field>],
) -> io::Result<Vec<Option<String>>> {
    fields
        .iter()
        .map(|field| {
            let Some(field) = field else { return Ok(None) };
            let mut buf = Buffer([0; MAX_VALUE]);
            // SAFETY: path is a NUL-terminated buffer matching the export and
            // maxlen is in bytes for both entry points. All work is off the UI thread.
            let kind = unsafe {
                read(
                    path.as_mut_ptr(),
                    field.index,
                    field.unit,
                    buf.0.as_mut_ptr().cast(),
                    MAX_VALUE as i32,
                    0,
                )
            };
            decode(kind, &buf.0, size_of::<T>() == 2)
        })
        .collect()
}

fn string(bytes: &[u8], unicode: bool) -> io::Result<String> {
    let value = if unicode {
        let wide = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .take_while(|&ch| ch != 0)
            .collect::<Vec<_>>();
        from_wide(&wide)?
    } else {
        from_ansi(bytes)?
    };
    Ok(value.replace(char::is_control, " "))
}

// Decode the runtime type. A plugin may legitimately return text for a numeric field.
fn decode(kind: i32, bytes: &[u8; MAX_VALUE], unicode: bool) -> io::Result<Option<String>> {
    let word = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let dword = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let value = match kind {
        1 => (dword(0) as i32).to_string(),
        2 => i64::from_le_bytes(bytes[..8].try_into().unwrap()).to_string(),
        3 => {
            let display = string(&bytes[8..], unicode)?;
            if display.is_empty() {
                f64::from_le_bytes(bytes[..8].try_into().unwrap()).to_string()
            } else {
                display
            }
        }
        4 => format!("{:04}-{:02}-{:02}", word(0), word(2), word(4)),
        5 => format!("{:02}:{:02}:{:02}", word(0), word(2), word(4)),
        6 => (dword(0) != 0).to_string(),
        7 | 8 | 11 => string(bytes, kind == 11)?,
        10 => {
            let time = FILETIME {
                dwLowDateTime: dword(0),
                dwHighDateTime: dword(4),
            };
            let mut out = SYSTEMTIME::default();
            // SAFETY: both structures match the Windows ABI and live through the call.
            if unsafe { FileTimeToSystemTime(&time, &mut out) } == 0 {
                return Ok(None);
            }
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
                out.wYear, out.wMonth, out.wDay, out.wHour, out.wMinute, out.wSecond
            )
        }
        _ => return Ok(None), // empty, delayed, unsupported or inaccessible
    };
    Ok((!value.is_empty()).then_some(value))
}

fn array<'a>(request: &'a Value, key: &str, limit: usize) -> io::Result<Vec<&'a str>> {
    request[key]
        .as_array()
        .filter(|items| (1..=limit).contains(&items.len()))
        .ok_or(io::ErrorKind::InvalidInput)?
        .iter()
        .map(|item| {
            item.as_str()
                .ok_or_else(|| io::ErrorKind::InvalidInput.into())
        })
        .collect()
}

/// One explicit inspection (plain UTF-8), column discovery or a batch of visible cells.
pub fn invoke(plugin: &Path, request: &Value) -> io::Result<Vec<u8>> {
    if request["op"] != "content" {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = tempfile::tempdir()?;
    let lib = load(plugin)?;
    let reader = Reader::resolve(&lib)?;
    set_defaults(&lib, b"ContentSetDefaultParams", dir.path(), (2, 12))?;
    let _session = Session(&lib);
    let available = fields(&lib)?;
    match request.get("mode").and_then(Value::as_str) {
        Some("fields") => {
            let names: Vec<_> = available.iter().map(|f| &f.key).collect();
            Ok(serde_json::to_vec(&names)?)
        }
        Some("values") => {
            let selected: Vec<_> = array(request, "fields", MAX_COLUMNS)?
                .into_iter()
                .map(|id| available.iter().find(|f| f.key == id))
                .collect();
            let mut rows = Vec::new();
            for path in array(request, "paths", MAX_FILES)? {
                let mut row = reader
                    .row(path, &selected)
                    .unwrap_or_else(|_| vec![None; selected.len()]);
                for text in row.iter_mut().flatten() {
                    text.truncate(text.floor_char_boundary(512));
                }
                rows.push(row);
            }
            Ok(serde_json::to_vec(&rows)?)
        }
        None => {
            let path = request["path"]
                .as_str()
                .ok_or(io::ErrorKind::InvalidInput)?;
            let selected: Vec<_> = available.iter().filter(|f| f.unit == 0).map(Some).collect();
            let row = reader.row(path, &selected)?;
            let mut text = String::new();
            for (field, value) in selected.into_iter().zip(row) {
                if let (Some(field), Some(value)) = (field, value) {
                    text.push_str(&format!("{}: {value}\n", field.key.replace('.', " · ")));
                    if text.len() >= MAX_TEXT {
                        text.truncate(text.floor_char_boundary(MAX_TEXT - 3));
                        text.push('…');
                        break;
                    }
                }
            }
            if text.is_empty() {
                return Err(io::ErrorKind::NotFound.into());
            }
            Ok(text.into_bytes())
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

#[cfg(test)]
mod tests;
