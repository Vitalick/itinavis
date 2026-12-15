//! Small, editable documents. Every read and commit belongs on a worker.
use crate::{EntryMetadata, Kind, Location, Publication};
use std::io::{self, ErrorKind, Read};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_LINES: usize = 50_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Encoding {
    #[default]
    Utf8,
    Bom,
    Le,
    Be,
}

#[derive(Default)]
struct Text {
    body: String,
    encoding: Encoding,
    endings: Vec<&'static str>,
}

impl Text {
    fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let (encoding, text) = match bytes {
            [0xff, 0xfe, rest @ ..] | [0xfe, 0xff, rest @ ..] => {
                let (chunks, rem) = rest.as_chunks::<2>();
                if !rem.is_empty() {
                    return Err(ErrorKind::InvalidData.into());
                }
                let le = bytes[0] == 0xff;
                let units: Vec<_> = chunks
                    .iter()
                    .copied()
                    .map(if le {
                        u16::from_le_bytes
                    } else {
                        u16::from_be_bytes
                    })
                    .collect();
                (
                    if le { Encoding::Le } else { Encoding::Be },
                    String::from_utf16(&units).map_err(|_| ErrorKind::InvalidData)?,
                )
            }
            _ => {
                let (enc, data) = bytes
                    .strip_prefix(&[0xef, 0xbb, 0xbf])
                    .map_or((Encoding::Utf8, bytes), |b| (Encoding::Bom, b));
                (
                    enc,
                    std::str::from_utf8(data)
                        .map_err(|_| ErrorKind::InvalidData)?
                        .to_owned(),
                )
            }
        };
        let mut body = String::with_capacity(text.len());
        let mut endings = vec![];
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            let eol = match c {
                '\0' => return Err(ErrorKind::InvalidData.into()),
                '\r' if chars.next_if_eq(&'\n').is_some() => "\r\n",
                '\r' => "\r",
                '\n' => "\n",
                _ => {
                    body.push(c);
                    continue;
                }
            };
            endings.push(eol);
            if endings.len() >= MAX_LINES {
                return Err(ErrorKind::FileTooLarge.into());
            }
            body.push('\n');
        }
        Ok(Self {
            body,
            encoding,
            endings,
        })
    }

    fn encode(&self, body: &str) -> io::Result<Vec<u8>> {
        if body.contains('\0') || body.len() > MAX_BYTES {
            return Err(ErrorKind::InvalidInput.into());
        }
        let normalized = body.replace("\r\n", "\n").replace('\r', "\n");
        let mut restored = String::with_capacity(body.len());
        for (i, line) in normalized.split_inclusive('\n').enumerate() {
            if let Some(line) = line.strip_suffix('\n') {
                restored.push_str(line);
                restored.push_str(
                    self.endings
                        .get(i)
                        .or_else(|| self.endings.last())
                        .unwrap_or(&"\n"),
                );
            } else {
                restored.push_str(line);
            }
        }
        let bytes = match self.encoding {
            Encoding::Utf8 => restored.into_bytes(),
            Encoding::Bom => [b"\xef\xbb\xbf".as_slice(), restored.as_bytes()].concat(),
            Encoding::Le => std::iter::once(0xfeff)
                .chain(restored.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect(),
            Encoding::Be => std::iter::once(0xfeff)
                .chain(restored.encode_utf16())
                .flat_map(u16::to_be_bytes)
                .collect(),
        };
        Self::decode(&bytes)?;
        Ok(bytes)
    }
}

/// A snapshot of one regular file, or an untitled draft in a folder.
pub struct Document {
    pub folder: Location,
    file: Option<Location>,
    id: Option<u128>,
    metadata: EntryMetadata,
    original: Vec<u8>,
    text: Text,
}

fn changed() -> io::Error {
    io::Error::new(ErrorKind::AlreadyExists, "File changed on storage")
}

impl Document {
    pub fn draft(folder: Location) -> Self {
        Self {
            folder,
            file: None,
            id: None,
            metadata: EntryMetadata::default(),
            original: vec![],
            text: Text::default(),
        }
    }

    pub fn file(&self) -> Option<&Location> {
        self.file.as_ref()
    }
    pub fn body(&self) -> &str {
        &self.text.body
    }
    pub fn format(&self) -> String {
        let encoding = match self.text.encoding {
            Encoding::Utf8 => "UTF-8",
            Encoding::Bom => "UTF-8 BOM",
            Encoding::Le => "UTF-16 LE",
            Encoding::Be => "UTF-16 BE",
        };
        let eol = match self.text.endings.first().copied() {
            Some(first) if self.text.endings.iter().any(|e| *e != first) => "CR/LF",
            Some("\r") => "CR",
            Some("\r\n") => "CRLF",
            _ => "LF",
        };
        format!("{encoding} · {eol}")
    }

    pub fn open(file: Location) -> io::Result<Self> {
        Self::open_bounded(file, None)
    }

    /// Opening a preview for editing must read the entire snapshot, including
    /// bytes past a previously displayed prefix, before it can ever be saved.
    pub fn open_bounded(file: Location, budget: Option<u64>) -> io::Result<Self> {
        let folder = file.at(file
            .path
            .parent()
            .ok_or(ErrorKind::InvalidInput)?
            .to_owned());
        let source = &file.source;
        let path = &file.path;
        let info = source.transfer_info(path)?.ok_or(ErrorKind::NotFound)?;
        if info.kind != Kind::File {
            return Err(ErrorKind::InvalidInput.into());
        }
        if info.size.is_some_and(|n| n > MAX_BYTES as u64) {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let limit = budget.unwrap_or(MAX_BYTES as u64).min(MAX_BYTES as u64);
        if info.size.is_some_and(|n| n > limit) {
            return Err(ErrorKind::QuotaExceeded.into());
        }
        let id = source.transfer_id(path)?;
        let mut original = Vec::new();
        source
            .open_checked(path, id)?
            .take(limit + 1)
            .read_to_end(&mut original)?;
        if limit < MAX_BYTES as u64 && original.len() as u64 > limit {
            return Err(ErrorKind::QuotaExceeded.into());
        }
        let text = Text::decode(&original)?;
        if info.size.is_some_and(|n| n != original.len() as u64)
            || source.transfer_id(path)? != id
            || source.transfer_info(path)?.is_none_or(|now| {
                now.kind != Kind::File || now.metadata != info.metadata || now.size != info.size
            })
        {
            return Err(changed());
        }
        Ok(Self {
            folder,
            file: Some(file),
            id,
            metadata: info.metadata,
            original,
            text,
        })
    }

    fn check(&self, file: &Location) -> io::Result<()> {
        let current = Self::open(file.clone())?;
        if self.original != current.original
            || self.id != current.id
            || self.metadata != current.metadata
        {
            return Err(changed());
        }
        Ok(())
    }

    /// Save a new sibling under a caller-supplied name, or replace this exact snapshot.
    /// No implicit overwrite if the selected destination already exists.
    pub fn save(&self, body: &str, name: Option<&str>) -> io::Result<Self> {
        let source = &self.folder.source;
        let mode = source.publication();
        if mode == Publication::ReadOnly {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let bytes = self.text.encode(body)?;
        let mut input = bytes.as_slice();
        let file = if let Some(name) = name {
            let path = source.child(&self.folder.path, name.as_ref())?;
            source.write_new(&path, &mut input)?;
            self.folder.at(path)
        } else {
            let file = self.file.as_ref().ok_or(ErrorKind::InvalidInput)?;
            self.check(file)?;
            if self.original == bytes {
                return Self::open(file.clone());
            }
            if mode == Publication::Conditional {
                let id = self.id.ok_or(ErrorKind::Unsupported)?;
                source.publish(&file.path, Some(id), &mut input)?;
            } else {
                let stage = file
                    .path
                    .with_file_name(format!(".itinavis-{:032x}.edit", rand::random::<u128>()));
                source.write_new(&stage, &mut input)?;
                let staged = Self::open(file.at(stage.clone()))?;
                if staged.original != bytes {
                    return Err(changed());
                }
                let result = (|| {
                    source.set_file_info(&stage, &self.metadata, false, true)?;
                    self.check(file)?;
                    source.replace_file(&stage, &file.path)
                })();
                if let Err(error) = result {
                    if Self::open(file.at(stage.clone()))
                        .is_ok_and(|s| s.id == staged.id && s.original == bytes)
                    {
                        let _ = source.remove_checked(&stage, Kind::File, staged.id);
                    }
                    return Err(error);
                }
            }
            file.clone()
        };
        let saved = Self::open(file)?;
        if saved.original != bytes {
            return Err(changed());
        }
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::Arc};
    #[test]
    fn exact_roundtrip_including_bom_mixed_endings_and_surrogate_pairs() {
        for encoding in [Encoding::Utf8, Encoding::Bom, Encoding::Le, Encoding::Be] {
            let t = Text {
                encoding,
                endings: vec!["\r\n", "\r", "\n"],
                ..Default::default()
            };
            let original = t.encode("Ё\n🍕\nfile\n").unwrap();
            let loaded = Text::decode(&original).unwrap();
            assert_eq!(loaded.encoding, encoding);
            assert_eq!(loaded.endings, t.endings);
            assert_eq!(loaded.encode(&loaded.body).unwrap(), original);
        }
        for bytes in [
            &b"bad\0"[..],
            &[0xff, 0xfe, 0],
            &[0xff],
            &[0xfe, 0xff, 0xd8, 0],
        ] {
            assert!(Text::decode(bytes).is_err());
        }
    }

    #[test]
    fn a_bounded_read_never_yields_an_editable_prefix() {
        let temp = tempfile::tempdir().unwrap();
        let file = Location {
            source: Arc::new(crate::LocalFiles),
            path: temp.path().join("input.js"),
        };
        let body = format!("{}// last line", " ".repeat(16384));
        fs::write(&file.path, &body).unwrap();
        assert!(matches!(
            Document::open_bounded(file.clone(), Some(16384)),
            Err(error) if error.kind() == ErrorKind::QuotaExceeded
        ));
        let full = Document::open_bounded(file, Some(body.len() as u64)).unwrap();
        assert_eq!(full.body(), body);
    }

    #[test]
    fn save_preserves_competing_edits_and_rejects_escape() {
        let temp = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(crate::LocalFiles),
            path: temp.path().into(),
        };
        let doc = Document::draft(folder).save("abc", Some("f")).unwrap();
        assert!(doc.save("x", Some("../escape")).is_err());
        let path = temp.path().join("f");
        fs::write(&path, "def").unwrap();
        assert!(doc.save("new", None).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"def");
        assert!(doc.save("new", Some("f")).is_err());
        let copy = doc.save("new", Some("other")).unwrap();
        let saved = copy.save("text", None).unwrap();
        assert_eq!(saved.body(), "text");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);
    }
}
