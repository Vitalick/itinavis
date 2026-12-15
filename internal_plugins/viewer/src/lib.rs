//! Bounded previews for local files and streams supplied by other sources.
pub mod document;
#[cfg(windows)]
pub mod pdf;
mod plugins;
pub mod raster;
#[cfg(windows)]
mod wlx;

pub use plugins::{ViewerPlugin, ensure_plugin_config, plugin_config_path, run_plugin_host};

use std::{
    fmt::Write as _,
    io::{self, Read},
    path::Path,
};

pub use itinavis_viewer_sdk::{LIMIT as PREVIEW_LIMIT, Syntax, Token, TokenKind, language};

fn read_prefix(input: impl Read) -> io::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    input
        .take(PREVIEW_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    let truncated = bytes.len() > PREVIEW_LIMIT;
    bytes.truncate(PREVIEW_LIMIT);
    Ok((bytes, truncated))
}

pub struct Preview {
    pub body: String,
    pub format: Format,
    pub truncated: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Format {
    Text,
    /// Validated metadata for the original text, rendered by the source editor.
    Syntax(Syntax),
    Hex,
    Custom(String),
}

/// Handlers are tried in registration order. Return None to use the next handler.
pub trait PreviewHandler: Send + Sync {
    fn preview(&self, name: &Path, prefix: &[u8], truncated: bool) -> Option<(String, String)>;
}

#[derive(Default)]
pub struct Viewer {
    handlers: Vec<Box<dyn PreviewHandler>>,
}

impl Viewer {
    pub fn register(&mut self, handler: impl PreviewHandler + 'static) {
        self.handlers.push(Box::new(handler));
    }

    pub fn read(&self, name: &Path, input: impl Read) -> io::Result<Preview> {
        let (bytes, truncated) = read_prefix(input)?;
        for handler in &self.handlers {
            if let Some((label, body)) = handler.preview(name, &bytes, truncated) {
                return Ok(Preview {
                    body,
                    format: Format::Custom(label),
                    truncated,
                });
            }
        }
        let (format, body) = fallback(&bytes, truncated);
        Ok(Preview {
            body,
            format,
            truncated,
        })
    }
}

pub fn text_fragment(bytes: &[u8], truncated: bool) -> Option<&str> {
    let s = match str::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) if truncated && e.error_len().is_none() => {
            str::from_utf8(&bytes[..e.valid_up_to()]).ok()?
        }
        _ => return None,
    };
    s.chars()
        .all(|c| !c.is_control() || matches!(c, '\r' | '\n' | '\t'))
        .then_some(s.trim_start_matches('\u{feff}'))
}
fn fallback(bytes: &[u8], truncated: bool) -> (Format, String) {
    if let Some(s) = text_fragment(bytes, truncated) {
        return (
            Format::Text,
            s.trim_start_matches('\u{feff}').replace("\r\n", "\n"),
        );
    }
    let mut body = String::new();
    for (i, row) in bytes.chunks(16).enumerate() {
        let _ = write!(body, "{:08X}  ", i * 16);
        for b in row {
            let _ = write!(body, "{b:02X} ");
        }
        for _ in row.len()..16 {
            body.push_str("   ");
        }
        body.push(' ');
        body.extend(row.iter().map(|b| {
            if b.is_ascii_graphic() {
                *b as char
            } else {
                '.'
            }
        }));
        body.push('\n');
    }
    (Format::Hex, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_reads_at_most_one_extra_byte_to_detect_truncation() {
        for size in [0, PREVIEW_LIMIT, PREVIEW_LIMIT + 100] {
            let mut input = io::Cursor::new(vec![b'x'; size]);
            let (prefix, truncated) = read_prefix(&mut input).unwrap();
            assert_eq!(prefix.len(), size.min(PREVIEW_LIMIT));
            assert_eq!(truncated, size > PREVIEW_LIMIT);
            assert_eq!(input.position(), size.min(PREVIEW_LIMIT + 1) as u64);
        }
    }

    #[test]
    fn text_and_binary_fallback() {
        let v = Viewer::default();
        let name = Path::new("unknown");
        assert_eq!(v.read(name, "файл".as_bytes()).unwrap().body, "файл");
        assert_eq!(v.read(name, &[][..]).unwrap().format, Format::Text);
        assert!(
            v.read(name, &b"A\0"[..])
                .unwrap()
                .body
                .starts_with("00000000  41 00")
        );
    }

    #[test]
    fn partial_utf8_at_limit_stays_text() {
        let data = "x".repeat(PREVIEW_LIMIT - 1) + "ж";
        let p = Viewer::default()
            .read(Path::new("data"), data.as_bytes())
            .unwrap();
        assert!(p.truncated);
        assert_eq!(p.body.len(), PREVIEW_LIMIT - 1);
        assert_eq!(p.format, Format::Text);
    }

    #[test]
    fn handler_receives_name_and_prefix() {
        struct Example;
        impl PreviewHandler for Example {
            fn preview(&self, name: &Path, prefix: &[u8], _: bool) -> Option<(String, String)> {
                (name.extension()? == "demo").then(|| ("Demo".into(), prefix.len().to_string()))
            }
        }
        let mut v = Viewer::default();
        v.register(Example);
        let p = v.read(Path::new("remote.demo"), &b"abc"[..]).unwrap();
        assert_eq!(p.format, Format::Custom("Demo".into()));
        assert_eq!(p.body, "3");
    }
}
