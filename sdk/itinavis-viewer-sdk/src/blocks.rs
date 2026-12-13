//! Optional structured response. No paths, resources, actions or executable markup.
use super::{LIMIT, OUTPUT_LIMIT, VERSION, request, validate};
use std::io::{self, Write};

pub const BLOCKS_VERSION: &str = "itinavis-viewer-v2";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockKind {
    Heading,
    Paragraph,
    Code,
    Quote,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    /// One-based inclusive source line range within the supplied prefix.
    pub start: usize,
    pub end: usize,
    /// One line of inert text. Use consecutive blocks for multiple lines.
    pub text: String,
}

impl BlockKind {
    fn token(self) -> &'static str {
        match self {
            Self::Heading => "h",
            Self::Paragraph => "p",
            Self::Code => "code",
            Self::Quote => "quote",
        }
    }
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// Read a bounded prefix and return blocks with corresponding source lines.
/// The handler must return a non-empty label and up to 1024 blocks.
pub fn run_blocks(
    handler: impl FnOnce(&[u8], bool) -> io::Result<(String, Vec<Block>)>,
) -> io::Result<()> {
    let mut args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let Some(version) = args.first_mut() else {
        return Err(invalid());
    };
    if version != BLOCKS_VERSION {
        return Err(invalid());
    }
    *version = VERSION.into();
    let (prefix, truncated) = request(&args)?;
    let (title, rows) = handler(&prefix, truncated)?;
    validate(&title, "")?;
    let mut output = format!("{BLOCKS_VERSION}\n{title}\n").into_bytes();
    for row in rows {
        if row.text.contains(['\n', '\r']) || row.text.len() > OUTPUT_LIMIT {
            return Err(invalid());
        }
        writeln!(
            output,
            "{}\t{}\t{}\t{}",
            row.kind.token(),
            row.start,
            row.end,
            row.text
        )?;
        if output.len() > OUTPUT_LIMIT {
            return Err(invalid());
        }
    }
    decode_blocks(&output, &prefix)?;
    io::stdout().lock().write_all(&output)
}

/// Validate version, source ranges, supported styles and the total size before rendering.
pub fn decode_blocks(bytes: &[u8], prefix: &[u8]) -> io::Result<(String, Vec<Block>)> {
    if bytes.len() > OUTPUT_LIMIT || prefix.len() > LIMIT {
        return Err(invalid());
    }
    let mut lines = std::str::from_utf8(bytes).map_err(|_| invalid())?.lines();
    if lines.next() != Some(BLOCKS_VERSION) {
        return Err(invalid());
    }
    let name = lines.next().ok_or_else(invalid)?;
    validate(name, "")?;
    let count = prefix.iter().filter(|&&b| b == b'\n').count() + 1;
    let mut rows = Vec::new();
    for line in lines {
        let mut fields = line.splitn(4, '\t');
        let kind = match fields.next() {
            Some("h") => BlockKind::Heading,
            Some("p") => BlockKind::Paragraph,
            Some("code") => BlockKind::Code,
            Some("quote") => BlockKind::Quote,
            _ => return Err(invalid()),
        };
        let start = fields
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(invalid)?;
        let end = fields
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(invalid)?;
        let text = fields.next().ok_or_else(invalid)?;
        if start == 0 || end < start || end > count || rows.len() >= 1024 || text.contains('\r') {
            return Err(invalid());
        }
        validate(name, text)?;
        rows.push(Block {
            kind,
            start,
            end,
            text: text.into(),
        });
    }
    if rows.is_empty() {
        return Err(invalid());
    }
    Ok((name.into(), rows))
}

#[test]
fn blocks_require_a_known_style_and_a_range_inside_the_prefix() {
    let data = format!("{BLOCKS_VERSION}\nText\nh\t1\t1\tTitle\np\t2\t3\tContent\n");
    let (name, blocks) = decode_blocks(data.as_bytes(), b"x\ny\nz").unwrap();
    assert_eq!(name, "Text");
    assert_eq!(blocks[1].end, 3);
    assert!(decode_blocks(data.as_bytes(), b"x").is_err());
    for line in [
        "script\t1\t1\tbad",
        "p\t0\t1\tbad",
        "h\t2\t1\tbad",
        "p\t1\t1\t\0",
    ] {
        assert!(
            decode_blocks(
                format!("{BLOCKS_VERSION}\nNotes\n{line}").as_bytes(),
                b"a\nb"
            )
            .is_err()
        );
    }
}
