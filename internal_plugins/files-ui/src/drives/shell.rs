//! Windows volume identity and shell imagery. No shell/GDI handles escape the worker.
use super::{Drive, computer::Volume};
use crate::system_icons::IconKey;
use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use std::{os::windows::ffi::OsStrExt, ptr::null_mut, sync::Arc};
use windows::Win32::UI::{
    Controls::{IImageList, ILD_TRANSPARENT},
    Shell::{SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO},
};
use windows_sys::Win32::{
    Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, SelectObject,
    },
    Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, GetDriveTypeW,
        GetVolumeNameForVolumeMountPointW,
    },
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode},
        WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    },
    UI::{
        Shell::{
            SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
            SHGetFileInfoW,
        },
        WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON},
    },
};

pub(crate) struct Apartment {
    com: bool,
    previous: Option<u32>,
    // COM cleanup must happen on the initializing thread.
    _same_thread: std::marker::PhantomData<*mut ()>,
}

impl Apartment {
    pub(crate) fn new() -> Self {
        let mut previous = 0;
        // SAFETY: the previous mode is written to a valid u32. COM requires a null reserved argument.
        unsafe {
            let changed = SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut previous);
            Self {
                com: CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32) >= 0,
                previous: (changed != 0).then_some(previous),
                _same_thread: std::marker::PhantomData,
            }
        }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: restore only successful changes, once on this thread.
        unsafe {
            if self.com {
                CoUninitialize();
            }
            if let Some(mode) = self.previous {
                SetThreadErrorMode(mode, null_mut());
            }
        }
    }
}

pub(crate) fn load(key: &IconKey, edge: u32) -> Option<Arc<RenderImage>> {
    let (mut path, attributes) = match key {
        IconKey::Network(path) => (path.as_os_str().encode_wide().collect(), 0),
        IconKey::Local(path, _) => {
            let path: Vec<u16> = path.as_os_str().encode_wide().collect();
            let drive = match path.as_slice() {
                [drive, 58, ..] | [92, 92, 63, 92, drive, 58, ..] => *drive,
                _ => return None,
            };
            let root = [drive, 58, 92, 0];
            // SAFETY: root is a terminated drive root. Mapped shares use the
            // common type icon instead of asking the shell to contact a host.
            if !matches!(
                unsafe { GetDriveTypeW(root.as_ptr()) },
                DRIVE_FIXED | DRIVE_RAMDISK | DRIVE_REMOVABLE
            ) {
                return None;
            }
            (path, 0)
        }
        IconKey::Folder => ("folder".encode_utf16().collect(), FILE_ATTRIBUTE_DIRECTORY),
        IconKey::File(suffix) => {
            let mut path: Vec<u16> = "file".encode_utf16().collect();
            if !suffix.is_empty() {
                path.push(b'.' as u16);
                path.extend(suffix.encode_wide());
            }
            (path, FILE_ATTRIBUTE_NORMAL)
        }
    };
    if path.len() >= 260 || path.contains(&0) {
        return None;
    }
    path.push(0);
    let mut flags = SHGFI_ICON;
    if attributes != 0 {
        flags |= SHGFI_USEFILEATTRIBUTES;
    }
    if edge <= 16 {
        flags |= SHGFI_SMALLICON;
    }
    if edge > 32 {
        flags |= SHGFI_SYSICONINDEX;
    }
    let mut info = SHFILEINFOW::default();
    // SAFETY: the shell gets an owned terminated path and the exact size of
    // the output structure. Each returned HICON is released once on this thread.
    unsafe {
        if SHGetFileInfoW(
            path.as_ptr(),
            attributes,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            flags,
        ) == 0
        {
            return None;
        }
        let mut image = None;
        for size in [SHIL_JUMBO, SHIL_EXTRALARGE] {
            if edge <= 32 || (size == SHIL_JUMBO && edge <= 48) {
                continue;
            }
            if let Ok(list) = SHGetImageList::<IImageList>(size as i32)
                && let Ok(icon) = list.GetIcon(info.iIcon, ILD_TRANSPARENT.0)
            {
                let candidate = render(icon.0, edge);
                DestroyIcon(icon.0);
                // Some legacy associations store a small icon in the corner
                // of a transparent 256px canvas. Prefer the normal list then.
                if size == SHIL_JUMBO
                    && candidate.as_ref().is_none_or(|image| {
                        image.as_bytes(0).is_none_or(|bytes| {
                            bytes
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .filter(|p| p[3] > 32)
                                .count()
                                < (edge * edge / 10) as usize
                        })
                    })
                {
                    continue;
                }
                image = candidate;
                if image.is_some() {
                    break;
                }
            }
        }
        if !info.hIcon.is_null() {
            if image.is_none() {
                image = render(info.hIcon, edge);
            }
            DestroyIcon(info.hIcon);
        }
        image
    }
}

pub(crate) fn stock_icon(paths: &gpui_kit::FileDragPaths, edge: u32) -> Option<Arc<RenderImage>> {
    use windows_sys::Win32::UI::Shell::{
        SHGSI_ICON, SHGetStockIconInfo, SHSTOCKICONINFO, SIID_DOCNOASSOC, SIID_FOLDER, SIID_STACK,
    };
    let id = match paths.entries() {
        [] => return None,
        [(_, true)] => SIID_FOLDER,
        [(_, false)] => SIID_DOCNOASSOC,
        _ => SIID_STACK,
    };
    let mut info = SHSTOCKICONINFO {
        cbSize: size_of::<SHSTOCKICONINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: SHGSI_ICON gives us one owned HICON. Copy its pixels before
    // releasing it. No path or third-party icon handler is involved.
    unsafe {
        if SHGetStockIconInfo(id, SHGSI_ICON, &mut info) < 0 || info.hIcon.is_null() {
            return None;
        }
        let pixels = render(info.hIcon, edge);
        DestroyIcon(info.hIcon);
        pixels
    }
}

pub(super) fn probe(drive: &Drive) -> Volume {
    let mut path: Vec<u16> = drive.root.as_os_str().encode_wide().collect();
    if path.last() != Some(&u16::from(b'\\')) {
        path.push(u16::from(b'\\'));
    }
    path.push(0);
    let mut name = [0u16; 128];
    let mut info = SHFILEINFOW::default();
    let _apartment = Apartment::new();
    let mut volume = Volume::default();
    // SAFETY: the inputs are nul-terminated, output sizes match the arrays,
    // and the icon returned by SHGetFileInfo is destroyed exactly once.
    unsafe {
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
            volume.icon = render(info.hIcon, 32);
            DestroyIcon(info.hIcon);
        }
    }
    volume
}

fn unpremultiply(pixel: &mut [u8; 4]) {
    let alpha = pixel[3];
    if alpha > 0 && alpha < 255 {
        for c in &mut pixel[..3] {
            *c = ((u16::from(*c) * 255) / u16::from(alpha)).min(255) as u8;
        }
    }
}

pub(crate) fn resize_icon(
    icon: &Arc<RenderImage>,
    size: u32,
    edge: u32,
) -> Option<Arc<RenderImage>> {
    if size == edge {
        return Some(icon.clone());
    }
    if !(1..=256).contains(&edge) {
        return None;
    }
    // Interpolate premultiplied colours so transparent pixels do not leave
    // dark fringes. The Shell then needs straight-alpha BGRA again.
    let mut pixels = RgbaImage::from_raw(size, size, icon.as_bytes(0)?.to_vec())?;
    for pixel in pixels.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for c in &mut pixel.0[..3] {
            *c = ((u16::from(*c) * alpha + 127) / 255) as u8;
        }
    }
    let mut resized =
        image::imageops::resize(&pixels, edge, edge, image::imageops::FilterType::Triangle);
    for pixel in resized.pixels_mut() {
        unpremultiply(&mut pixel.0);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(resized)])))
}

fn render(icon: HICON, size: u32) -> Option<Arc<RenderImage>> {
    if !(1..=256).contains(&size) {
        return None;
    }
    let edge = size as i32;
    let len = (edge * edge * 4) as usize;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: edge,
            biHeight: -edge,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let mut pixels = vec![0u8; len];
    // SAFETY: the top-down 32-bit DIB uses exactly len bytes, the bitmap is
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
                bits.write_bytes(0, len);
                if DrawIconEx(dc, 0, 0, icon, edge, edge, 0, null_mut(), DI_NORMAL) != 0 {
                    GdiFlush();
                    std::ptr::copy_nonoverlapping(bits.cast::<u8>(), pixels.as_mut_ptr(), len);
                    // Legacy icons use a mask instead of alpha. Comparing the
                    // same icon over black and white handles both kinds.
                    bits.write_bytes(255, len);
                    if DrawIconEx(dc, 0, 0, icon, edge, edge, 0, null_mut(), DI_NORMAL) != 0 {
                        GdiFlush();
                        let white = std::slice::from_raw_parts(bits.cast::<u8>(), len);
                        for (pixel, light) in pixels
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(white.as_chunks::<4>().0)
                        {
                            pixel[3] = 255 - light[0].saturating_sub(pixel[0]);
                            unpremultiply(pixel);
                        }
                    }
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
    let image = RgbaImage::from_raw(size, size, pixels)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}
