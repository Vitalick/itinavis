use super::IconKey;
use image::RgbaImage;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGImageByteOrderInfo,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

impl super::SystemIcons for super::NativeIcons {
    fn start() -> Self {
        Self {}
    }
    fn load(&self, key: &IconKey, edge: u32) -> super::Loaded {
        load(key, edge).map(super::render_rgba)
    }
}

pub(super) fn load(key: &IconKey, edge: u32) -> Option<RgbaImage> {
    if !(1..=1024).contains(&edge) {
        return None;
    }

    // The icon worker has no AppKit event loop to drain autoreleased objects.
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        // This API accepts both extensions and UTIs, including on macOS < 11.
        #[allow(deprecated)]
        let for_type = |kind: &str| workspace.iconForFileType(&NSString::from_str(kind));
        let icon = match key {
            IconKey::Local(path, _) => workspace.iconForFile(&NSString::from_str(path.to_str()?)),
            IconKey::Network(_) => return None,
            IconKey::Folder => for_type("public.folder"),
            IconKey::File(ext) if ext.is_empty() => for_type("public.data"),
            IconKey::File(ext) => for_type(ext.to_str()?),
        };
        let size = f64::from(edge);
        let rect = NSRect::new(NSPoint::ZERO, NSSize::new(size, size));
        let mut proposed = rect;
        // SAFETY: AppKit may update the proposed rectangle during this call.
        // Its storage is exclusive and no hint dictionary is provided.
        let source =
            unsafe { icon.CGImageForProposedRect_context_hints(&mut proposed, None, None) }?;
        let mut pixels = RgbaImage::new(edge, edge);
        // SAFETY: sRGB is a constant supplied by Core Graphics. The bounded
        // RGBA buffer outlives the context, which is its only writer.
        unsafe {
            let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB))?;
            let context = CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                edge as usize,
                edge as usize,
                8,
                4 * edge as usize,
                Some(&space),
                CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0,
            )?;
            CGContext::draw_image(Some(&context), rect, Some(&source));
        }
        // Core Graphics bitmap contexts use premultiplied alpha. The common
        // image path expects straight RGBA, including at anti-aliased edges.
        for pixel in pixels.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            if (1..255).contains(&alpha) {
                for c in &mut pixel.0[..3] {
                    *c = ((u16::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        Some(pixels)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appkit_provides_local_and_type_icons_at_the_requested_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("example.txt");
        std::fs::write(&path, "").unwrap();
        for key in [
            IconKey::Local(dir.path().to_owned(), true),
            IconKey::Local(path, false),
            IconKey::Folder,
            IconKey::File("pdf".into()),
            IconKey::File(Default::default()),
        ] {
            let image = load(&key, 48).unwrap();
            assert_eq!(image.dimensions(), (48, 48));
            assert!(image.pixels().any(|pixel| pixel[3] != 0));
        }
    }
}
