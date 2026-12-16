//! Search archive streams through the pane's file source without extracting
//! members. All nested containers share the outer archive's resource limits.
use super::*;
use std::cell::Cell;
use std::io::Cursor;
use std::path::Component;
use std::time::{Duration, UNIX_EPOCH};

const MAX_COMPRESSED: u64 = 64 * 1024 * 1024;
const MAX_EXPANDED: u64 = 256 * 1024 * 1024;
const MAX_MEMBERS: usize = 50_000;
const MAX_NESTING: usize = 2;

#[derive(Clone, Copy)]
enum Format {
    Zip,
    Office,
    Tar,
    TarGz,
}

fn format(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        return Some(Format::TarGz);
    }
    match name.rsplit_once('.')?.1 {
        "tar" => Some(Format::Tar),
        "zip" | "jar" | "epub" => Some(Format::Zip),
        "odt" | "ods" | "odp" | "docx" | "xlsx" | "pptx" | "docm" | "xlsm" | "pptm" => {
            Some(Format::Office)
        }
        _ => None,
    }
}

pub(super) fn supported(path: &Path) -> bool {
    format(path).is_some()
}

pub(super) fn document(path: &Path) -> bool {
    matches!(format(path), Some(Format::Office))
        || path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("epub"))
}

pub(super) fn search(
    root: &Location,
    archive: &Entry,
    q: &Query,
    options: PaneOptions,
    scan: &Scan,
    batch: &mut Batch,
    remaining: usize,
) -> usize {
    let Some(kind) = format(&archive.path) else {
        return 0;
    };
    if scan.is_cancelled() || remaining == 0 || archive.kind != Kind::File {
        return 0;
    }
    let before = batch.hits.len();
    let relative = archive
        .path
        .strip_prefix(&root.path)
        .unwrap_or(&archive.path);
    // Office stores document text in XML parts. A "*.docx" content search
    // should match these parts as well as an explicit "*.xml" search.
    let document = document(&archive.path) && q.text.is_some() && q.accepts_at(archive, relative);
    let layer = Layer {
        inside: PathBuf::new(),
        relative: relative.to_owned(),
        document,
        depth: 0,
    };
    let budget = Cell::new(MAX_EXPANDED);
    let mut visit = Visit {
        archive: &archive.path,
        q,
        options,
        scan,
        batch,
        remaining,
        budget: &budget,
        members: MAX_MEMBERS,
    };
    if let Err(e) = visit.read(root, archive.size, kind, &layer)
        && !scan.is_cancelled()
    {
        visit.problem(e);
    }
    visit.batch.hits.len() - before
}

// Bound reads even when metadata is missing or incorrect. TAR skips may
// decompress long stretches without calling the content matcher.
struct Bounded<'a, R> {
    inner: R,
    scan: &'a Scan,
    left: u64,
    budget: Option<&'a Cell<u64>>,
}

impl<R: Read> Read for Bounded<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.scan.is_cancelled() {
            return Err(io::Error::other("cancelled"));
        }
        let left = self.budget.map_or(self.left, |b| self.left.min(b.get()));
        let max = buf
            .len()
            .min(BLOCK)
            .min(left.min(BLOCK as u64) as usize + 1);
        let n = self.inner.read(&mut buf[..max])?;
        self.left = self.left.checked_sub(n as u64).ok_or_else(limit)?;
        if let Some(budget) = self.budget {
            let Some(remainder) = budget.get().checked_sub(n as u64) else {
                budget.set(0);
                return Err(limit());
            };
            budget.set(remainder);
        }
        Ok(n)
    }
}

fn limit() -> io::Error {
    io::Error::other(label("search_archive_limit"))
}

struct Layer {
    inside: PathBuf,
    relative: PathBuf,
    document: bool,
    depth: usize,
}

struct Visit<'a> {
    archive: &'a Path,
    q: &'a Query,
    options: PaneOptions,
    scan: &'a Scan,
    batch: &'a mut Batch,
    remaining: usize,
    budget: &'a Cell<u64>,
    members: usize,
}

impl Visit<'_> {
    fn problem(&mut self, e: impl std::fmt::Display) {
        self.batch.skipped += 1;
        self.batch
            .problem
            .get_or_insert_with(|| format!("{} · {e}", self.archive.display()));
    }

    fn read(
        &mut self,
        root: &Location,
        size: Option<u64>,
        kind: Format,
        layer: &Layer,
    ) -> io::Result<()> {
        if !matches!(kind, Format::Tar) && size.is_some_and(|n| n > MAX_COMPRESSED) {
            return Err(limit());
        }
        let mut input = root.source.open(self.archive)?;
        self.unpack(&mut input, size, kind, layer)
    }

    fn unpack(
        &mut self,
        input: &mut dyn Read,
        size: Option<u64>,
        kind: Format,
        layer: &Layer,
    ) -> io::Result<()> {
        let cap = match kind {
            Format::Tar => MAX_EXPANDED,
            _ => MAX_COMPRESSED,
        };
        if size.is_some_and(|n| n > cap) {
            return Err(limit());
        }
        // Charge bytes once per decompression. Raw TAR members already pass
        // through a metered stream, except when the TAR is the outer file.
        let mut input = Bounded {
            inner: input,
            scan: self.scan,
            left: cap,
            budget: (layer.depth == 0 && matches!(kind, Format::Tar)).then_some(self.budget),
        };
        match kind {
            Format::Zip | Format::Office => self.zip(&mut input, layer),
            Format::Tar => self.tar(&mut input, layer),
            Format::TarGz => self.tar(
                &mut Bounded {
                    inner: flate2::read::MultiGzDecoder::new(input),
                    scan: self.scan,
                    left: MAX_EXPANDED,
                    budget: Some(self.budget),
                },
                layer,
            ),
        }
    }

    fn zip(&mut self, input: &mut dyn Read, layer: &Layer) -> io::Result<()> {
        // The central directory requires seeking, including on remote sources.
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes)?;
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
        if zip.len() > self.members {
            self.members = 0;
            return Err(limit());
        }
        self.members -= zip.len();
        for index in 0..zip.len() {
            if self.scan.is_cancelled() || self.remaining == 0 {
                break;
            }
            let file = match zip.by_index(index) {
                Ok(file) => file,
                Err(e) => {
                    self.problem(e);
                    continue;
                }
            };
            if file.is_symlink() {
                continue;
            }
            let Some(name) = file.enclosed_name() else {
                self.batch.skipped += 1;
                continue;
            };
            let kind = if file.is_dir() {
                Kind::Folder
            } else {
                Kind::File
            };
            let mut item = Entry::posix(name, kind, file.is_file().then(|| file.size()));
            item.metadata.permissions = file.unix_mode();
            item.metadata.modified = file.last_modified().and_then(|d| {
                let date = chrono::NaiveDate::from_ymd_opt(
                    d.year().into(),
                    d.month().into(),
                    d.day().into(),
                )?;
                let time =
                    date.and_hms_opt(d.hour().into(), d.minute().into(), d.second().into())?;
                Some(time.and_local_timezone(chrono::Local).earliest()?.into())
            });
            let mut input = Bounded {
                left: file.size(),
                inner: file,
                scan: self.scan,
                budget: Some(self.budget),
            };
            self.member(item, &mut input, layer)?;
        }
        Ok(())
    }

    fn tar(&mut self, input: &mut dyn Read, layer: &Layer) -> io::Result<()> {
        let mut tar = tar::Archive::new(input);
        for file in tar.entries()? {
            if self.scan.is_cancelled() || self.remaining == 0 {
                break;
            }
            self.members = self.members.checked_sub(1).ok_or_else(limit)?;
            let mut file = file?;
            let ty = file.header().entry_type();
            let kind = if ty.is_file() {
                Kind::File
            } else if ty.is_dir() {
                Kind::Folder
            } else {
                continue;
            };
            let mut item = Entry::posix(
                file.path()?.into_owned(),
                kind,
                ty.is_file().then(|| file.size()),
            );
            item.metadata.permissions = file.header().mode().ok();
            item.metadata.modified = file
                .header()
                .mtime()
                .ok()
                .and_then(|secs| UNIX_EPOCH.checked_add(Duration::from_secs(secs)));
            self.member(item, &mut file, layer)?;
        }
        Ok(())
    }

    fn member(&mut self, item: Entry, input: &mut dyn Read, layer: &Layer) -> io::Result<()> {
        if item.path.as_os_str().len() > 4096
            || item.path.file_name().is_none()
            || item
                .path
                .components()
                .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        {
            self.batch.skipped += 1;
            return Ok(());
        }
        let relative = layer.relative.join(&item.path);
        let depth = relative.components().count().saturating_sub(2);
        let part = layer.document
            && item.path.extension().is_some_and(|s| {
                ["xml", "html", "xhtml", "htm"]
                    .iter()
                    .any(|ext| s.eq_ignore_ascii_case(ext))
            });
        if (!part && depth > self.q.depth) || !self.q.visible(&item, self.options) {
            return Ok(());
        }
        for parent in item
            .path
            .ancestors()
            .skip(1)
            .filter(|p| p.file_name().is_some())
        {
            let folder = Entry::posix(parent.to_path_buf(), Kind::Folder, None);
            if !self.q.visible(&folder, self.options)
                || !self.q.descend(&layer.relative.join(parent))
            {
                return Ok(());
            }
        }
        self.batch.visited += 1;
        let matched = part || self.q.accepts_at(&item, &relative);
        let inside = layer.inside.join(&item.path);
        if item.kind == Kind::File
            && let Some(kind) = format(&item.path)
        {
            if matched && self.q.text.is_none() {
                self.publish(&inside);
            }
            if self.remaining == 0 || depth >= self.q.depth || !self.q.descend(&relative) {
                return Ok(());
            }
            if layer.depth >= MAX_NESTING {
                self.batch.skipped += 1;
                return Ok(());
            }
            let nested = Layer {
                inside,
                relative,
                depth: layer.depth + 1,
                document: matched && self.q.text.is_some() && document(&item.path),
            };
            if let Err(e) = self.unpack(input, item.size, kind, &nested)
                && !self.scan.is_cancelled()
            {
                if self.members == 0 || self.budget.get() == 0 {
                    return Err(e);
                }
                self.problem(format!("{} · {e}", nested.inside.display()));
            }
            return Ok(());
        }
        if !matched {
            return Ok(());
        }
        if let Some(text) = &self.q.text {
            let Some(size) = item.size else { return Ok(()) };
            let reader = Bounded {
                inner: input,
                scan: self.scan,
                left: size,
                budget: None,
            };
            if !contains(reader, text, self.scan)? || self.scan.is_cancelled() {
                return Ok(());
            }
        }
        self.publish(&inside);
        Ok(())
    }

    fn publish(&mut self, inside: &Path) {
        let hit = self.archive.join(inside);
        self.batch
            .archive_targets
            .insert(hit.clone(), self.archive.to_owned());
        self.batch.hits.push(hit);
        self.remaining -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Batch, Bounded, Entry, Kind, Location, PaneOptions, Query, Scan, search, supported,
    };
    use itinavis_files::LocalFiles;
    use std::{
        fs,
        io::{Cursor, Read, Write},
        path::Path,
        sync::Arc,
    };

    fn find(path: &Path, q: &Query, remaining: usize) -> Batch {
        let root = Location {
            source: Arc::new(LocalFiles),
            path: path.parent().unwrap().into(),
        };
        let file = Entry::posix(
            path.into(),
            Kind::File,
            Some(fs::metadata(path).unwrap().len()),
        );
        let mut batch = Batch::default();
        let hits = search(
            &root,
            &file,
            q,
            PaneOptions::default(),
            &Scan::default(),
            &mut batch,
            remaining,
        );
        assert_eq!(hits, batch.hits.len());
        assert!(
            batch
                .hits
                .iter()
                .all(|hit| batch.archive_targets[hit] == path)
        );
        batch
    }

    #[test]
    fn search_archives_zip_paths_limits_and_office_text() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("отчёт.DOCX");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for name in [
            "word/document.xml",
            "word/notes.xml",
            "../invalid.xml",
            ".hidden.xml",
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all("<t>Москва</t>".as_bytes()).unwrap();
        }
        drop(zip.finish().unwrap());
        let office = Query::new(["*.docx", "МОСКВА", "", ""], false, false).unwrap();
        let batch = find(&archive, &office, 10);
        assert_eq!(batch.hits.len(), 2);
        assert!(batch.hits.contains(&archive.join("word/document.xml")));
        assert!(!dir.path().join("invalid.xml").exists());
        let names = Query::new(["*.xml", "", "", ""], true, false).unwrap();
        assert_eq!(find(&archive, &names, 1).hits.len(), 1);
        assert_eq!(find(&archive, &names, 0).hits.len(), 0);
        let excluded = Query::new(["*.xml|word/", "", "", ""], true, false).unwrap();
        assert!(find(&archive, &excluded, 10).hits.is_empty());
    }

    #[test]
    fn search_archives_tar_and_gzip_apply_name_and_content_filters() {
        let dir = tempfile::tempdir().unwrap();
        let mut tar = tar::Builder::new(Vec::new());
        for name in ["folder/report.txt", "folder/report.log"] {
            let bytes = b"some text";
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o644);
            header.set_size(bytes.len() as u64);
            header.set_cksum();
            tar.append_data(&mut header, name, &bytes[..]).unwrap();
        }
        let bytes = tar.into_inner().unwrap();
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(&bytes).unwrap();
        let compressed = gzip.finish().unwrap();
        for (name, data) in [
            ("report.tar", &bytes),
            ("report.tar.gz", &compressed),
            ("REPORT.TGZ", &compressed),
        ] {
            let archive = dir.path().join(name);
            assert!(supported(&archive));
            fs::write(&archive, data).unwrap();
            let q = Query::new(["*.txt", "Text", "9", "9"], true, false).unwrap();
            let batch = find(&archive, &q, 10);
            assert_eq!(batch.hits, [archive.join("folder/report.txt")]);
            let q = Query::new(["*.txt", "absent", "", ""], true, false).unwrap();
            assert!(find(&archive, &q, 10).hits.is_empty());
        }
    }

    #[test]
    fn nested_zip_tar_and_gzip_keep_the_outer_archive_as_reveal_target() {
        fn zip(name: &str, data: &[u8]) -> Vec<u8> {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
            writer.finish().unwrap().into_inner()
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outer.zip");
        let mut tar = tar::Builder::new(Vec::new());
        let inner = zip("text.txt", b"abc");
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(inner.len() as u64);
        header.set_cksum();
        tar.append_data(&mut header, "inner.zip", inner.as_slice())
            .unwrap();
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(&tar.into_inner().unwrap()).unwrap();
        let outer = zip("a.tar.gz", &gzip.finish().unwrap());
        fs::write(&path, &outer).unwrap();
        let q = Query::new(["*.txt", "abc", "", ""], true, false).unwrap();
        let batch = find(&path, &q, 10);
        assert_eq!(batch.hits, [path.join("a.tar.gz/inner.zip/text.txt")]);
        assert_eq!(batch.skipped, 0);
        let shallow = Query::new(["*.txt", "", "", ""], false, false).unwrap();
        assert!(find(&path, &shallow, 10).hits.is_empty());
        fs::write(&path, zip("extra.zip", &outer)).unwrap();
        let batch = find(&path, &q, 10);
        assert!(batch.hits.is_empty());
        assert_eq!(batch.skipped, 1);
    }

    #[test]
    fn expanded_byte_limit_is_shared_between_member_streams() {
        let scan = Scan::default();
        let remaining = std::cell::Cell::new(4);
        let read = || {
            Bounded {
                inner: Cursor::new(b"abc"),
                scan: &scan,
                left: 3,
                budget: Some(&remaining),
            }
            .read_to_end(&mut Vec::new())
        };
        assert_eq!(read().unwrap(), 3);
        assert_eq!(remaining.get(), 1);
        assert!(read().is_err());
        assert_eq!(remaining.get(), 0);
    }

    #[test]
    fn search_archives_reports_corrupt_input_and_honors_stream_limits() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("bad.zip");
        fs::write(&archive, b"not a zip").unwrap();
        let batch = find(&archive, &Query::new([""; 4], true, false).unwrap(), 10);
        assert!(batch.problem.is_some());
        assert_eq!(batch.skipped, 1);
        let scan = Scan::default();
        let read = |left| {
            let mut r = Bounded {
                inner: Cursor::new(b"123"),
                scan: &scan,
                left,
                budget: None,
            };
            r.read_to_end(&mut Vec::new())
        };
        assert_eq!(read(3).unwrap(), 3);
        assert!(read(2).is_err());
        scan.cancel();
        assert!(read(3).is_err());
    }
}
