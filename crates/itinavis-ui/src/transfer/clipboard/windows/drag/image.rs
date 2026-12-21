//! Windows sizes the drag window from the supplied bitmap. Before Explorer's
//! first outgoing drag it may add no horizontal space for its own drop tip.
use gpui_kit::{App, FileDragPaths, RenderImage};
use itinavis_files_ui::FileIcon;
use std::sync::Arc;
use windows::Win32::{
    Foundation::{COLORREF, POINT, SIZE},
    Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject},
    System::Com::IDataObject,
    UI::Shell::{IDragSourceHelper2, SHDRAGIMAGE},
};

pub(super) struct DragImage {
    icon: Arc<RenderImage>,
    edge: i32,
}

impl DragImage {
    pub(super) fn new(paths: &FileDragPaths, scale: f32, cx: &App) -> Option<Self> {
        let edge = (64.0 * scale).round().clamp(64.0, 256.0) as i32;
        FileIcon::cached_drag_image(paths, edge as u32, cx)
            .map(|icon| Self { icon, edge })
            .or_else(|| Self::stock(paths, edge))
    }

    pub(super) fn stock(paths: &FileDragPaths, edge: i32) -> Option<Self> {
        let icon = FileIcon::stock_drag_image(paths, edge as u32)?;
        Some(Self { icon, edge })
    }

    // At 150% scaling Explorer adds 436 x 56 px for a drop tip after its
    // first drag, but can initially reserve no extra width. Keep 320 x 48
    // logical pixels clear below and to the right of the 64 px icon.
    fn layout(&self) -> (SIZE, POINT) {
        let edge = self.edge;
        let dip = |n: i32| (n * edge + 32) / 64;
        let hot = POINT {
            x: edge / 2,
            y: edge + dip(4),
        };
        let size = SIZE {
            cx: edge + dip(320),
            cy: hot.y + dip(48),
        };
        (size, hot)
    }

    pub(super) fn attach(
        &self,
        helper: &IDragSourceHelper2,
        data: &IDataObject,
    ) -> windows_core::Result<()> {
        let (size, hot) = self.layout();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let row = self.edge as usize * 4;
        let icon = self
            .icon
            .as_bytes(0)
            .filter(|bytes| bytes.len() == row * self.edge as usize)
            .ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        let mut bits = std::ptr::null_mut();
        // SAFETY: a top-down 32-bit DIB has exactly four bytes per pixel
        // without row padding. Its dimensions are bounded by new(). The
        // icon loader supplies straight-alpha BGRA as required by the helper.
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            if bits.is_null() {
                let _ = DeleteObject(bitmap.into());
                return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into());
            }
            let stride = size.cx as usize * 4;
            let len = stride * size.cy as usize;
            bits.write_bytes(0, len);
            let surface = std::slice::from_raw_parts_mut(bits.cast::<u8>(), len);
            for (dst, src) in surface.chunks_exact_mut(stride).zip(icon.chunks_exact(row)) {
                dst[..row].copy_from_slice(src);
            }
            let image = SHDRAGIMAGE {
                sizeDragImage: size,
                ptOffset: hot,
                hbmpDragImage: bitmap,
                crColorKey: COLORREF(u32::MAX),
            };
            // Only a successful initialization hands the bitmap to the Shell.
            if let Err(error) = helper.InitializeFromBitmap(&image, data) {
                let _ = DeleteObject(bitmap.into());
                return Err(error);
            }
        }
        Ok(())
    }
}
