//! The PDF provider is available only on systems with the Windows PDF engine.
#![cfg(windows)]

include!("../../../plugins/modules/pdf.rs");

#[path = "../../../sdk/native/media.rs"]
pub mod api;
mod pdf;

const _: api::Render = itinavis_pdf_render_v1;

/// # Safety
/// The request must meet the input and callback requirements of media ABI v1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_pdf_render_v1(request: api::Request) -> u32 {
    // SAFETY: the caller keeps the request live through this synchronous call.
    unsafe { request.run(|bytes| bytes.starts_with(b"%PDF-"), pdf::render) }
}
