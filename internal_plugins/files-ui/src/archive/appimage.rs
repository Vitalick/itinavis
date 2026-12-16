//! Type 2 AppImages contain a SquashFS after the runtime's ELF section table.
//! Inspect the data directly, including on systems without FUSE.
use super::{Contents, File, Index, MAX_ENTRIES, Read, Seek, io, limit, read_member};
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

pub(super) fn mount(mut file: File, index: &mut Index) -> io::Result<Contents> {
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
    Ok(Contents::AppImage(Box::new(fs)))
}

pub(super) fn open_member(
    fs: &FilesystemReader<'_>,
    index: usize,
    size: u64,
) -> io::Result<Box<dyn Read + Send>> {
    let node = fs.files().nth(index).ok_or_else(invalid)?;
    let InnerNode::File(file) = &node.inner else {
        return Err(invalid());
    };
    let reader = fs.file(file).reader_checked().map_err(|_| invalid())?;
    read_member(reader, size)
}

#[test]
fn browse_data_without_executing_a_runtime() {
    use std::{io::Cursor, path::Path};
    let mut data = vec![0; 128];
    data[..11].copy_from_slice(b"\x7fELF\x02\x01\x01\x00AI\x02");
    data[40] = 64;
    data[58] = 64;
    data[60] = 1;
    let mut squash = backhand::FilesystemWriter::default();
    squash
        .push_file(&b"test"[..], "AppRun", Default::default())
        .unwrap();
    let mut image = Cursor::new(Vec::new());
    squash.write(&mut image).unwrap();
    data.extend(image.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("example.AppImage");
    std::fs::write(&path, data).unwrap();
    let mount = super::open(&path, None).unwrap();
    let file = mount.source.open(Path::new("/AppRun")).unwrap();
    assert_eq!(std::io::read_to_string(file).unwrap(), "test");
}
