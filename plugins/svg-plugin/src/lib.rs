//! Static vector previews using the native viewer media ABI.
include!("../register.rs");

#[path = "../../../sdk/native/media.rs"]
pub mod api;

use resvg::{
    tiny_skia,
    usvg::{self, roxmltree},
};
use std::{
    collections::HashMap,
    io::{self, ErrorKind},
    sync::{Arc, OnceLock},
};

const MAX_SOURCE: usize = 4 * 1024 * 1024;
const MAX_SIDE: f32 = 2048.;
const MAX_NODES: u32 = 50_000;
const _: api::Render = itinavis_svg_render_v1;
const _: api::RenderVector = itinavis_svg_render_v2;

// Probe just the opening tag. An HTML file containing inline graphics should
// remain a text document, as should a source file mentioning "<svg".
fn probe(bytes: &[u8]) -> bool {
    let mut prefix = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    loop {
        prefix = prefix.trim_ascii_start();
        let terminator: &[u8] = if prefix.starts_with(b"<?") {
            b"?>"
        } else if prefix.starts_with(b"<!--") {
            b"-->"
        } else if prefix.starts_with(b"<!DOCTYPE") {
            b">"
        } else {
            let Some(name) = prefix.strip_prefix(b"<") else {
                return false;
            };
            let Some(end) = name
                .iter()
                .position(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>'))
            else {
                return false;
            };
            return name[..end].rsplit(|&b| b == b':').next() == Some(b"svg");
        };
        let Some(end) = prefix
            .windows(terminator.len())
            .position(|s| s == terminator)
        else {
            return false;
        };
        prefix = &prefix[end + terminator.len()..];
    }
}

// The XML node cap alone does not bound a tree after <use> expansion.
fn validate(doc: &roxmltree::Document<'_>) -> io::Result<()> {
    let ids: HashMap<_, _> = doc
        .descendants()
        .filter_map(|node| node.attribute("id").map(|id| (id, node)))
        .collect();
    let mut stack = vec![(doc.root_element(), 0)];
    let mut remaining = MAX_NODES;
    let mut bytes = MAX_SOURCE * 2;
    while let Some((node, depth)) = stack.pop() {
        if depth > 64 || remaining == 0 {
            return Err(ErrorKind::FileTooLarge.into());
        }
        remaining -= 1;
        for attr in node.attributes() {
            bytes = bytes
                .checked_sub(attr.value().len())
                .ok_or(ErrorKind::FileTooLarge)?;
            if node.has_tag_name("use")
                && attr.name() == "href"
                && let Some(id) = attr.value().strip_prefix('#')
                && let Some(&target) = ids.get(id)
            {
                stack.push((target, depth + 1));
            }
        }
        stack.extend(node.children().map(|n| (n, depth + 1)));
    }
    Ok(())
}

fn options(text: bool) -> usvg::Options<'static> {
    let mut options = usvg::Options {
        // Never allow document-controlled paths, network loads, embedded
        // bitmap decoders or nested SVG images in this in-process provider.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(|_, _, _| None),
        },
        ..Default::default()
    };
    if text {
        static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
        options.fontdb = FONTS
            .get_or_init(|| {
                let mut db = usvg::fontdb::Database::new();
                db.load_system_fonts();
                Arc::new(db)
            })
            .clone();
    }
    options
}

// Isolated groups and filters can allocate intermediate bitmaps much
// larger than the viewport. Bound the total pixel count on each branch.
fn check_layers(group: &usvg::Group, scale: f32, mut budget: f32) -> io::Result<()> {
    if group.should_isolate() {
        let bbox = group.abs_layer_bounding_box();
        let layers = group
            .filters()
            .iter()
            .map(|f| f.primitives().len() + 3)
            .sum::<usize>();
        let area = (bbox.width() * scale + 6.) * (bbox.height() * scale + 6.);
        budget -= area * (1 + layers) as f32;
        if !budget.is_finite() || budget < 0. {
            return Err(ErrorKind::FileTooLarge.into());
        }
    }
    for node in group.children() {
        if let usvg::Node::Group(child) = node {
            check_layers(child, scale, budget)?;
        }
    }
    Ok(())
}

fn render(bytes: &[u8], page: u32) -> io::Result<(u32, u32, u32, Vec<u8>)> {
    render_vector(bytes, page, 0, &mut api::VectorSize::default())
}

fn render_vector(
    bytes: &[u8],
    page: u32,
    target: u32,
    intrinsic: &mut api::VectorSize,
) -> io::Result<(u32, u32, u32, Vec<u8>)> {
    if page != 0 {
        return Err(ErrorKind::InvalidInput.into());
    }
    if bytes.len() > MAX_SOURCE {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let input = std::str::from_utf8(bytes).map_err(|_| ErrorKind::InvalidData)?;
    let xml = roxmltree::Document::parse_with_options(
        input,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_NODES,
            entity_resolver: None,
        },
    )
    .map_err(|_| ErrorKind::InvalidData)?;
    validate(&xml)?;
    let options = options(xml.descendants().any(|n| n.has_tag_name("text")));
    let tree = usvg::Tree::from_xmltree(&xml, &options).map_err(|_| ErrorKind::InvalidData)?;
    // Pattern tile allocations depend on the painting transform, not on
    // the output dimensions. Leave them to an external viewer.
    if !tree.patterns().is_empty() {
        return Err(ErrorKind::Unsupported.into());
    }
    let size = tree.size();
    intrinsic.width = size.width().round().max(1.) as u32;
    intrinsic.height = size.height().round().max(1.) as u32;
    let longest = size.width().max(size.height());
    let native = (MAX_SIDE / longest).min(1.);
    let mut scale = ((target as f32).min(MAX_SIDE) / longest).max(native);
    if !scale.is_finite() {
        return Err(ErrorKind::FileTooLarge.into());
    }
    // Scale vector paths before rasterization. Reduce supersampling for costly
    // filter layers instead of rejecting an otherwise displayable document.
    while let Err(error) = check_layers(tree.root(), scale, 24. * 1024. * 1024.) {
        if scale <= native {
            return Err(error);
        }
        scale = (scale * 0.5).max(native);
    }
    let dim = |value: f32| (value * scale).round().clamp(1., MAX_SIDE) as u32;
    let (width, height) = (dim(size.width()), dim(size.height()));
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(ErrorKind::FileTooLarge)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia stores premultiplied channels. The media ABI promises straight RGBA.
    let mut rgba = pixmap.take();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if (1..255).contains(&alpha) {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha) as u8;
            }
        }
    }
    Ok((width, height, 1, rgba))
}

/// # Safety
/// Request data and the callback must remain valid for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_svg_render_v1(request: api::Request) -> u32 {
    // SAFETY: media ABI v1 borrows both buffers for synchronous use only.
    unsafe { request.run(probe, render) }
}

/// # Safety
/// The request borrows the v1 source and callback. The host must also lend
/// exclusive writable storage for the intrinsic dimensions until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_svg_render_v2(
    request: api::Request,
    target: u32,
    intrinsic: *mut api::VectorSize,
) -> u32 {
    // SAFETY: the caller supplies the temporary output described above.
    let Some(intrinsic) = (unsafe { intrinsic.as_mut() }) else {
        return api::INVALID;
    };
    // SAFETY: borrowed buffers are used only during this synchronous call.
    unsafe {
        request.run(probe, |bytes, page| {
            render_vector(bytes, page, target, intrinsic)
        })
    }
}

#[cfg(test)]
mod tests;
