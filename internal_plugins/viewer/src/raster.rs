//! Host adapter shared by the independent raster and PDF viewers.
#[path = "../../../sdk/native/media.rs"]
pub mod api;

use api::{Frame, Render, Request};
use itinavis_plugins::{Plugin, native_symbol};
use std::{
    ffi::c_void,
    io::{self, ErrorKind},
};

/// Tightly packed, top-down pixels copied from a provider into host memory.
#[derive(Debug)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct Output {
    page: u32,
    pdf: bool,
    frame: Option<(Pixels, u32)>,
    invalid: bool,
}

unsafe extern "C" fn receive(context: *mut c_void, frame: Frame) {
    // SAFETY: render lends its unique output until the synchronous call ends.
    let out = unsafe { &mut *context.cast::<Output>() };
    let max = if out.pdf {
        api::PDF_MAX_SIDE
    } else {
        api::MAX_SIDE
    };
    if out.frame.is_some() || !frame.valid(out.page, max) || (!out.pdf && frame.pages != 1) {
        out.invalid = true;
        return;
    }
    let mut rgba = Vec::new();
    if rgba.try_reserve_exact(frame.len).is_err() {
        out.invalid = true;
        return;
    }
    // SAFETY: the provider lends this buffer for the callback. Its checked
    // byte count equals width * height * 4 and fits the host's pixel budget.
    rgba.extend_from_slice(unsafe { std::slice::from_raw_parts(frame.pixels, frame.len) });
    out.frame = Some((
        Pixels {
            width: frame.width,
            height: frame.height,
            rgba,
        },
        frame.pages,
    ));
}

fn provider(plugin: Plugin) -> Option<Render> {
    let name = match plugin {
        Plugin::Image => api::IMAGE_SYMBOL,
        Plugin::Svg => api::SVG_SYMBOL,
        Plugin::Pdf => api::PDF_SYMBOL,
        _ => return None,
    };
    // SAFETY: both v1 exports have signature Render. The registry admits
    // enabled providers only and holds their libraries for the process.
    unsafe { native_symbol::<Render>(plugin, name) }
}

pub(crate) fn probe(plugin: Plugin, bytes: &[u8]) -> bool {
    let Some(render) = provider(plugin) else {
        return false;
    };
    let request = Request {
        data: bytes.as_ptr(),
        len: bytes.len(),
        page: 0,
        context: std::ptr::null_mut(),
        receive: None,
    };
    // SAFETY: the probe only borrows bytes during the synchronous call.
    unsafe { render(request) == api::OK }
}

pub(crate) fn render(plugin: Plugin, bytes: &[u8], page: u32) -> io::Result<(Pixels, u32)> {
    let render = provider(plugin).ok_or(ErrorKind::Unsupported)?;
    frame(plugin, bytes, page, |request| {
        // SAFETY: frame lends bytes and the callback context only during this call.
        unsafe { render(request) }
    })
}

fn frame(
    plugin: Plugin,
    bytes: &[u8],
    page: u32,
    render: impl FnOnce(Request) -> u32,
) -> io::Result<(Pixels, u32)> {
    if bytes.len() > api::MAX_DOCUMENT {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let mut out = Output {
        page,
        pdf: plugin == Plugin::Pdf,
        frame: None,
        invalid: false,
    };
    let request = Request {
        data: bytes.as_ptr(),
        len: bytes.len(),
        page,
        context: std::ptr::from_mut(&mut out).cast(),
        receive: Some(receive),
    };
    match render(request) {
        api::OK if !out.invalid => out.frame.ok_or_else(|| ErrorKind::InvalidData.into()),
        api::LIMIT => Err(ErrorKind::FileTooLarge.into()),
        api::UNSUPPORTED => Err(ErrorKind::Unsupported.into()),
        api::NO_PAGE => Err(ErrorKind::InvalidInput.into()),
        api::PROTECTED => Err(ErrorKind::PermissionDenied.into()),
        _ => Err(ErrorKind::InvalidData.into()),
    }
}

/// Missing and disabled viewers decline the prefix, so the normal viewer
/// can display text or hex without requesting the entire file.
pub fn supports(bytes: &[u8]) -> bool {
    probe(Plugin::Image, bytes) || svg(bytes)
}

pub fn svg(bytes: &[u8]) -> bool {
    probe(Plugin::Svg, bytes)
}

/// Rasterize at display density, retaining the intrinsic size for the 100% view.
pub fn decode_svg(bytes: &[u8], target: u32) -> io::Result<(Pixels, api::VectorSize)> {
    // SAFETY: this optional extension exports the exact RenderVector signature.
    let render_vector =
        unsafe { native_symbol::<api::RenderVector>(Plugin::Svg, api::SVG_VECTOR_SYMBOL) };
    let mut intrinsic = api::VectorSize::default();
    let (pixels, _) = if let Some(render_vector) = render_vector {
        frame(Plugin::Svg, bytes, 0, |request| {
            // SAFETY: the source, callback and intrinsic size outlive the call.
            unsafe { render_vector(request, target, &mut intrinsic) }
        })?
    } else {
        render(Plugin::Svg, bytes, 0)?
    };
    if intrinsic.width == 0 || intrinsic.height == 0 {
        intrinsic.width = pixels.width;
        intrinsic.height = pixels.height;
    }
    Ok((pixels, intrinsic))
}

pub fn decode(bytes: &[u8]) -> io::Result<Pixels> {
    let plugin = if probe(Plugin::Svg, bytes) {
        Plugin::Svg
    } else {
        Plugin::Image
    };
    render(plugin, bytes, 0).map(|(frame, _)| frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_validates_dimensions_page_count_and_duplicate_replies() {
        let rgba = [1, 2, 3, 4];
        let frame = || Frame {
            width: 1,
            height: 1,
            pages: 1,
            pixels: rgba.as_ptr(),
            len: 4,
        };
        let mut out = Output {
            page: 0,
            pdf: false,
            frame: None,
            invalid: false,
        };
        for bad in [
            Frame {
                width: u32::MAX,
                height: u32::MAX,
                ..frame()
            },
            Frame {
                pages: 0,
                ..frame()
            },
            Frame {
                pages: 2,
                ..frame()
            },
            Frame { len: 3, ..frame() },
            Frame {
                pixels: std::ptr::null(),
                ..frame()
            },
        ] {
            // SAFETY: all non-null buffers are live and bounded by rgba.
            unsafe { receive(std::ptr::from_mut(&mut out).cast(), bad) };
            assert!(out.invalid && out.frame.is_none());
            out.invalid = false;
        }
        // SAFETY: each call exclusively borrows out and reads four live bytes.
        unsafe {
            receive(std::ptr::from_mut(&mut out).cast(), frame());
            receive(std::ptr::from_mut(&mut out).cast(), frame());
        }
        assert!(out.invalid);
        assert_eq!(out.frame.unwrap().0.rgba, rgba);
    }
}
