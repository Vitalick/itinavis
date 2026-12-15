//! Process protocol for Itinavis preview plugins.
//!
//! Use [`run`] as the entry point of a standalone plugin and [`decode`] in the
//! host. A request carries a temporary copy of a file prefix. The host owns
//! that copy and removes it when the process exits.

mod blocks;
mod languages;
mod syntax;
pub use blocks::{BLOCKS_VERSION, Block, BlockKind, decode_blocks, run_blocks};
pub use languages::language;
pub use syntax::{
    SYNTAX_VERSION, Syntax, TOKEN_LIMIT, Token, TokenKind, decode_syntax, run_syntax,
};

use std::{
    env,
    ffi::OsString,
    fs::File,
    io::{self, ErrorKind, Read, Write},
    path::Path,
};

/// First argument of a plugin invocation and first line of the response.
pub const VERSION: &str = "itinavis-viewer-v1";

/// Maximum number of bytes of the source file available to a plugin.
pub const LIMIT: usize = 16 * 1024;

/// Maximum size of stdout in bytes, including both header lines.
pub const OUTPUT_LIMIT: usize = 64 * 1024;

/// Read a preview request, call the handler once and write the response to stdout.
///
/// The three arguments are [`VERSION`], an absolute path to a local temporary
/// file and either `complete` or `truncated`. The SDK rejects symbolic links
/// and files larger than [`LIMIT`]. The handler receives at most [`LIMIT`]
/// bytes and a flag indicating that the source continues beyond those bytes.
/// A truncated prefix can end in the middle of a character.
///
/// Return a single-line format name and a text body. Use stderr for diagnostics.
/// The SDK writes the version and format on separate lines, then the body.
///
/// # Errors
///
/// Returns an error for an invalid request, a failed read, a handler error,
/// a response rejected by [`decode`] or a failed write.
///
/// # Examples
///
/// ```no_run
/// fn main() -> std::io::Result<()> {
///     itinavis_viewer_sdk::run(|prefix, truncated| {
///         let suffix = if truncated { " (partial)" } else { "" };
///         Ok(("Byte count".into(), format!("{}{suffix}", prefix.len())))
///     })
/// }
/// ```
pub fn run(handler: impl FnOnce(&[u8], bool) -> io::Result<(String, String)>) -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (prefix, truncated) = request(&args)?;
    let (label, body) = handler(&prefix, truncated)?;
    respond(&label, &body, io::stdout().lock())
}

fn request(args: &[OsString]) -> io::Result<(Vec<u8>, bool)> {
    request_for(args, VERSION)
}

fn request_for(args: &[OsString], protocol: &str) -> io::Result<(Vec<u8>, bool)> {
    let invalid = || io::Error::new(ErrorKind::InvalidInput, "invalid preview request");
    let [version, path, status] = args else {
        return Err(invalid());
    };
    let path = Path::new(path);
    if version != protocol || !path.is_absolute() {
        return Err(invalid());
    }
    let truncated = match status.to_str() {
        Some("complete") => false,
        Some("truncated") => true,
        _ => return Err(invalid()),
    };
    #[cfg(windows)]
    if !matches!(
        path.components().next(),
        Some(std::path::Component::Prefix(p))
            if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))
    ) {
        return Err(invalid());
    }
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.len() > LIMIT as u64 {
        return Err(invalid());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)?
        .take(LIMIT as u64)
        .read_to_end(&mut bytes)?;
    Ok((bytes, truncated))
}

fn validate(label: &str, body: &str) -> io::Result<()> {
    if label.trim().is_empty() || label.chars().any(char::is_control) {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "invalid preview format name",
        ));
    }
    if body
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "invalid preview text",
        ));
    }
    Ok(())
}

fn respond(label: &str, body: &str, mut output: impl Write) -> io::Result<()> {
    if VERSION.len() + 2 + label.len() + body.len() > OUTPUT_LIMIT {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "preview response too large",
        ));
    }
    validate(label, body)?;
    write!(output, "{VERSION}\n{label}\n{body}")?;
    output.flush()
}

/// Decode a plugin's stdout into the format name and the full preview body.
///
/// Both headers must end with LF or CRLF. The body may be empty and its line
/// endings are preserved. When capturing stdout, read at most [`OUTPUT_LIMIT`]
/// plus one byte to detect an oversized response.
///
/// # Errors
///
/// Returns [`ErrorKind::InvalidData`] for oversized or malformed UTF-8 output,
/// missing headers, a different version, a blank format name or control
/// characters. Tabs and line endings are allowed in the body.
///
/// # Examples
///
/// ```
/// use itinavis_viewer_sdk::{VERSION, decode};
///
/// let bytes = format!("{VERSION}\nNotes\nFirst line\nSecond line");
/// let (name, body) = decode(bytes.as_bytes())?;
/// assert_eq!(name, "Notes");
/// assert_eq!(body, "First line\nSecond line");
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn decode(output: &[u8]) -> io::Result<(String, String)> {
    let invalid = || io::Error::new(ErrorKind::InvalidData, "invalid preview response");
    if output.len() > OUTPUT_LIMIT {
        return Err(invalid());
    }
    let text = str::from_utf8(output).map_err(|_| invalid())?;
    let mut fields = text.splitn(3, '\n');
    let version = fields.next().ok_or_else(invalid)?;
    let label = fields.next().ok_or_else(invalid)?;
    let body = fields.next().ok_or_else(invalid)?;
    if version.strip_suffix('\r').unwrap_or(version) != VERSION {
        return Err(invalid());
    }
    let label = label.strip_suffix('\r').unwrap_or(label);
    validate(label, body)?;
    Ok((label.to_owned(), body.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_all_arguments_before_opening_the_file() {
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("missing-preview");
        let args = [VERSION.into(), missing.into_os_string(), "complete".into()];
        assert_eq!(request(&args).unwrap_err().kind(), ErrorKind::NotFound);
        for invalid in [
            args[..2].to_vec(),
            [args.to_vec(), vec!["extra".into()]].concat(),
            vec!["v2".into(), args[1].clone(), "complete".into()],
            vec![VERSION.into(), args[1].clone(), "unknown".into()],
            vec![VERSION.into(), "relative".into(), "complete".into()],
            vec![
                VERSION.into(),
                env!("CARGO_MANIFEST_DIR").into(),
                "complete".into(),
            ],
        ] {
            assert_eq!(
                request(&invalid).unwrap_err().kind(),
                ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    fn request_preserves_the_bytes_and_the_host_flag() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        for (status, expected) in [("complete", false), ("truncated", true)] {
            let (bytes, flag) =
                request(&[VERSION.into(), path.clone().into(), status.into()]).unwrap();
            assert_eq!(bytes, include_bytes!("../Cargo.toml"));
            assert_eq!(flag, expected);
        }
    }

    #[test]
    fn a_full_prefix_is_valid_but_an_oversized_file_is_rejected() {
        let path = env::temp_dir().join(format!("itinavis-sdk-{}", std::process::id()));
        let file = File::create_new(&path).unwrap();
        let args = [VERSION.into(), path.clone().into(), "truncated".into()];
        file.set_len(LIMIT as u64).unwrap();
        let full = request(&args);
        file.set_len(LIMIT as u64 + 1).unwrap();
        let oversized = request(&args);
        drop(file);
        std::fs::remove_file(path).unwrap();
        assert_eq!(full.unwrap().0.len(), LIMIT);
        assert_eq!(oversized.unwrap_err().kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn the_response_budget_includes_both_headers_and_counts_utf8_bytes() {
        let label = "Текст";
        let mut body = "x".repeat(OUTPUT_LIMIT - VERSION.len() - label.len() - 2);
        let mut output = Vec::new();
        respond(label, &body, &mut output).unwrap();
        assert_eq!(output.len(), OUTPUT_LIMIT);
        let (actual, text) = decode(&output).unwrap();
        assert_eq!(actual, label);
        assert_eq!(text, body);
        output.push(b'x');
        assert!(decode(&output).is_err());
        output.clear();
        body.push('x');
        assert!(respond(label, &body, &mut output).is_err());
        assert!(output.is_empty());
    }

    #[test]
    fn crlf_headers_preserve_the_body() {
        let response = format!("{VERSION}\r\nText\r\n\tline\r\n");
        assert_eq!(
            decode(response.as_bytes()).unwrap(),
            ("Text".into(), "\tline\r\n".into())
        );
        assert!(
            decode(format!("{VERSION}\nText\n").as_bytes())
                .unwrap()
                .1
                .is_empty()
        );
    }

    #[test]
    fn rejects_invalid_headers_and_non_text() {
        assert!(decode(b"v2\nText\nbody").is_err());
        assert!(decode(VERSION.as_bytes()).is_err());
        for tail in [
            "Text",
            "\nbody",
            "  \nbody",
            "A\rB\nbody",
            "Text\n\0",
            "Text\n\x1b",
        ] {
            assert!(decode(format!("{VERSION}\n{tail}").as_bytes()).is_err());
        }
        let mut binary = format!("{VERSION}\nText\n").into_bytes();
        binary.push(0xff);
        assert!(decode(&binary).is_err());
        let mut output = Vec::new();
        assert!(respond("line\nbreak", "", &mut output).is_err());
        assert!(respond("Text", "\0", &mut output).is_err());
        assert!(output.is_empty());
    }
}
