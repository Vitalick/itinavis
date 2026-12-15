//! Media ABI v1. Decode on the calling thread. A null callback probes only
//! the signature of the supplied prefix and must not decode the file.
//! Request bytes, callback and context are borrowed until Render returns.
//! A successful render delivers exactly one tightly packed, top-down RGBA8
//! frame with straight alpha. The module retains ownership of those pixels.

use std::{ffi::c_void, io, ops::Deref, panic::AssertUnwindSafe};

pub const IMAGE_SYMBOL: &[u8] = b"itinavis_image_render_v1\0";
pub const SVG_SYMBOL: &[u8] = b"itinavis_svg_render_v1\0";
pub const SVG_VECTOR_SYMBOL: &[u8] = b"itinavis_svg_render_v2\0";
pub const PDF_SYMBOL: &[u8] = b"itinavis_pdf_render_v1\0";
/// Hard in-memory decoder ceiling, independent of the remote consent threshold.
pub const MAX_DOCUMENT: usize = 256 * 1024 * 1024;
pub const MAX_SIDE: u32 = 16_384;
pub const MAX_PIXELS: u64 = 4096 * 4096;
pub const PDF_MAX_SIDE: u32 = 2048;
pub const OK: u32 = 0;
pub const UNSUPPORTED: u32 = 1;
pub const INVALID: u32 = 2;
pub const LIMIT: u32 = 3;
pub const PROTECTED: u32 = 4;
pub const NO_PAGE: u32 = 5;

#[repr(C)]
pub struct Request {
    pub data: *const u8,
    pub len: usize,
    /// Zero-based page. A still image has a single page.
    pub page: u32,
    pub context: *mut c_void,
    pub receive: Option<Receive>,
}

#[repr(C)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pages: u32,
    pub pixels: *const u8,
    pub len: usize,
}

pub type Receive = unsafe extern "C" fn(*mut c_void, Frame);
pub type Render = unsafe extern "C" fn(Request) -> u32;

/// Intrinsic document dimensions in CSS pixels, separate from the raster.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct VectorSize {
    pub width: u32,
    pub height: u32,
}

/// Optional SVG extension. The requested longer side is in physical pixels.
/// A provider may reduce it to respect its memory budget. The host lends a
/// writable VectorSize until return and receives the usual v1 frame callback.
pub type RenderVector = unsafe extern "C" fn(Request, u32, *mut VectorSize) -> u32;

impl Frame {
    pub fn valid(&self, page: u32, max_side: u32) -> bool {
        let pixels = u64::from(self.width) * u64::from(self.height);
        !self.pixels.is_null()
            && page < self.pages
            && (1..=max_side).contains(&self.width)
            && (1..=max_side).contains(&self.height)
            && pixels <= MAX_PIXELS
            && self.len == pixels as usize * 4
    }
}

impl Request {
    /// Provider helper for synchronous probes and renders. The returned
    /// buffer may be owned by a codec or the operating system.
    ///
    /// # Safety
    /// The host must provide readable data for len bytes. If receive is set,
    /// it must accept the live context, copy any pixels it needs before
    /// returning, and never unwind or retain pointers into the frame.
    pub unsafe fn run<B: Deref<Target = [u8]>>(
        self,
        supports: fn(&[u8]) -> bool,
        render: impl FnOnce(&[u8], u32) -> io::Result<(u32, u32, u32, B)>,
    ) -> u32 {
        if self.len > MAX_DOCUMENT {
            return LIMIT;
        }
        if self.data.is_null() {
            return INVALID;
        }
        // SAFETY: the length is bounded above and the host lends the bytes.
        let bytes = unsafe { std::slice::from_raw_parts(self.data, self.len) };
        std::panic::catch_unwind(AssertUnwindSafe(|| {
            if !supports(bytes) {
                return UNSUPPORTED;
            }
            let Some(receive) = self.receive else {
                return OK;
            };
            let (width, height, pages, pixels) = match render(bytes, self.page) {
                Ok(frame) => frame,
                Err(error) => {
                    return match error.kind() {
                        io::ErrorKind::FileTooLarge => LIMIT,
                        io::ErrorKind::PermissionDenied => PROTECTED,
                        io::ErrorKind::InvalidInput => NO_PAGE,
                        io::ErrorKind::Unsupported => UNSUPPORTED,
                        _ => INVALID,
                    };
                }
            };
            let frame = Frame {
                width,
                height,
                pages,
                pixels: pixels.as_ptr(),
                len: pixels.len(),
            };
            if !frame.valid(self.page, MAX_SIDE) {
                return INVALID;
            }
            // SAFETY: pixels remain live until the host callback returns.
            unsafe { receive(self.context, frame) };
            OK
        }))
        .unwrap_or(INVALID)
    }
}
