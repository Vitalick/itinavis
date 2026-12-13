//! Worker-side preview loading. The plugin and automatic remote reads retain
//! the small prefix budget. Full remote media reads require an explicit click.
use super::{Content, Viewer, ViewerPlugin};
use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use itinavis::label;
use itinavis_files::Location;
use itinavis_viewer::{PREVIEW_LIMIT, raster};
use std::io::{self, ErrorKind, Read};
use std::sync::Arc;

const MEDIA_LIMIT: usize = 64 * 1024 * 1024;
const SNIFF: usize = PREVIEW_LIMIT + 1;

pub(super) struct Document {
    pub data: Arc<Vec<u8>>,
    pub index: u32,
    pub count: u32,
}

pub(super) struct Picture {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    pub document: Option<Document>,
}

impl Picture {
    fn new(mut pixels: RgbaImage, document: Option<Document>) -> Self {
        let (width, height) = pixels.dimensions();
        // GPUI expects BGRA, including on the Windows D3D renderer.
        for pixel in pixels.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Self {
            image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
            width,
            height,
            document,
        }
    }
}

fn display(result: io::Result<Picture>) -> Content {
    match result {
        Ok(picture) => Content::Picture(picture),
        Err(error) => {
            let key = match error.kind() {
                ErrorKind::FileTooLarge => "preview_media_limit",
                ErrorKind::PermissionDenied => "preview_media_protected",
                ErrorKind::Unsupported => "preview_media_unsupported",
                _ => "preview_media_invalid",
            };
            Content::Error(label(key).into())
        }
    }
}

pub(super) fn page(data: Arc<Vec<u8>>, index: u32) -> Content {
    #[cfg(windows)]
    {
        display(
            itinavis_viewer::pdf::render(&data, index)
                .map(|(pixels, count)| Picture::new(pixels, Some(Document { data, index, count }))),
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (data, index);
        display(Err(ErrorKind::Unsupported.into()))
    }
}

fn extend(
    input: &mut dyn Read,
    bytes: &mut Vec<u8>,
    limit: usize,
    active: &impl Fn() -> bool,
) -> io::Result<()> {
    let mut buffer = [0; 32 * 1024];
    while bytes.len() < limit {
        if !active() {
            return Err(ErrorKind::Interrupted.into());
        }
        let count = buffer.len().min(limit - bytes.len());
        match input.read(&mut buffer[..count]) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&buffer[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadMode {
    Initial,
    Media,
    Text,
}

pub(super) fn load(
    file: Location,
    viewer: &Viewer,
    plugin: Option<ViewerPlugin>,
    mode: ReadMode,
    active: impl Fn() -> bool,
) -> io::Result<Content> {
    let remote = file.source.is_remote();
    let budget = if mode == ReadMode::Text {
        itinavis_viewer::document::MAX_BYTES + 1
    } else if plugin.is_some() || (remote && mode == ReadMode::Initial) {
        SNIFF
    } else {
        MEDIA_LIMIT + 1
    };
    let mut input = file.source.preview(&file.path, budget as u64)?;
    let mut bytes = Vec::new();
    extend(&mut input, &mut bytes, SNIFF, &active)?;
    let fallback = plugin.is_some();
    if let Some(plugin) = plugin {
        match plugin.document_while(bytes.as_slice(), &active) {
            Ok((preview, model)) => {
                let mut result = Content::text(preview, false);
                if let Content::Ready { document, .. } = &mut result {
                    *document = model.map(Ok);
                }
                return Ok(result);
            }
            Err(_) if !active() => return Err(ErrorKind::Interrupted.into()),
            Err(_) => {}
        }
    }

    let pdf = bytes.starts_with(b"%PDF-");
    // The BMP detector checks only "BM". Every supported BMP has zero
    // bytes in its header (even a 64 MiB length or pixel offset has one).
    // Do not mistake ordinary text like "BMP notes" for a remote image.
    let bitmap_text = bytes.starts_with(b"BM") && !bytes.contains(&0);
    if !fallback && !bitmap_text && (pdf || raster::supports(&bytes)) {
        if pdf && !cfg!(windows) {
            return Ok(display(Err(ErrorKind::Unsupported.into())));
        }
        if bytes.len() == SNIFF {
            if mode == ReadMode::Text || (remote && mode == ReadMode::Initial) {
                return Ok(Content::Request(file));
            }
            extend(&mut input, &mut bytes, MEDIA_LIMIT + 1, &active)?;
        }
        if bytes.len() > MEDIA_LIMIT {
            return Ok(display(Err(ErrorKind::FileTooLarge.into())));
        }
        if !active() {
            return Err(ErrorKind::Interrupted.into());
        }
        return Ok(if pdf {
            page(Arc::new(bytes), 0)
        } else {
            display(raster::decode(&bytes).map(|pixels| Picture::new(pixels, None)))
        });
    }
    let mut preview = viewer.read(&file.path, bytes.as_slice())?;
    if preview.format == itinavis_viewer::Format::Text {
        if mode == ReadMode::Text && preview.truncated {
            let limit = itinavis_viewer::document::MAX_BYTES;
            extend(&mut input, &mut bytes, limit + 1, &active)?;
            preview.truncated = bytes.len() > limit;
            bytes.truncate(limit);
        } else {
            bytes.truncate(PREVIEW_LIMIT);
        }
        // Keep the exact line endings available for source selection and copying.
        let Some(src) = itinavis_viewer::text_fragment(&bytes, preview.truncated) else {
            return Ok(Content::Error(label("doc_encoding").into()));
        };
        preview.body = src.to_owned();
    }
    Ok(Content::text(preview, fallback))
}

#[cfg(test)]
mod tests {
    use super::*;
    use itinavis_files::{Entry, FileSource};
    use std::{io::Cursor, path::Path, sync::Mutex};

    struct Source {
        bytes: Vec<u8>,
        requests: Mutex<Vec<u64>>,
        remote: bool,
    }

    impl FileSource for Source {
        fn is_remote(&self) -> bool {
            self.remote
        }
        fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
            unreachable!()
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
            unreachable!()
        }
        fn preview(&self, _: &Path, limit: u64) -> io::Result<Box<dyn Read + Send>> {
            self.requests.lock().unwrap().push(limit);
            Ok(Box::new(Cursor::new(self.bytes.clone()).take(limit)))
        }
    }

    fn sample(remote: bool) -> (Arc<Source>, Location) {
        let color = image::Rgba([31, 127, 255, 255]);
        let pixels = RgbaImage::from_pixel(100, 100, color);
        let mut bytes = Cursor::new(Vec::new());
        pixels
            .write_to(&mut bytes, image::ImageFormat::Bmp)
            .unwrap();
        assert!(bytes.get_ref().len() > SNIFF);
        let source = Arc::new(Source {
            bytes: bytes.into_inner(),
            requests: Mutex::default(),
            remote,
        });
        let file = Location {
            path: "image.bin".into(),
            source: source.clone(),
        };
        (source, file)
    }

    #[test]
    fn large_remote_picture_waits_for_confirmation_then_converts_to_bgra() {
        let viewer = Viewer::default();
        let (source, file) = sample(true);
        let Content::Request(file) = load(file, &viewer, None, ReadMode::Initial, || true).unwrap()
        else {
            panic!("expected confirmation")
        };
        assert_eq!(*source.requests.lock().unwrap(), [SNIFF as u64]);
        let Content::Picture(picture) =
            load(file, &viewer, None, ReadMode::Media, || true).unwrap()
        else {
            panic!("expected picture")
        };
        assert_eq!((picture.width, picture.height), (100, 100));
        assert_eq!(
            &picture.image.as_bytes(0).unwrap()[..4],
            &[255, 127, 31, 255]
        );
        assert_eq!(
            *source.requests.lock().unwrap(),
            [SNIFF as u64, MEDIA_LIMIT as u64 + 1]
        );
    }

    #[test]
    fn large_local_image_keeps_the_same_stream() {
        let (source, file) = sample(false);
        assert!(matches!(
            load(file, &Viewer::default(), None, ReadMode::Initial, || true),
            Ok(Content::Picture(_))
        ));
        assert_eq!(source.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn plain_text_starting_with_bm_never_requests_a_download() {
        let file = Location {
            path: "notes.txt".into(),
            source: Arc::new(Source {
                bytes: b"BMP format notes\n".repeat(2000),
                requests: Mutex::default(),
                remote: true,
            }),
        };
        assert!(matches!(
            load(file, &Viewer::default(), None, ReadMode::Initial, || true),
            Ok(Content::Ready {
                format: itinavis_viewer::Format::Text,
                truncated: true,
                ..
            })
        ));
    }

    #[test]
    fn text_expansion_has_its_own_remote_range_budget() {
        let limit = itinavis_viewer::document::MAX_BYTES;
        let source = Arc::new(Source {
            bytes: vec![b'a'; limit + 4096],
            requests: Mutex::default(),
            remote: true,
        });
        let file = Location {
            path: "notes.md".into(),
            source: source.clone(),
        };
        let content = load(file, &Viewer::default(), None, ReadMode::Text, || true).unwrap();
        assert!(matches!(content,Content::Ready{body,truncated:true,..} if body.len()==limit));
        assert_eq!(*source.requests.lock().unwrap(), [(limit + 1) as u64]);
    }

    #[test]
    fn stale_request_and_read_bound_are_respected() {
        let mut reader = Cursor::new(vec![0u8; 100_000]);
        let mut data = Vec::new();
        extend(&mut reader, &mut data, SNIFF, &|| true).unwrap();
        assert_eq!(reader.position(), SNIFF as u64);
        assert_eq!(
            extend(&mut reader, &mut data, MEDIA_LIMIT, &|| false)
                .unwrap_err()
                .kind(),
            ErrorKind::Interrupted
        );
        assert_eq!(reader.position(), SNIFF as u64);
    }
}
