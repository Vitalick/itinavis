//! A benign test DLL. Exercise both entry points without loading external code.
use std::sync::atomic::{AtomicBool, Ordering};

static READY: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ContentSetDefaultParams(p: *const u32) {
    let ok = unsafe { *p >= 272 && *p.add(2) >= 2 && *p.add(3) != 0 };
    READY.store(ok, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ContentGetSupportedField(
    index: i32,
    name: *mut u8,
    units: *mut u8,
    len: i32,
) -> i32 {
    if !READY.load(Ordering::SeqCst) || len < 24 {
        return 0;
    }
    let (label, choices, kind) = match index {
        0 => ("Title", "", 8),
        1 => ("Count", "bytes|blocks", 2),
        2 => ("Type", "image|text", 7),
        3 => ("Empty", "", 6),
        4 => ("Search", "", 9),
        _ => return 0,
    };
    unsafe {
        std::ptr::copy_nonoverlapping(label.as_ptr(), name, label.len());
        *name.add(label.len()) = 0;
        std::ptr::copy_nonoverlapping(choices.as_ptr(), units, choices.len());
        *units.add(choices.len()) = 0;
    }
    kind
}

#[cfg(ansi)]
type Char = u8;
#[cfg(not(ansi))]
type Char = u16;

#[cfg_attr(ansi, unsafe(export_name = "ContentGetValue"))]
#[cfg_attr(not(ansi), unsafe(export_name = "ContentGetValueW"))]
pub unsafe extern "system" fn read_value(
    path: *const Char,
    index: i32,
    unit: i32,
    output: *mut u8,
    len: i32,
    flags: i32,
) -> i32 {
    if unsafe { *path == 0 } || len < 32 || flags != 0 || !output.cast::<i64>().is_aligned() {
        return -2;
    }
    unsafe {
        match index {
            0 if cfg!(ansi) => {
                std::ptr::copy_nonoverlapping(b"legacy\0".as_ptr(), output, 7);
                8
            }
            0 => {
                let mut n = 0;
                while *path.add(n) != 0 && n < 1024 {
                    n += 1;
                }
                if n < 5 || *path.add(n - 5) as u16 != '猫' as u16 {
                    return -2;
                }
                let text: Vec<u16> = "Текст\n猫\0".encode_utf16().collect();
                std::ptr::copy_nonoverlapping(text.as_ptr(), output.cast::<u16>(), text.len());
                11
            }
            1 => {
                *output.cast::<i64>() = if unit == 1 { 7 } else { 6_000_000_000 };
                2
            }
            2 => {
                std::ptr::copy_nonoverlapping(b"text\0".as_ptr(), output, 5);
                7
            }
            _ => -3,
        }
    }
}
