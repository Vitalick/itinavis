//! Windows volume identity and shell imagery. Called only by the asynchronous
//! per-drive probe. No raw shell/GDI handles escape the worker.
use super::{Drive, computer::Volume};
use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use std::{os::windows::ffi::OsStrExt, ptr::null_mut, sync::Arc};
use windows_sys::Win32::{
    Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, SelectObject,
    },
    Storage::FileSystem::GetVolumeNameForVolumeMountPointW,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode},
    },
    UI::{
        Shell::{SHFILEINFOW, SHGFI_ICON, SHGetFileInfoW},
        WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON},
    },
};

pub(super) fn probe(drive: &Drive) -> Volume {
    let mut path: Vec<u16> = drive.root.as_os_str().encode_wide().collect();
    if path.last() != Some(&u16::from(b'\\')) {
        path.push(u16::from(b'\\'));
    }
    path.push(0);
    let mut name = [0u16; 128];
    let mut info = SHFILEINFOW::default();
    let mut previous = 0;
    let mut volume = Volume::default();
    // SAFETY: the inputs are nul-terminated, output sizes match the arrays,
    // error mode and COM initialization are scoped to this worker. The icon
    // returned by SHGetFileInfo belongs to us and is destroyed exactly once.
    unsafe {
        let changed = SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut previous);
        let com = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        if GetVolumeNameForVolumeMountPointW(path.as_ptr(), name.as_mut_ptr(), name.len() as u32)
            != 0
        {
            volume.id =
                String::from_utf16_lossy(name.split(|&v| v == 0).next().unwrap_or_default());
        }
        if SHGetFileInfoW(
            path.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON,
        ) != 0
            && !info.hIcon.is_null()
        {
            volume.icon = render(info.hIcon);
            DestroyIcon(info.hIcon);
        }
        if com >= 0 {
            CoUninitialize();
        }
        if changed != 0 {
            SetThreadErrorMode(previous, null_mut());
        }
    }
    volume
}

fn render(icon: HICON) -> Option<Arc<RenderImage>> {
    const EDGE: i32 = 32;
    const LEN: usize = (EDGE * EDGE * 4) as usize;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: EDGE,
            biHeight: -EDGE,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let mut pixels = vec![0u8; LEN];
    // SAFETY: the top-down 32-bit DIB uses exactly LEN bytes, the bitmap is
    // deselected before it is deleted, and the DC never leaves this thread.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bitmap.is_null() {
            let previous = SelectObject(dc, bitmap);
            if !previous.is_null() && !bits.is_null() {
                bits.write_bytes(0, LEN);
                if DrawIconEx(dc, 0, 0, icon, EDGE, EDGE, 0, null_mut(), DI_NORMAL) != 0 {
                    GdiFlush();
                    std::ptr::copy_nonoverlapping(bits.cast::<u8>(), pixels.as_mut_ptr(), LEN);
                }
                SelectObject(dc, previous);
            }
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
    }
    if !pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0) {
        return None;
    }
    // A little-endian DIB is already BGRA, as required by RenderImage.
    let image = RgbaImage::from_raw(EDGE as u32, EDGE as u32, pixels)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}
