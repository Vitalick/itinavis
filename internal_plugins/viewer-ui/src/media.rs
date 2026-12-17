//! Worker-side preview loading. The sniff prefix, network consent threshold,
//! and individual decoder budgets are deliberately independent.
use super::{Content, Viewer, ViewerPlugin};
use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use itinavis::label;
use itinavis_files::Location;
use itinavis_viewer::{PREVIEW_LIMIT, raster};
use std::io::{self, ErrorKind, Read};
use std::sync::Arc;

const MEDIA_LIMIT: usize = raster::api::MAX_DOCUMENT;
const SNIFF: usize = PREVIEW_LIMIT + 1;
pub(super) const SOURCE_LIMIT: usize = 4 << 20;

#[derive(Clone, Copy)]
pub(super) struct Policy {
    pub size: Option<u64>,
    pub threshold: usize,
    pub approved: bool,
}

impl Policy {
    pub fn new(size: Option<u64>, mib: u16) -> Self {
        Self {
            size,
            threshold: usize::from(mib.clamp(1, 256)) << 20,
            approved: false,
        }
    }

    fn exceeds(self) -> bool {
        self.size.is_some_and(|size| size > self.threshold as u64)
    }
}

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
    pub transparent: bool,
    pub format: Option<image::ImageFormat>,
    pub xml: Option<gpui_kit::SharedString>,
}

pub(super) fn mismatched_extension(format: image::ImageFormat, name: &str) -> Option<&str> {
    let ext = std::path::Path::new(name).extension()?.to_str()?;
    (!ext.is_empty()
        && !format
            .extensions_str()
            .iter()
            .any(|known| known.eq_ignore_ascii_case(ext)))
    .then_some(ext)
}

#[test]
fn jpeg_signature_with_an_unrelated_suffix_is_flagged() {
    let fmt = image::guess_format(b"\xff\xd8\xff\xe0\0\x10JFIF").unwrap();
    assert_eq!(mismatched_extension(fmt, "mesh.stl"), Some("stl"));
    for name in ["file.JpG", "file.jpeg", "unnamed"] {
        assert_eq!(mismatched_extension(fmt, name), None);
    }
}

impl Picture {
    fn new(pixels: raster::Pixels, document: Option<Document>) -> io::Result<Self> {
        let raster::Pixels {
            width,
            height,
            rgba,
        } = pixels;
        let mut pixels = RgbaImage::from_raw(width, height, rgba).ok_or(ErrorKind::InvalidData)?;
        // GPUI expects BGRA, including on the Windows D3D renderer.
        let mut transparent = false;
        for pixel in pixels.pixels_mut() {
            transparent |= pixel.0[3] != 255;
            pixel.0.swap(0, 2);
        }
        Ok(Self {
            image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
            width,
            height,
            document,
            transparent,
            format: None,
            xml: None,
        })
    }
}

fn display(result: io::Result<Picture>) -> Content {
    match result {
        Ok(picture) => Content::Picture(picture),
        Err(error) => {
            let key = match error.kind() {
                ErrorKind::FileTooLarge => "viewer.media.limit",
                ErrorKind::PermissionDenied => "viewer.media.protected",
                ErrorKind::Unsupported => "viewer.media.unsupported",
                _ => "viewer.media.invalid",
            };
            Content::Error(label(key).into())
        }
    }
}

pub(super) fn page(data: Arc<Vec<u8>>, index: u32) -> Content {
    #[cfg(windows)]
    {
        display(
            itinavis_viewer::pdf::render(&data, index).and_then(|(pixels, count)| {
                Picture::new(pixels, Some(Document { data, index, count }))
            }),
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (data, index);
        display(Err(ErrorKind::Unsupported.into()))
    }
}

pub(super) fn svg(xml: gpui_kit::SharedString) -> Content {
    // One bounded, high-density render serves fit, HiDPI and 100%.
    // Never stretch the original icon's tiny raster to fill the pane.
    let result = raster::decode_svg(xml.as_bytes(), 2048).and_then(|(pixels, intrinsic)| {
        let mut picture = Picture::new(pixels, None)?;
        picture.width = intrinsic.width;
        picture.height = intrinsic.height;
        Ok(picture)
    });
    match result {
        Ok(mut picture) => {
            picture.xml = Some(xml);
            Content::Picture(picture)
        }
        Err(_) => super::xml_content(xml),
    }
}

pub(super) fn extend(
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
    Text,
}

pub(super) struct Pending {
    pub file: Location,
    pub plugin: Option<ViewerPlugin>,
    pub mode: ReadMode,
    pub previous: Option<super::text::Previous>,
}

pub(super) fn load(
    file: Location,
    viewer: &Viewer,
    plugin: Option<ViewerPlugin>,
    mode: ReadMode,
    policy: Policy,
    active: impl Fn() -> bool,
) -> io::Result<Content> {
    let remote = file.source.is_remote();
    let consent = remote && !policy.approved;
    let prompt = |file, plugin| {
        Content::Request(Pending {
            file,
            plugin,
            mode,
            previous: None,
        })
    };
    if consent && policy.exceeds() {
        return Ok(prompt(file, plugin));
    }
    let text_limit = super::text::source_limit(&file.path);
    let authorized = if consent {
        policy.threshold
    } else {
        MEDIA_LIMIT
    };
    let budget = if mode == ReadMode::Text {
        text_limit.min(authorized) + 1
    } else if plugin.is_some() {
        SNIFF
    } else {
        authorized + 1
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

    #[cfg(windows)]
    let pdf = !fallback && itinavis_viewer::pdf::supports(&bytes);
    #[cfg(not(windows))]
    let pdf = false;
    if mode == ReadMode::Initial && !fallback && (pdf || raster::supports(&bytes)) {
        if bytes.len() == SNIFF {
            let svg = raster::svg(&bytes);
            extend(
                &mut input,
                &mut bytes,
                if svg {
                    budget.min(SOURCE_LIMIT + 1)
                } else {
                    budget
                },
                &active,
            )?;
            if svg && bytes.len() > SOURCE_LIMIT && authorized > SOURCE_LIMIT {
                return Ok(display(Err(ErrorKind::FileTooLarge.into())));
            }
        }
        if consent && bytes.len() > policy.threshold {
            return Ok(prompt(file, None));
        }
        if bytes.len() > MEDIA_LIMIT {
            return Ok(display(Err(ErrorKind::FileTooLarge.into())));
        }
        if !active() {
            return Err(ErrorKind::Interrupted.into());
        }
        if pdf {
            return Ok(page(Arc::new(bytes), 0));
        }
        if raster::svg(&bytes) {
            if bytes.len() > SOURCE_LIMIT {
                return Ok(display(Err(ErrorKind::FileTooLarge.into())));
            }
            return Ok(match String::from_utf8(bytes) {
                Ok(xml) => svg(xml.into()),
                Err(_) => display(Err(ErrorKind::InvalidData.into())),
            });
        }
        return Ok(display(raster::decode(&bytes).and_then(|pixels| {
            let mut picture = Picture::new(pixels, None)?;
            picture.format = image::guess_format(&bytes).ok();
            Ok(picture)
        })));
    }
    let mut preview = viewer.read(&file.path, bytes.as_slice())?;
    if preview.format == itinavis_viewer::Format::Text {
        let automatic = remote
            && !fallback
            && (policy.approved || policy.size.is_some_and(|size| size <= text_limit as u64));
        if (mode == ReadMode::Text || automatic) && preview.truncated {
            let limit = text_limit.min(authorized);
            extend(&mut input, &mut bytes, limit + 1, &active)?;
            if consent && bytes.len() > policy.threshold {
                return Ok(prompt(file, None));
            }
            preview.truncated = bytes.len() > limit;
            bytes.truncate(limit);
        } else {
            bytes.truncate(PREVIEW_LIMIT);
        }
        // Keep the exact line endings available for source selection and copying.
        let Some(src) = itinavis_viewer::text_fragment(&bytes, preview.truncated) else {
            return Ok(Content::Error(label("viewer.document.encoding").into()));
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
        // A 100x100, 24-bit BMP fixture needs no encoder in the host.
        let mut bytes = vec![0; 54];
        bytes[..2].copy_from_slice(b"BM");
        bytes[2..6].copy_from_slice(&30_054u32.to_le_bytes());
        bytes[10] = 54;
        bytes[14] = 40;
        bytes[18] = 100;
        bytes[22] = 100;
        bytes[26] = 1;
        bytes[28] = 24;
        bytes.extend([255, 127, 31].repeat(10_000));
        assert!(bytes.len() > SNIFF);
        let source = Arc::new(Source {
            bytes,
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
    fn transparent_svg_keeps_xml_in_the_same_download() {
        let xml = r#"<svg xmlns="http://www.w3.org/2000/svg" width="5" height="5"><circle cx="2" cy="2" r="1"/></svg>"#;
        let bytes = xml.as_bytes().to_vec();
        let source = Arc::new(Source {
            bytes,
            requests: Mutex::default(),
            remote: true,
        });
        let file = Location {
            path: "picture.svg".into(),
            source: source.clone(),
        };
        let view = load(
            file,
            &Viewer::default(),
            None,
            ReadMode::Initial,
            Policy::new(Some(xml.len() as u64), 64),
            || true,
        )
        .unwrap();
        let Content::Picture(picture) = view else {
            panic!("SVG did not render")
        };
        assert!(picture.transparent);
        assert_eq!((picture.width, picture.height), (5, 5));
        assert_eq!(picture.image.as_bytes(0).unwrap().len(), 2048 * 2048 * 4);
        assert_eq!(picture.xml.as_deref(), Some(xml));
        assert_eq!(source.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn remote_small_source_expands_in_the_first_request() {
        let data = "let answer=42;\n".repeat(2150);
        let source = Arc::new(Source {
            bytes: data.as_bytes().to_owned(),
            remote: true,
            requests: Mutex::default(),
        });
        let file = Location {
            path: "code.js".into(),
            source: source.clone(),
        };
        let result = load(
            file,
            &Viewer::default(),
            None,
            ReadMode::Initial,
            Policy::new(Some(data.len() as u64), 64),
            || true,
        )
        .unwrap();
        assert!(matches!(result,Content::Ready{body,truncated:false,..} if body.as_str()==data));
        assert_eq!(source.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn disabled_viewers_leave_remote_files_in_the_prefix_viewer() {
        const DISABLED: &str = "image,pdf";
        // The plugin registry is initialized once per process. Isolate this
        // test from other tests without mutating their environment.
        if std::env::var("ITINAVIS_DISABLE_PLUGINS").as_deref() != Ok(DISABLED) {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "media::tests::disabled_viewers_leave_remote_files_in_the_prefix_viewer",
                ])
                .env("ITINAVIS_DISABLE_PLUGINS", DISABLED)
                .status()
                .unwrap();
            assert!(result.success());
            return;
        }
        for prefix in [b"BM".as_slice(), b"%PDF-1.4\n"] {
            let mut bytes = vec![0; SNIFF + 100];
            bytes[..prefix.len()].copy_from_slice(prefix);
            let source = Arc::new(Source {
                bytes,
                requests: Mutex::default(),
                remote: true,
            });
            let file = Location {
                path: "binary".into(),
                source: source.clone(),
            };
            assert!(matches!(
                load(
                    file,
                    &Viewer::default(),
                    None,
                    ReadMode::Initial,
                    Policy::new(None, 64),
                    || true
                ),
                Ok(Content::Ready {
                    format: itinavis_viewer::Format::Hex,
                    truncated: true,
                    ..
                })
            ));
            assert_eq!(*source.requests.lock().unwrap(), [(64 << 20) + 1]);
        }
    }

    #[test]
    fn remote_31_kib_loads_automatically_and_converts_to_bgra() {
        let (source, file) = sample(true);
        let policy = Policy::new(Some(31 * 1024), 64);
        let Content::Picture(picture) = load(
            file,
            &Viewer::default(),
            None,
            ReadMode::Initial,
            policy,
            || true,
        )
        .unwrap() else {
            panic!("expected picture")
        };
        assert_eq!((picture.width, picture.height), (100, 100));
        assert_eq!(
            &picture.image.as_bytes(0).unwrap()[..4],
            &[255, 127, 31, 255]
        );
        assert_eq!(*source.requests.lock().unwrap(), [(64 << 20) + 1]);
    }

    #[test]
    fn explicit_sdk_preview_prompts_before_reading_and_keeps_the_plugin() {
        let (source, mut file) = sample(true);
        file.path = "example.flow".into();
        let config = "flow=itinavis-viewer-v3|plugins/missing-flow-test";
        let plugin = ViewerPlugin::resolve(&file.path, config).unwrap().unwrap();
        let result = load(
            file,
            &Viewer::default(),
            Some(plugin),
            ReadMode::Initial,
            Policy::new(Some((1 << 20) + 1), 1),
            || true,
        )
        .unwrap();
        let Content::Request(request) = result else {
            panic!("missing confirmation")
        };
        assert!(
            request
                .plugin
                .as_ref()
                .is_some_and(ViewerPlugin::is_preview)
        );
        assert!(source.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn extending_text_svg_does_not_switch_to_media_or_ask_about_a_small_file() {
        let data = format!(
            "<svg width='10' height='10'>{}</svg>",
            " ".repeat(31 * 1024)
        );
        for remote in [false, true] {
            let file = Location {
                path: "source.svg".into(),
                source: Arc::new(Source {
                    bytes: data.as_bytes().to_owned(),
                    requests: Mutex::default(),
                    remote,
                }),
            };
            let result = load(
                file,
                &Viewer::default(),
                None,
                ReadMode::Text,
                Policy::new(Some(data.len() as u64), 1),
                || true,
            )
            .unwrap();
            assert!(
                matches!(result,Content::Ready{body,truncated:false,..} if body.as_str()==data)
            );
        }
    }

    #[test]
    fn exact_threshold_is_inclusive_and_decline_never_downloads() {
        for mib in [1, 64, 128] {
            let (source, file) = sample(true);
            let limit = u64::from(mib) << 20;
            let policy = Policy::new(Some(limit + 1), mib);
            assert!(!Policy::new(Some(limit), mib).exceeds());
            let Content::Request(request) = load(
                file,
                &Viewer::default(),
                None,
                ReadMode::Initial,
                policy,
                || true,
            )
            .unwrap() else {
                panic!("confirmation missing")
            };
            assert!(source.requests.lock().unwrap().is_empty());
            assert!(matches!(
                load(
                    request.file,
                    &Viewer::default(),
                    request.plugin,
                    request.mode,
                    Policy {
                        approved: true,
                        ..policy
                    },
                    || true
                ),
                Ok(Content::Picture(_))
            ));
        }
    }

    #[test]
    fn unknown_and_stale_sizes_stop_at_the_network_threshold() {
        for advertised in [None, Some(123)] {
            let (mut source, mut file) = sample(true);
            drop(file.source);
            Arc::get_mut(&mut source).unwrap().bytes.resize(2 << 20, 0);
            file.source = source.clone();
            assert!(matches!(
                load(
                    file,
                    &Viewer::default(),
                    None,
                    ReadMode::Initial,
                    Policy::new(advertised, 1),
                    || true
                ),
                Ok(Content::Request(_))
            ));
            assert_eq!(*source.requests.lock().unwrap(), [(1 << 20) + 1]);
        }
    }

    #[test]
    fn large_local_image_keeps_the_same_stream() {
        let (source, file) = sample(false);
        assert!(matches!(
            load(
                file,
                &Viewer::default(),
                None,
                ReadMode::Initial,
                Policy::new(None, 64),
                || true
            ),
            Ok(Content::Picture(_))
        ));
        assert_eq!(source.requests.lock().unwrap().len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn remote_pdf_waits_for_confirmation_without_decoding() {
        let source = Arc::new(Source {
            bytes: b"%PDF-1.4\n".repeat(SNIFF),
            requests: Mutex::default(),
            remote: true,
        });
        let file = Location {
            path: "document.bin".into(),
            source: source.clone(),
        };
        assert!(matches!(
            load(
                file,
                &Viewer::default(),
                None,
                ReadMode::Initial,
                Policy::new(Some(65 << 20), 64),
                || true
            ),
            Ok(Content::Request(_))
        ));
        assert!(source.requests.lock().unwrap().is_empty());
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
            load(
                file,
                &Viewer::default(),
                None,
                ReadMode::Initial,
                Policy::new(None, 64),
                || true
            ),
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
        let content = load(
            file,
            &Viewer::default(),
            None,
            ReadMode::Text,
            Policy::new(None, 64),
            || true,
        )
        .unwrap();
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
