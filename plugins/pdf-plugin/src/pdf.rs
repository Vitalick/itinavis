//! Single-page PDF preview on a worker thread. Neither local nor remote
//! documents need a temporary file or a registered desktop application.

use crate::api::{MAX_DOCUMENT, MAX_PIXELS, MAX_SIDE, PDF_MAX_SIDE as MAX_EDGE};
use std::io::{self, ErrorKind};
use windows::{
    Data::Pdf::{PdfDocument, PdfPage, PdfPageRenderOptions},
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{E_ACCESSDENIED, ERROR_INVALID_PASSWORD, ERROR_WRONG_PASSWORD},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    },
    core::Array,
};

// Room for an incompressible 32-bit image, scanline filters and PNG framing.
const MAX_PNG: u64 = 20 * 1024 * 1024;

/// Render one zero-based page and return the document's page count.
/// Run on a background thread that can join WinRT operations synchronously.
///
/// # Errors
/// Rejects invalid files, documents above the decoder ceiling, password challenges and
/// out-of-range pages. Propagates WinRT initialization and rendering failures.
pub fn render(bytes: &[u8], page_index: u32) -> io::Result<(u32, u32, u32, Array<u8>)> {
    if bytes.len() > MAX_DOCUMENT {
        return Err(ErrorKind::FileTooLarge.into());
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err(ErrorKind::InvalidData.into());
    }

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: this guard stays on the calling thread, outlives all
            // WinRT objects below and balances exactly one successful call.
            unsafe { RoUninitialize() };
        }
    }
    // SAFETY: a worker already in an incompatible apartment returns an error.
    // Both S_OK and S_FALSE need a matching RoUninitialize.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;

    let input = InMemoryRandomAccessStream::new()?;
    {
        let writer = DataWriter::CreateDataWriter(&input)?;
        writer.WriteBytes(bytes)?;
        if writer.StoreAsync()?.join()? as usize != bytes.len() {
            return Err(ErrorKind::WriteZero.into());
        }
        writer.DetachStream()?;
    }
    input.Seek(0)?;
    let document = PdfDocument::LoadFromStreamAsync(&input)?
        .join()
        .map_err(|error| {
            // Previewing a document never prompts for or stores a password.
            if [
                E_ACCESSDENIED,
                ERROR_INVALID_PASSWORD.to_hresult(),
                ERROR_WRONG_PASSWORD.to_hresult(),
            ]
            .contains(&error.code())
            {
                ErrorKind::PermissionDenied
            } else {
                ErrorKind::InvalidData
            }
        })?;
    let count = document.PageCount()?;
    if count == 0 {
        return Err(ErrorKind::InvalidData.into());
    }
    if page_index >= count {
        return Err(ErrorKind::InvalidInput.into());
    }
    let page = document.GetPage(page_index)?;
    let frame = render_page(&page);
    let closed = page.Close();
    let (width, height, pixels) = frame?;
    closed?;
    Ok((width, height, count, pixels))
}

fn dimensions(width: f32, height: f32) -> io::Result<(u32, u32)> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(ErrorKind::InvalidData.into());
    }
    let scale = (MAX_EDGE as f32 / width.max(height)).min(2.0);
    let edge = |value: f32| ((value * scale).round() as u32).clamp(1, MAX_EDGE);
    Ok((edge(width), edge(height)))
}

fn render_page(page: &PdfPage) -> io::Result<(u32, u32, Array<u8>)> {
    let size = page.Size()?;
    let (width, height) = dimensions(size.Width, size.Height)?;
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth(width)?;
    options.SetDestinationHeight(height)?;
    let output = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&output, &options)?
        .join()?;
    let len = output.Size()?;
    if !(1..=MAX_PNG).contains(&len) {
        return Err(ErrorKind::InvalidData.into());
    }
    output.Seek(0)?;
    // Keep the OS-rendered page in WinRT until the host takes its one copy.
    // PDF previews work independently of the optional image codec provider.
    let decoder = BitmapDecoder::CreateAsync(&output)?.join()?;
    let (actual_w, actual_h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    if !(1..=MAX_SIDE).contains(&actual_w)
        || !(1..=MAX_SIDE).contains(&actual_h)
        || u64::from(actual_w) * u64::from(actual_h) > MAX_PIXELS
    {
        return Err(ErrorKind::FileTooLarge.into());
    }
    // At 150% display scaling WinRT can render 3072 pixels for a requested
    // edge of 2048. Normalize before transferring the pixels to the host.
    let transform = BitmapTransform::new()?;
    if (actual_w, actual_h) != (width, height) {
        transform.SetScaledWidth(width)?;
        transform.SetScaledHeight(height)?;
    }
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?
        .DetachPixelData()?;
    if pixels.len() != (width * height * 4) as usize {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok((width, height, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    fn document(size: &str) -> Vec<u8> {
        let mut pdf = String::from("%PDF-1.4\n");
        let mut xref = String::from("xref\n0 7\n0000000000 65535 f \n");
        let content = |color: &str| {
            let ops = format!("{color} rg 0 0 120 120 re f\n");
            format!("<< /Length {} >>\nstream\n{ops}endstream", ops.len())
        };
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /Resources << >> >>".to_owned(),
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {size}] /Contents 5 0 R >>"),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 60 120] /Contents 6 0 R >>".to_owned(),
            content("1 0 0"),
            content("0 0 1"),
        ];
        for (i, object) in objects.iter().enumerate() {
            writeln!(xref, "{:010} 00000 n ", pdf.len()).unwrap();
            writeln!(pdf, "{} 0 obj\n{object}\nendobj", i + 1).unwrap();
        }
        let start = pdf.len();
        writeln!(
            pdf,
            "{xref}trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF"
        )
        .unwrap();
        pdf.into_bytes()
    }

    #[test]
    fn renders_requested_page_and_rejects_missing_pages() -> io::Result<()> {
        let bytes = document("120 60");
        for index in 0..2 {
            let (width, height, count, pixels) = render(&bytes, index)?;
            assert_eq!(count, 2);
            assert_eq!(width > height, index == 0);
            let offset = ((height / 2 * width + width / 2) * 4) as usize;
            let pixel = &pixels[offset..offset + 4];
            assert_eq!(pixel[0] > pixel[2], index == 0);
            assert_eq!(pixel[3], 255);
        }
        assert_eq!(
            render(&bytes, 2).err().unwrap().kind(),
            ErrorKind::InvalidInput
        );
        assert!(render(b"%PDF-1.4\ninvalid", 0).is_err());
        Ok(())
    }

    #[test]
    fn large_page_is_bounded_even_with_display_scaling() -> io::Result<()> {
        let (width, height, _, pixels) = render(&document("612 792"), 0)?;
        assert_eq!(height, MAX_EDGE);
        assert!(width < height);
        assert_eq!(pixels.len(), (width * height * 4) as usize);
        Ok(())
    }

    #[test]
    fn bounds_page_dimensions_before_rasterization() {
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(dimensions(invalid, 10.0).is_err());
            assert!(dimensions(10.0, invalid).is_err());
        }
        assert_eq!(dimensions(60_000.0, 30_000.0).unwrap(), (2048, 1024));
        assert_eq!(dimensions(1.0, f32::MAX).unwrap(), (1, 2048));
    }
}
