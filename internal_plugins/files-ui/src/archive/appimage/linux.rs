//! Type 2 AppImages contain a SquashFS after the runtime's ELF section table.
//! Inspect the data directly, including on systems without FUSE.
use super::super::{MAX_ENTRIES, Seek, limit, read_member};
use super::{AppImage, File, Index, Read, io};
use backhand::{FilesystemReader, InnerNode};
use std::io::{BufReader, SeekFrom};

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn offset(file: &mut File) -> io::Result<u64> {
    let mut elf = [0; 64];
    file.read_exact(&mut elf)?;
    if &elf[..4] != b"\x7fELF" || &elf[8..11] != b"AI\x02" || elf[5] != 1 {
        return Err(invalid());
    }
    let short = |i| u64::from(u16::from_le_bytes([elf[i], elf[i + 1]]));
    let (table, size, count) = match elf[4] {
        1 => (
            u64::from(u32::from_le_bytes(elf[32..36].try_into().unwrap())),
            short(46),
            short(48),
        ),
        2 => (
            u64::from_le_bytes(elf[40..48].try_into().unwrap()),
            short(58),
            short(60),
        ),
        _ => return Err(invalid()),
    };
    let start = table.checked_add(size * count).ok_or_else(invalid)?;
    if count == 0 || size == 0 || start >= file.metadata()?.len() {
        return Err(invalid());
    }
    file.seek(SeekFrom::Start(start))?;
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    if &header[..4] != b"hsqs" {
        return Err(invalid());
    }
    if u32::from_le_bytes(header[4..].try_into().unwrap()) as usize > MAX_ENTRIES {
        return Err(limit());
    }
    file.rewind()?;
    Ok(start)
}

pub(in crate::archive) struct Image(Box<FilesystemReader<'static>>);

impl AppImage for Image {
    const SUPPORTED: bool = true;

    fn mount(mut file: File, index: &mut Index) -> io::Result<Self> {
        let start = offset(&mut file)?;
        let fs = FilesystemReader::from_reader_with_offset(BufReader::new(file), start)
            .map_err(|_| invalid())?;
        for (i, node) in fs.files().enumerate() {
            let size = match &node.inner {
                InnerNode::File(file) => Some(file.file_len() as u64),
                InnerNode::Dir(_) => None,
                _ => continue,
            };
            if let Some(name) = node.fullpath.to_str() {
                index.insert(name.trim_start_matches('/'), i, size)?;
            }
        }
        Ok(Self(Box::new(fs)))
    }

    fn open_member(&self, index: usize, size: u64) -> io::Result<Box<dyn Read + Send>> {
        let fs = &self.0;
        let node = fs.files().nth(index).ok_or_else(invalid)?;
        let InnerNode::File(file) = &node.inner else {
            return Err(invalid());
        };
        let reader = fs.file(file).reader_checked().map_err(|_| invalid())?;
        read_member(reader, size)
    }
}
