//! Bounded raster image previews. This provider owns the image codecs.
include!("../../../plugins/modules/image.rs");

#[path = "../../../sdk/native/media.rs"]
pub mod api;
mod raster;

const _: api::Render = itinavis_image_render_v1;

fn probe(bytes: &[u8]) -> bool {
    // The BMP decoder sniffs only "BM". Every supported BMP has zeros in
    // the header. Avoid requesting a remote download for "BMP notes" text.
    if bytes.starts_with(b"BM") && bytes.len() > 2 && !bytes.contains(&0) {
        return false;
    }
    raster::supports(bytes)
}

/// # Safety
/// The request must meet the input and callback requirements of media ABI v1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_image_render_v1(request: api::Request) -> u32 {
    // SAFETY: the caller keeps the request live through this synchronous call.
    unsafe {
        request.run(probe, |bytes, page| {
            if page != 0 {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            let image = raster::decode(bytes)?;
            Ok((image.width(), image.height(), 1, image.into_raw()))
        })
    }
}
