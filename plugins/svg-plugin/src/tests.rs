use super::*;
use std::ffi::c_void;

#[test]
fn probe_inspects_the_document_root_only() {
    assert!(probe(
        b"\xef\xbb\xbf<?xml version='1.0'?>\n<!-- icon --> <svg width="
    ));
    assert!(probe(b"<s:svg xmlns:s="));
    assert!(!probe(b"<html><svg width='2'/></html>"));
    assert!(!probe(b"<!-- <svg width='2'/> --> <other/>"));
    assert!(!probe(b"<svgfont/>"));
}

unsafe extern "C" fn receive(context: *mut c_void, frame: api::Frame) {
    // SAFETY: this test owns context and the provider lends its pixels.
    unsafe {
        let out = &mut *context.cast::<Vec<u8>>();
        out.extend_from_slice(std::slice::from_raw_parts(frame.pixels, frame.len));
    }
}

#[test]
fn renders_a_single_straight_alpha_frame_through_the_abi() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="1">
        <rect width="1" height="1" fill="red" opacity=".5"/></svg>"#;
    let mut out = Vec::<u8>::new();
    let request = |page, pixels: &mut Vec<u8>| api::Request {
        data: svg.as_ptr(),
        len: svg.len(),
        page,
        context: std::ptr::from_mut(pixels).cast(),
        receive: Some(receive),
    };
    // SAFETY: request points at the live local buffers.
    unsafe {
        assert_eq!(itinavis_svg_render_v1(request(1, &mut out)), api::NO_PAGE);
        assert!(out.is_empty());
        assert_eq!(itinavis_svg_render_v1(request(0, &mut out)), api::OK);
    }
    assert_eq!(out, [255, 0, 0, 128, 0, 0, 0, 0]);
}

#[test]
fn vector_request_rasterizes_viewbox_and_icon_at_the_target_resolution() {
    for (svg, side, expected) in [
        (
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 8">
            <path fill="red" d="M0 0H8V8H0Z"/></svg>"#
                .as_slice(),
            1536,
            (16, 8, 1536, 768),
        ),
        (
            br#"<svg width="12" height="24">
            <rect width="6" height="24" fill="red"/></svg>"#
                .as_slice(),
            4096,
            (12, 24, 1024, 2048),
        ),
    ] {
        let mut pixels = Vec::<u8>::new();
        let mut intrinsic = api::VectorSize::default();
        let request = api::Request {
            data: svg.as_ptr(),
            len: svg.len(),
            page: 0,
            context: std::ptr::from_mut(&mut pixels).cast(),
            receive: Some(receive),
        };
        // SAFETY: the source and both output buffers live until the call returns.
        assert_eq!(
            unsafe { itinavis_svg_render_v2(request, side, &mut intrinsic) },
            api::OK
        );
        let (w, h, raster_w, raster_h) = expected;
        assert_eq!((intrinsic.width, intrinsic.height), (w, h));
        assert_eq!(pixels.len(), raster_w * raster_h * 4);
        assert_eq!(&pixels[..4], &[255, 0, 0, 255]);
        assert_eq!(&pixels[(raster_w - 1) * 4..raster_w * 4], &[0; 4]);
    }
}

#[test]
fn scales_down_large_vectors_and_ignores_external_images() {
    let bytes = br##"<svg width="1000000" height="500000">
        <defs><rect id="a" width="500000" height="500000" fill="red"/></defs>
        <use href="#a"/>
        <image href="file:///ignored.png" width="1000000" height="500000"/>
        <image href="https://invalid.invalid/image.svg" width="1000000" height="500000"/>
    </svg>"##;
    let (w, h, _, pixels) = render(bytes, 0).unwrap();
    assert_eq!((w, h), (2048, 1024));
    assert_eq!(&pixels[..4], &[255, 0, 0, 255]);
    assert_eq!(&pixels[pixels.len() - 4..], &[0, 0, 0, 0]);
}

#[test]
fn rejects_malformed_documents_and_excessive_work() {
    assert!(render(b"<svg", 0).is_err());
    assert!(render(br#"<!DOCTYPE svg [<!ENTITY x "x">]><svg>&x;</svg>"#, 0).is_err());
    let cycle = br##"<svg><g id="a"><use href="#a"/></g></svg>"##;
    assert_eq!(
        render(cycle, 0).unwrap_err().kind(),
        ErrorKind::FileTooLarge
    );
    let pattern = br##"<svg width="32" height="32"><defs>
        <pattern id="a" patternUnits="userSpaceOnUse" width="900000" height="900000">
        <rect width="1" height="1"/></pattern></defs>
        <rect width="32" height="32" fill="url(#a)"/></svg>"##;
    assert_eq!(
        render(pattern, 0).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    let mut large = b"<svg>".to_vec();
    large.resize(MAX_SOURCE + 1, b' ');
    assert_eq!(
        render(&large, 0).unwrap_err().kind(),
        ErrorKind::FileTooLarge
    );
}
