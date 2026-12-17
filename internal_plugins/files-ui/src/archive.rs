//! A read-only archive pane. Member names are virtual paths only. No path
//! from an archive is used as an extraction destination.
use itinavis::label;
use itinavis_files::{Entry, FileSource, Kind, Location, Publication};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy)]
pub(crate) enum Format {
    Zip,
    Office,
    Tar,
    TarGz,
}

pub(crate) fn format(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        return Some(Format::TarGz);
    }
    match name.rsplit_once('.')?.1 {
        "tar" => Some(Format::Tar),
        "zip" | "jar" | "epub" | "apk" | "cbz" | "war" => Some(Format::Zip),
        "odt" | "ods" | "odp" | "docx" | "xlsx" | "pptx" | "docm" | "xlsm" | "pptm" => {
            Some(Format::Office)
        }
        _ => None,
    }
}

#[cfg(target_os = "linux")]
mod appimage;

pub fn app_image(path: &Path) -> bool {
    cfg!(target_os = "linux")
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("appimage"))
}

pub fn supported(path: &Path) -> bool {
    matches!(
        format(path),
        Some(Format::Tar | Format::TarGz | Format::Zip)
    ) && !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("epub"))
}

pub fn name(location: &Location) -> Option<&str> {
    location.source.archive_file()?.path.file_name()?.to_str()
}

pub fn tag(location: &Location) -> Option<&'static str> {
    let path = Path::new(name(location)?);
    if app_image(path) {
        return Some("AppImage");
    }
    match format(path)? {
        Format::Zip => Some("ZIP"),
        Format::Tar => Some("TAR"),
        Format::TarGz => Some("TGZ"),
        Format::Office => None,
    }
}

const MAX_ENTRIES: usize = 100_000;
const MAX_MEMBER: u64 = 1024 * 1024 * 1024;
const MAX_TAR: u64 = 4 * MAX_MEMBER;

fn limit() -> io::Error {
    io::Error::other(label("search.scope.archive_limit"))
}

#[derive(Default)]
struct Index {
    dirs: HashMap<PathBuf, Vec<Entry>>,
    members: HashMap<PathBuf, (usize, u64)>,
}

impl Index {
    fn insert(&mut self, name: &str, index: usize, size: Option<u64>) -> io::Result<()> {
        if index >= MAX_ENTRIES || name.len() > 4096 {
            return Err(limit());
        }
        if name.starts_with('/') || name.contains(['\\', ':']) || name.chars().any(char::is_control)
        {
            return Ok(());
        }
        let parts = name
            .split('/')
            .filter(|p| !matches!(*p, "" | "."))
            .collect::<Vec<_>>();
        if parts.is_empty() || parts.contains(&"..") {
            return Ok(());
        }
        if parts.len() > 128 {
            return Err(limit());
        }
        let mut dir = PathBuf::from("/");
        for (i, part) in parts.iter().enumerate() {
            let path = dir.join(part);
            let file = (i + 1 == parts.len()).then_some(size).flatten();
            if self.members.contains_key(&path) || (file.is_some() && self.dirs.contains_key(&path))
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if !self.dirs.contains_key(&path) {
                if self.dirs.len() + self.members.len() > MAX_ENTRIES {
                    return Err(limit());
                }
                let kind = if let Some(size) = file {
                    self.members.insert(path.clone(), (index, size));
                    Kind::File
                } else {
                    self.dirs.insert(path.clone(), Vec::new());
                    Kind::Folder
                };
                self.dirs
                    .get_mut(&dir)
                    .unwrap()
                    .push(Entry::posix(path.clone(), kind, file));
            }
            dir = path;
        }
        Ok(())
    }
}

enum Contents {
    #[cfg(target_os = "linux")]
    AppImage(Box<backhand::FilesystemReader<'static>>),
    Zip(zip::ZipArchive<File>),
    Tar(File, bool),
}

fn tar_stream(file: &mut File, gzip: bool) -> io::Result<tar::Archive<impl Read + '_>> {
    file.rewind()?;
    let stream: Box<dyn Read + '_> = if gzip {
        Box::new(flate2::read::MultiGzDecoder::new(file))
    } else {
        Box::new(file)
    };
    Ok(tar::Archive::new(stream.take(MAX_TAR)))
}

struct Mount {
    origin: Location,
    index: Index,
    contents: Mutex<Contents>,
    _temporary: Option<tempfile::TempDir>,
}

pub fn open(path: &Path, temporary: Option<tempfile::TempDir>) -> io::Result<Location> {
    open_from(
        Location {
            source: Arc::new(itinavis_files::LocalFiles),
            path: path.to_owned(),
        },
        path,
        temporary,
    )
}

pub fn open_from(
    origin: Location,
    path: &Path,
    temporary: Option<tempfile::TempDir>,
) -> io::Result<Location> {
    let mut index = Index::default();
    index.dirs.insert("/".into(), Vec::new());
    let mut file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let contents = match format(path) {
        Some(Format::Zip) => {
            let mut zip = zip::ZipArchive::new(file)?;
            if zip.len() > MAX_ENTRIES {
                return Err(limit());
            }
            for i in 0..zip.len() {
                let member = zip.by_index_raw(i)?;
                if !member.is_symlink() {
                    index.insert(member.name(), i, member.is_file().then(|| member.size()))?;
                }
            }
            Contents::Zip(zip)
        }
        Some(f @ (Format::Tar | Format::TarGz)) => {
            let gzip = matches!(f, Format::TarGz);
            let mut tar = tar_stream(&mut file, gzip)?;
            for (i, member) in tar.entries()?.enumerate() {
                let member = member?;
                let kind = member.header().entry_type();
                if member.raw_file_position().saturating_add(member.size()) >= MAX_TAR
                    || i >= MAX_ENTRIES
                {
                    return Err(limit());
                }
                if kind.is_file() || kind.is_dir() {
                    let bytes = member.path_bytes();
                    if let Ok(name) = std::str::from_utf8(&bytes) {
                        index.insert(name, i, kind.is_file().then(|| member.size()))?;
                    }
                }
            }
            drop(tar);
            Contents::Tar(file, gzip)
        }
        #[cfg(target_os = "linux")]
        _ if app_image(path) => appimage::mount(file, &mut index)?,
        _ => return Err(io::ErrorKind::Unsupported.into()),
    };
    Ok(Location {
        source: Arc::new(Mount {
            origin,
            index,
            contents: Mutex::new(contents),
            _temporary: temporary,
        }),
        path: "/".into(),
    })
}

fn read_member(reader: impl Read, size: u64) -> io::Result<Box<dyn Read + Send>> {
    if size > MAX_MEMBER {
        return Err(limit());
    }
    let mut input = reader.take(size + 1);
    // Keep large reads off the heap and release the archive lock before
    // handing a reader to the viewer, transfer queue or external launcher.
    if size > 4 * 1024 * 1024 {
        let mut file = tempfile::tempfile()?;
        if io::copy(&mut input, &mut file)? != size {
            return Err(io::ErrorKind::InvalidData.into());
        }
        file.rewind()?;
        Ok(Box::new(file))
    } else {
        let mut bytes = Vec::new();
        if input.read_to_end(&mut bytes)? as u64 != size {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Box::new(io::Cursor::new(bytes)))
    }
}

impl FileSource for Mount {
    fn archive_file(&self) -> Option<&Location> {
        Some(&self.origin)
    }

    fn publication(&self) -> Publication {
        Publication::ReadOnly
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn display_path(&self, path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }
    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        self.index
            .dirs
            .get(dir)
            .cloned()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
    fn is_link(&self, _: &Path) -> io::Result<bool> {
        Ok(false)
    }
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        let &(index, size) = self
            .index
            .members
            .get(path)
            .ok_or(io::ErrorKind::NotFound)?;
        let mut data = self
            .contents
            .lock()
            .map_err(|_| io::ErrorKind::InvalidData)?;
        match &mut *data {
            #[cfg(target_os = "linux")]
            Contents::AppImage(fs) => appimage::open_member(fs, index, size),
            Contents::Zip(zip) => read_member(zip.by_index(index)?, size),
            Contents::Tar(file, gzip) => {
                let mut tar = tar_stream(file, *gzip)?;
                let member = tar.entries()?.nth(index).ok_or(io::ErrorKind::NotFound)??;
                read_member(member, size)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    fn assert_listing(path: &Path) {
        let root = open(path, None).unwrap();
        assert_eq!(root.source.publication(), Publication::ReadOnly);
        let rows = root.source.list(&root.path).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, Path::new("/sub"));
        let mut contents = String::new();
        root.source
            .open(Path::new("/sub/item.txt"))
            .unwrap()
            .read_to_string(&mut contents)
            .unwrap();
        assert_eq!(contents, "data");
        assert!(root.source.open(Path::new("/outside")).is_err());
    }

    #[test]
    fn zip_skips_unsafe_members_and_builds_implicit_folders() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.ZIP");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for name in [
            "sub/item.txt",
            "../outside",
            "/absolute",
            "C:/win",
            "bad\\path",
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"data").unwrap();
        }
        drop(zip.finish().unwrap());
        assert_listing(&path);
        assert!(!dir.path().join("sub").exists());
    }

    #[test]
    fn tar_and_tgz_read_only_the_requested_member() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(4);
        header.set_mode(0o644);
        header.set_cksum();
        writer
            .append_data(&mut header, "sub/item.txt", &b"data"[..])
            .unwrap();
        let tar = writer.into_inner().unwrap();
        let mut gzip = flate2::write::GzEncoder::new(vec![], Default::default());
        gzip.write_all(&tar).unwrap();
        for (name, data) in [("a.tar", tar), ("b.tgz", gzip.finish().unwrap())] {
            let path = dir.path().join(name);
            fs::write(&path, data).unwrap();
            assert_listing(&path);
        }
    }
}
