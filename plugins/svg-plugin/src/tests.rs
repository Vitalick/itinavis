use super::*;
use std::ffi::c_void;

const RED_PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

#[test]
fn renders_embedded_png_directly_and_through_a_clipped_pattern() {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
                 width="12" height="4">
            <image width="4" height="4" href="{RED_PNG}"/>
            <g clip-path="url(#clip)">
                <rect x="4" width="8" height="4" fill="url(#tile)"/>
            </g>
            <defs>
                <pattern id="tile" patternContentUnits="objectBoundingBox" width="1" height="1">
                    <use xlink:href="#photo" transform="scale(0.25)"/>
                </pattern>
                <clipPath id="clip"><rect x="4" width="4" height="4"/></clipPath>
                <image id="photo" width="4" height="4" xlink:href="{RED_PNG}"/>
            </defs>
        </svg>"##
    );
    let mut intrinsic = api::VectorSize::default();
    let (w, h, _, pixels) = render_vector(svg.as_bytes(), 0, 120, &mut intrinsic).unwrap();
    assert_eq!((intrinsic.width, intrinsic.height, w, h), (12, 4, 120, 40));
    for (x, expected) in [
        (20, [255, 0, 0, 255]),
        (60, [255, 0, 0, 255]),
        (100, [0; 4]),
    ] {
        let at = (20 * w as usize + x) * 4;
        assert_eq!(&pixels[at..at + 4], &expected, "pixel at x={x}");
    }
}

#[test]
fn embedded_image_limits_use_the_intrinsic_size_before_decoding() {
    // The PNG header declares 8192 x 8192 even though the document draws one pixel.
    let svg = br#"<svg width="1" height="1"><image width="1" height="1"
        href="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAIAAAACAACAYAAAByqspZAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg=="/></svg>"#;
    assert_eq!(render(svg, 0).unwrap_err().kind(), ErrorKind::FileTooLarge);
}

#[test]
fn pattern_limits_include_transforms_and_repeated_strokes() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32">
        <pattern id="a" patternUnits="userSpaceOnUse" width="16" height="16"
                 patternTransform="scale(2)">
            <rect width="8" height="8" fill="red"/>
        </pattern>
        <g transform="scale(2)">
            <rect width="8" height="8" fill="url(#a)" stroke="url(#a)"/>
        </g>
    </svg>"##;
    let tree = usvg::Tree::from_str(svg, &options(false)).unwrap();
    limits::check(tree.root(), 1.).unwrap();
    // At 64x a single tile fits, but using it for both fill and stroke exceeds the budget.
    assert_eq!(
        limits::check(tree.root(), 64.).unwrap_err().kind(),
        ErrorKind::FileTooLarge
    );
    assert_eq!(
        limits::check(tree.root(), 512.).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
}

#[test]
fn embedded_svg_and_external_references_are_not_resolved() {
    let resolver = options(false);
    let href = &resolver.image_href_resolver;
    let vector =
        Arc::new(br#"<svg width="1" height="1"><rect width="1" height="1"/></svg>"#.to_vec());
    for mime in ["image/svg+xml", "text/plain"] {
        assert!((href.resolve_data)(mime, vector.clone(), &resolver).is_none());
    }
    for path in [
        "file:///tmp/picture.png",
        "photo.jpg",
        "https://example.com/image.png",
    ] {
        assert!((href.resolve_string)(path, &resolver).is_none());
    }
}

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
