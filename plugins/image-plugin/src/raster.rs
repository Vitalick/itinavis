//! Bounded still previews. The caller limits the encoded file before reading it.
use crate::api::{MAX_PIXELS, MAX_SIDE};
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits, RgbaImage};
use std::io::{self, Cursor, ErrorKind};

const MAX_DECODED_BYTES: u64 = MAX_PIXELS * 4;

fn format(bytes: &[u8]) -> Option<ImageFormat> {
    use ImageFormat::{Bmp, Gif, Ico, Jpeg, Png, Tiff, WebP};
    image::guess_format(bytes)
        .ok()
        .filter(|f| matches!(f, Bmp | Gif | Ico | Jpeg | Png | Tiff | WebP))
}

/// Check the file signature without decoding or trusting a file extension.
pub fn supports(bytes: &[u8]) -> bool {
    format(bytes).is_some()
}

fn decode_error(error: ImageError) -> io::Error {
    let kind = match error {
        ImageError::Limits(_) => ErrorKind::FileTooLarge,
        ImageError::Unsupported(_) => ErrorKind::Unsupported,
        _ => ErrorKind::InvalidData,
    };
    io::Error::new(kind, error)
}

fn check_size((width, height): (u32, u32), bytes: u64) -> io::Result<()> {
    if width == 0 || height == 0 {
        return Err(ErrorKind::InvalidData.into());
    }
    // Both the decoder's native buffer (possibly 16-bit or float) and the
    // converted RGBA8 output (possibly larger than grayscale) must fit.
    if u64::from(width) * u64::from(height) > MAX_PIXELS || bytes > MAX_DECODED_BYTES {
        return Err(ErrorKind::FileTooLarge.into());
    }
    Ok(())
}

/// Decode one frame with EXIF orientation applied, preserving straight alpha.
///
/// # Errors
/// Rejects unsupported, invalid or oversized images before returning pixels.
pub fn decode(bytes: &[u8]) -> io::Result<RgbaImage> {
    let format = format(bytes).ok_or(ErrorKind::Unsupported)?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    check_size(decoder.dimensions(), decoder.total_bytes())?;
    let orientation = decoder.orientation().map_err(decode_error)?;
    // The non-animating decoder reads only the first image of a GIF or WebP.
    let mut image = DynamicImage::from_decoder(decoder).map_err(decode_error)?;
    if crate::sdk::setting_bool("auto_orientation").unwrap_or(true) {
        image.apply_orientation(orientation);
    }
    Ok(image.into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::{gif::GifEncoder, jpeg::JpegEncoder};
    use image::{Frame, ImageEncoder, Rgba};

    fn encode(pixels: RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(pixels)
            .write_to(&mut bytes, format)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn preserves_color_and_alpha_without_swapping_channels() {
        let pixels = RgbaImage::from_raw(2, 1, vec![241, 24, 10, 128, 12, 4, 192, 255]).unwrap();
        for format in [
            ImageFormat::Png,
            ImageFormat::WebP,
            ImageFormat::Bmp,
            ImageFormat::Ico,
            ImageFormat::Tiff,
        ] {
            let bytes = encode(pixels.clone(), format);
            assert!(supports(&bytes[..12]));
            assert_eq!(decode(&bytes).unwrap(), pixels, "{format:?}");
        }
    }

    #[test]
    fn gif_returns_first_frame() {
        let mut bytes = Vec::new();
        let first = RgbaImage::from_pixel(2, 1, Rgba([255, 0, 0, 255]));
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            encoder.encode_frame(Frame::new(first.clone())).unwrap();
            let second = RgbaImage::from_pixel(2, 1, Rgba([0, 0, 255, 255]));
            encoder.encode_frame(Frame::new(second)).unwrap();
        }
        assert_eq!(decode(&bytes).unwrap(), first);
    }

    #[test]
    fn jpeg_uses_exif_orientation() {
        let mut bytes = Vec::new();
        let mut encoder = JpegEncoder::new(&mut bytes);
        // Little-endian TIFF directory with tag 0x0112 set to 6 (90° clockwise).
        let exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        encoder.set_exif_metadata(exif.to_vec()).unwrap();
        encoder
            .encode(&[0, 255], 2, 1, image::ExtendedColorType::L8)
            .unwrap();
        let pixels = decode(&bytes).unwrap();
        assert_eq!(pixels.dimensions(), (1, 2));
        assert!(pixels[(0, 0)][0] < pixels[(0, 1)][0]);
    }

    #[test]
    fn rejects_unknown_formats_and_broken_headers() {
        for bytes in [b"".as_slice(), b"note.png", b"<svg/>", b"P6\n1 1\n255\nabc"] {
            assert!(!supports(bytes));
            assert_eq!(decode(bytes).unwrap_err().kind(), ErrorKind::Unsupported);
        }
        for bytes in [
            b"\x89PNG\r\n\x1a\n".as_slice(),
            b"GIF89a",
            b"\xff\xd8\xff",
            b"RIFF\0\0\0\0WEBP",
            b"BM",
            b"\0\0\x01\0",
            b"II*\0",
        ] {
            assert!(supports(bytes));
            assert!(decode(bytes).is_err());
        }
    }

    #[test]
    fn bounds_both_dimensions_pixels_and_native_bytes() {
        for (w, h) in [(MAX_SIDE + 1, 1), (1, MAX_SIDE + 1)] {
            let bytes = encode(RgbaImage::new(w, h), ImageFormat::Png);
            assert_eq!(decode(&bytes).unwrap_err().kind(), ErrorKind::FileTooLarge);
        }
        assert!(check_size((0, 1), 0).is_err());
        assert!(check_size((4096, 4096), MAX_DECODED_BYTES).is_ok());
        assert!(check_size((4096, 4097), MAX_PIXELS + 4096).is_err());
        assert!(check_size((4096, 4096), MAX_PIXELS * 8).is_err());
    }
}
