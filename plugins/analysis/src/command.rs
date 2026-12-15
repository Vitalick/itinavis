//! Resolve the configured local provider and receive validated rows directly
//! into the host snapshot. The external process and CSV reader live in the DLL.
use crate::map::export::{self, Bytes, Event, Export, Request, Source, Status, Summary};
use crate::{Analyzer, FolderSize, Progress, Report, Scan};
use itinavis_files::{Entry, Kind, Location};
#[cfg(windows)]
use itinavis_files::{FileSource, LocalFiles};
use itinavis_plugins::{Plugin, native_symbol};
use std::{
    borrow::Cow,
    ffi::c_void,
    io,
    path::{Component, Path, PathBuf},
};

/// Optional local map provider. Plain measurements never start a child process.
pub(super) struct SizeCommand(pub(super) PathBuf);

impl Analyzer for SizeCommand {
    fn analyze(&self, root: &Location, scan: &Scan) -> io::Result<Report> {
        FolderSize.analyze(root, scan)
    }

    fn breakdown(&self, root: &Location, scan: &Scan) -> io::Result<Report> {
        if root.source.is_remote() {
            return FolderSize.breakdown(root, scan);
        }
        self.export(root, scan)?
            .filter(|report| !report.nodes.is_empty())
            .ok_or(io::ErrorKind::Unsupported.into())
    }
}

impl SizeCommand {
    pub(super) fn configured() -> Option<Self> {
        if !itinavis_plugins::enabled(Plugin::Analysis) {
            return None;
        }
        std::env::var_os("ITINAVIS_SIZE_ANALYZER")
            .filter(|p| !p.is_empty())
            .map(|path| Self(path.into()))
            .or_else(|| {
                itinavis_plugins::registry()
                    .addons()
                    .iter()
                    .find(|addon| addon.adapter.as_deref() == Some("size-map"))
                    .map(|addon| Self(addon.program.clone()))
            })
    }

    // Older programs either reject the extra argument or ignore it and return a summary.
    // An existing but malformed export must always surface as an error.
    pub(super) fn export(&self, root: &Location, scan: &Scan) -> io::Result<Option<Report>> {
        scan.check()?;
        if !root.path.is_absolute() || root.source.is_link(&root.path)? {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let program = itinavis_config::plugin_path(&self.0)?;
        let settings = itinavis_plugins::registry()
            .addons()
            .iter()
            .find(|a| a.program == program && a.adapter.as_deref() == Some("size-map"))
            .and_then(itinavis_plugins::Addon::settings_json);
        let program = encoded(&program);
        let mut report = Report::default();
        let exported = receive(
            Source::Program(program.as_ref().into()),
            &root.path.canonicalize()?,
            &root.path,
            &mut report,
            scan,
            settings.as_deref(),
        )?;
        Ok(exported.then_some(report))
    }
}

fn encoded(path: &Path) -> Cow<'_, [u8]> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        Cow::Owned(
            path.as_os_str()
                .encode_wide()
                .flat_map(u16::to_le_bytes)
                .collect(),
        )
    }
    #[cfg(not(windows))]
    Cow::Borrowed(path.as_os_str().as_encoded_bytes())
}

fn receive(
    source: Source,
    root: &Path,
    requested: &Path,
    report: &mut Report,
    scan: &Scan,
    settings: Option<&str>,
) -> io::Result<bool> {
    // SAFETY: this v1 symbol is validated at load time and the registry
    // retains the module for the duration of this call.
    let run = unsafe { native_symbol::<Export>(Plugin::Analysis, export::EXPORT_SYMBOL) }
        .ok_or(io::ErrorKind::Unsupported)?;
    let canonical = encoded(root);
    let requested = encoded(requested);
    let mut sink = Snapshot {
        root,
        report,
        scan,
        parents: Vec::new(),
        error: None,
    };
    let request = Request {
        source,
        canonical: canonical.as_ref().into(),
        requested: requested.as_ref().into(),
        context: std::ptr::from_mut(&mut sink).cast(),
        emit,
    };
    // SAFETY: the v2 export is optional. Its only extra argument is a borrowed
    // UTF-8 settings object. Keep v1 for all unconfigured and legacy helpers.
    let status = if let Some(settings) = settings {
        let configured = unsafe {
            native_symbol::<export::ConfiguredExport>(Plugin::Analysis, export::CONFIGURED_SYMBOL)
        }
        .ok_or(io::ErrorKind::Unsupported)?;
        // SAFETY: the paths, settings and sink stay live through this call.
        unsafe { configured(request, settings.as_bytes().into()) }
    } else {
        // SAFETY: the module borrows the paths and invokes emit serially.
        unsafe { run(request) }
    };
    if let Some(error) = sink.error {
        return Err(error);
    }
    match status {
        Status::Success => {
            if !report.nodes.is_empty() {
                report.finish_tree(scan, true)?;
            }
            scan.publish(report.progress);
            Ok(true)
        }
        Status::Unsupported => Ok(false),
        Status::Cancelled => Err(io::ErrorKind::Interrupted.into()),
        Status::InvalidData => Err(io::ErrorKind::InvalidData.into()),
        Status::InvalidInput => Err(io::ErrorKind::InvalidInput.into()),
        Status::Os(code) => Err(io::Error::from_raw_os_error(code)),
        Status::Failed => Err(io::ErrorKind::Other.into()),
    }
}

struct Snapshot<'a> {
    root: &'a Path,
    report: &'a mut Report,
    scan: &'a Scan,
    parents: Vec<Parent>,
    error: Option<io::Error>,
}

unsafe extern "C" fn emit(context: *mut c_void, event: Event) -> bool {
    // SAFETY: the synchronous export operation lends this context to
    // only one callback at a time, with no outstanding borrows.
    let sink = unsafe { &mut *context.cast::<Snapshot<'_>>() };
    if sink.error.is_some() || sink.scan.is_cancelled() {
        return false;
    }
    if matches!(event, Event::Poll) {
        return true;
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink.receive(event))) {
        Ok(Ok(())) => true,
        Ok(Err(err)) => {
            sink.error = Some(err);
            false
        }
        Err(_) => {
            sink.error = Some(io::ErrorKind::InvalidData.into());
            false
        }
    }
}

impl Snapshot<'_> {
    fn receive(&mut self, event: Event) -> io::Result<()> {
        fn text(bytes: &Bytes) -> io::Result<&str> {
            if bytes.data.is_null() || bytes.len > isize::MAX as usize {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // SAFETY: the module keeps event buffers live throughout emit.
            let data = unsafe { std::slice::from_raw_parts(bytes.data, bytes.len) };
            std::str::from_utf8(data).map_err(|_| io::ErrorKind::InvalidData.into())
        }
        match event {
            Event::Poll => {}
            Event::Progress(Summary {
                files,
                folders,
                bytes,
                skipped,
            }) => {
                self.report.progress = Progress {
                    files,
                    folders,
                    bytes,
                    skipped,
                };
                self.scan.publish(self.report.progress);
            }
            Event::Issue(path, message) => {
                let message = text(&message)?;
                let error = if message.is_empty() {
                    io::ErrorKind::InvalidData.into()
                } else {
                    io::Error::other(message.to_owned())
                };
                self.report.record_issue(text(&path)?.into(), error);
            }
            Event::Row(name, kind, size, complete) => {
                self.row(Path::new(text(&name)?), kind, size, complete)?
            }
            Event::Error(message) => return Err(io::Error::other(text(&message)?.to_owned())),
        }
        Ok(())
    }

    fn row(
        &mut self,
        relative: &Path,
        kind: export::Kind,
        size: u64,
        complete: bool,
    ) -> io::Result<()> {
        let invalid = io::ErrorKind::InvalidData;
        let kind = match kind {
            export::Kind::File => Kind::File,
            export::Kind::Folder => Kind::Folder,
            export::Kind::Other => Kind::Other,
        };
        let report = &mut self.report;
        if relative.as_os_str().is_empty() {
            if !report.nodes.is_empty() || kind != Kind::Folder {
                return Err(invalid.into());
            }
            let id = report.add_node(
                None,
                &Entry::from_scan(self.root.into(), Kind::Folder, size),
            );
            report.nodes[id].complete = complete;
            self.parents.push(Parent::new(self.root.to_owned(), id));
            return Ok(());
        }
        if relative.components().any(
            |c| !matches!(c, Component::Normal(name) if Path::new(name).file_name()==Some(name)),
        ) {
            return Err(invalid.into());
        }
        let path = self.root.join(relative);
        let parent = path.parent().ok_or(invalid)?;
        while self.parents.last().is_some_and(|p| p.path != parent) {
            self.parents.pop();
        }
        let parent = self.parents.last_mut().ok_or(invalid)?;
        if kind == Kind::Other {
            *report.omitted.entry(parent.id).or_default() += 1;
            report.nodes[parent.id].complete &= complete;
            return Ok(());
        }
        let entry = parent.entry(path, kind, size);
        let id = report.add_node(Some(parent.id), &entry);
        report.nodes[id].complete = complete;
        if parent.id == 0 {
            self.scan.exported_row(&report.nodes[id]);
        }
        if kind == Kind::Folder {
            self.parents.push(Parent::new(entry.path, id));
        }
        Ok(())
    }
}

struct Parent {
    path: PathBuf,
    id: usize,
    #[cfg(windows)]
    attributes: Option<std::collections::HashMap<PathBuf, (bool, bool)>>,
}

impl Parent {
    fn new(path: PathBuf, id: usize) -> Self {
        Self {
            path,
            id,
            #[cfg(windows)]
            attributes: None,
        }
    }

    fn entry(&mut self, path: PathBuf, kind: Kind, bytes: u64) -> Entry {
        #[cfg(not(windows))]
        {
            Entry::from_scan(path, kind, bytes)
        }
        #[cfg(windows)]
        {
            // Windows provides both visibility bits in a directory listing. Avoid
            // opening a separate metadata handle for every row in the export.
            let attributes = self.attributes.get_or_insert_with(|| {
                if !matches!(LocalFiles.is_link(&self.path), Ok(false)) {
                    return Default::default();
                }
                LocalFiles
                    .list_tree(&self.path)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|entry| (entry.path, (entry.hidden, entry.system)))
                    .collect()
            });
            let (hidden, system) = attributes.remove(&path).unwrap_or_default();
            Entry {
                path,
                kind,
                size: Some(bytes),
                metadata: Default::default(),
                hidden,
                system,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv_snapshot(rows: &str, scan: &Scan) -> io::Result<Report> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("sizes.csv");
        std::fs::write(&path, format!("path,kind,logical_bytes,error\n{rows}"))?;
        let mut report = Report {
            progress: Progress {
                bytes: 1000,
                files: 4,
                folders: 3,
                skipped: 0,
            },
            ..Report::default()
        };
        read_sizes(
            &path,
            Path::new("root"),
            Path::new("root"),
            &mut report,
            scan,
        )?;
        Ok(report)
    }

    #[test]
    fn export_accepts_the_requested_root_as_well_as_its_canonical_form() {
        let temp = tempfile::tempdir().unwrap();
        let requested = temp.path().join("input");
        std::fs::create_dir(&requested).unwrap();
        let canonical = requested.canonicalize().unwrap();
        let path = temp.path().join("tree.csv");
        for root in [&requested, &canonical] {
            std::fs::write(
                &path,
                format!(
                    "path,kind,logical_bytes\n\"{}\",directory,0\n",
                    root.display()
                ),
            )
            .unwrap();
            let mut report = Report::default();
            report.progress.folders = 1;
            read_sizes(&path, &canonical, &requested, &mut report, &Scan::default()).unwrap();
            assert_eq!(report.nodes.len(), 1);
            assert!(report.nodes[0].complete);
        }
    }

    #[test]
    fn shuffled_rows_keep_nested_totals_and_order_children_by_size() {
        let rows = "root/A/C/y,file,50,\n\
                    root/B,file,400,\n\
                    root/A/C/x,file,100,\n\
                    root/A/C,directory,150,\n\
                    root/A/x,file,450,\n\
                    root/alias,symlink,0,\n\
                    root/A,directory,600,\n\
                    root,directory,1000,\n";
        let report = csv_snapshot(rows, &Scan::default()).unwrap();
        assert_eq!(report.nodes.len(), 7);
        assert!(report.nodes.iter().all(|node| node.complete));
        assert_eq!(report.sizes.len(), 2);
        assert_eq!(report.sizes[std::ffi::OsStr::new("A")], 600);
        let children = |id: usize| {
            report.nodes[id]
                .children
                .iter()
                .map(|&i| report.nodes[i].bytes)
                .collect::<Vec<_>>()
        };
        assert_eq!(children(0), [600, 400]);
        let a = report.nodes[0].children[0];
        assert_eq!(children(a), [450, 150]);
        let c = report.nodes[a].children[1];
        assert_eq!(children(c), [100, 50]);
        assert_eq!(
            report.relative_path(report.nodes[c].children[0]),
            Path::new("A/C/x")
        );
        let cancelled = Scan::default();
        cancelled.cancel();
        assert_eq!(
            csv_snapshot(rows, &cancelled).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    fn partial_csv_keeps_reported_folder_size_and_marks_only_affected_branches() {
        let rows = "root,directory,1000,\n\
                    root/B,file,400,\n\
                    root/A,directory,600,\n\
                    root/A/x,file,450,\n\
                    root/A/denied,directory,0,permission denied\n";
        let scan = Scan::default();
        let report = csv_snapshot(rows, &scan).unwrap();
        assert_eq!(report.progress, scan.progress());
        assert_eq!(scan.row_count(), 2);
        let folder = scan.row(0).unwrap();
        assert_eq!(folder.name, "A");
        assert_eq!(folder.status, crate::RowStatus::Partial);
        assert_eq!(folder.bytes, 600);
        assert_eq!(scan.row(1).unwrap().status, crate::RowStatus::Complete);
        assert_eq!(report.progress.skipped, 1);
        assert_eq!(report.issues[0].path, Path::new("root/A/denied"));
        assert_eq!(report.nodes[0].bytes, 1000);
        let a = &report.nodes[report.nodes[0].children[0]];
        assert_eq!(a.bytes, 600);
        assert_eq!(report.nodes[a.children[0]].bytes, 450);
        for node in &report.nodes {
            assert_eq!(node.complete, node.kind == Kind::File);
        }
    }

    #[test]
    fn csv_rejects_ambiguous_paths_and_impossible_totals() {
        for invalid in [
            "root,directory,1000,",
            "root/a,file,1,\nroot/a,file,2,",
            "outside/file,file,10,",
            "root/../outside,file,10,",
            "root/missing/file,file,10,",
            "root/a,file,2,\nroot/a/b,file,1,",
            "root/link,symlink,0,\nroot/link/child,file,3,",
            "root/a,directory,9,\nroot/a/b,file,10,",
            "root/a,file,1001,",
            "root/a,file,18446744073709551615,\nroot/b,file,1,",
            "root/a,file,-1,",
            #[cfg(windows)]
            "root/a,directory,1,\nroot/a/C:elsewhere,file,1,",
            "root/a,unknown,0,",
        ] {
            let rows = format!("root,directory,1000,\n{invalid}\n");
            let error = csv_snapshot(&rows, &Scan::default()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{invalid}");
        }
        for rows in ["root,directory,999,", "root,file,1000,", "root/a,file,10,"] {
            assert!(csv_snapshot(rows, &Scan::default()).is_err());
        }
    }

    fn read_sizes(
        path: &Path,
        root: &Path,
        requested: &Path,
        report: &mut Report,
        scan: &Scan,
    ) -> io::Result<()> {
        let csv = encoded(path);
        let Progress {
            bytes,
            files,
            folders,
            skipped,
        } = report.progress;
        let source = Source::Inventory(
            csv.as_ref().into(),
            Summary {
                bytes,
                files,
                folders,
                skipped,
            },
        );
        assert!(receive(source, root, requested, report, scan, None)?);
        Ok(())
    }
}
