use crate::{Analyzer, FolderSize, Progress, Report, Scan};
use itinavis_files::{Entry, Kind, Location};
#[cfg(windows)]
use itinavis_files::{FileSource, LocalFiles};
use std::{
    collections::BTreeMap,
    io::{self, Read, Seek},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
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
        let mut command = self.command(root, scan)?;
        let dir = tempfile::tempdir()?;
        let export = dir.path().join("sizes.csv");
        command.arg("--export").arg(&export);
        let Some(mut result) = run(command, scan)? else {
            return Ok(None);
        };
        if export.try_exists()? {
            read_sizes(
                &export,
                &root.path.canonicalize()?,
                &root.path,
                &mut result,
                scan,
            )?;
        }
        Ok(Some(result))
    }

    fn command(&self, root: &Location, scan: &Scan) -> io::Result<Command> {
        scan.check()?;
        if !root.path.is_absolute() || root.source.is_link(&root.path)? {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let program = itinavis_config::plugin_path(&self.0)?;
        let mut command = itinavis_plugins::helper_command(&program);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            if !program
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        command
            .args(["--no-gui", "--max-depth", "0", "--scan"])
            .arg(&root.path);
        Ok(command)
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

fn read_sizes(
    path: &Path,
    root: &Path,
    requested: &Path,
    report: &mut Report,
    scan: &Scan,
) -> io::Result<()> {
    let mut reader = csv::Reader::from_path(path)?;
    let headers = reader.headers()?;
    let column = |name| headers.iter().position(|v| v == name);
    let invalid = io::ErrorKind::InvalidData;
    let path = column("path").ok_or(invalid)?;
    let kind = column("kind").ok_or(invalid)?;
    let bytes = column("logical_bytes").ok_or(invalid)?;
    let error = column("error");
    let flags = ["scan_failed", "scan_warning", "depth_limited"].map(column);
    let mut row = csv::StringRecord::new();
    // Path order puts each parent before its subtree, even for shuffled rows.
    let mut rows = BTreeMap::new();
    let mut files = 0;
    let mut folders = 0;
    let mut skipped = 0;
    while reader.read_record(&mut row)? {
        scan.check()?;
        let entry = Path::new(&row[path]);
        // The helper may return the exact path it received. On Windows this
        // need not have the verbatim prefix added by canonicalize().
        let relative = entry
            .strip_prefix(root)
            .or_else(|_| entry.strip_prefix(requested))
            .map_err(|_| invalid)?;
        if row[path].contains('\0')
            || relative.components().any(|c| {
                !matches!(c, Component::Normal(name) if Path::new(name).file_name() == Some(name))
            })
        {
            return Err(invalid.into());
        }
        let size = row[bytes].parse().map_err(|_| invalid)?;
        let kind = match &row[kind] {
            "file" => {
                files += 1;
                Kind::File
            }
            "directory" => {
                folders += 1;
                Kind::Folder
            }
            "symlink" | "other" if size == 0 => Kind::Other,
            _ => return Err(invalid.into()),
        };
        let message = error.map(|i| &row[i]).filter(|s| !s.is_empty());
        let complete = message.is_none() && !flags.iter().flatten().any(|&i| &row[i] == "true");
        if !complete {
            skipped += 1;
            let error = message.map_or_else(|| invalid.into(), |s| io::Error::other(s.to_owned()));
            report.record_issue(entry.into(), error);
        }
        if rows
            .insert(relative.to_owned(), (kind, size, complete))
            .is_some()
        {
            return Err(invalid.into());
        }
    }
    let Some((Kind::Folder, bytes, complete)) = rows.remove(Path::new("")) else {
        return Err(invalid.into());
    };
    let summary = report.progress;
    if bytes != summary.bytes || files > summary.files || folders > summary.folders {
        return Err(invalid.into());
    }
    let root_id = report.add_node(None, &Entry::from_scan(root.into(), Kind::Folder, bytes));
    report.nodes[root_id].complete =
        complete && files == summary.files && folders == summary.folders;
    let mut parents = vec![Parent::new(root.to_owned(), root_id)];
    for (relative, (kind, size, complete)) in rows {
        scan.check()?;
        let path = root.join(relative);
        let parent = path.parent().ok_or(invalid)?;
        while parents.last().is_some_and(|p| p.path != parent) {
            parents.pop();
        }
        let parent = parents.last_mut().ok_or(invalid)?;
        if kind == Kind::Other {
            *report.omitted.entry(parent.id).or_default() += 1;
            report.nodes[parent.id].complete &= complete;
            continue;
        }
        let entry = parent.entry(path, kind, size);
        let id = report.add_node(Some(parent.id), &entry);
        report.nodes[id].complete = complete;
        if kind == Kind::Folder {
            parents.push(Parent::new(entry.path, id));
        }
    }
    report.progress.skipped = summary.skipped.max(skipped);
    report.finish_tree(scan, true)?;
    scan.publish(report.progress);
    Ok(())
}

// Only an explicit rejection of this particular option permits a legacy retry.
fn rejects_export(diagnostic: &str) -> bool {
    diagnostic.lines().any(|line| {
        let line = line.to_ascii_lowercase();
        let Some((before, after)) = line.split_once("--export") else {
            return false;
        };
        let before = before.trim_end_matches([' ', '\'', '"', '`', ':']);
        !after.starts_with(['-', '_'])
            && !after.starts_with(char::is_alphanumeric)
            && [
                "unknown option",
                "unknown argument",
                "unknown flag",
                "unrecognized option",
                "unrecognized argument",
                "unrecognized arguments",
                "unsupported option",
                "unexpected argument",
                "no such option",
            ]
            .iter()
            .any(|phrase| before.ends_with(phrase))
    })
}

fn run(mut command: Command, scan: &Scan) -> io::Result<Option<Report>> {
    // A temporary handle avoids blocking on a full stdout pipe while
    // polling for cancellation. Never persist a directory inventory.
    let mut summary = tempfile::tempfile()?;
    let mut diagnostics = tempfile::tempfile()?;
    scan.check()?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(summary.try_clone()?)
        .stderr(diagnostics.try_clone()?)
        .spawn()?;
    let status = loop {
        if scan.is_cancelled() {
            let _ = child.kill();
            child.wait()?;
            return Err(io::ErrorKind::Interrupted.into());
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(10));
    };
    scan.check()?;
    if !status.success() {
        diagnostics.rewind()?;
        let mut diagnostic = Vec::new();
        diagnostics.take(4096).read_to_end(&mut diagnostic)?;
        if rejects_export(&String::from_utf8_lossy(&diagnostic)) {
            return Ok(None);
        }
        return Err(io::Error::other(status.to_string()));
    }
    summary.rewind()?;
    let mut output = String::new();
    summary.take(257).read_to_string(&mut output)?;
    let progress = parse_summary(&output).ok_or(io::ErrorKind::InvalidData)?;
    scan.check()?;
    scan.publish(progress);
    Ok(Some(Report {
        progress,
        ..Report::default()
    }))
}

fn parse_summary(output: &str) -> Option<Progress> {
    if output.len() > 256 {
        return None;
    }
    let (files, rest) = output.trim().split_once(" files, ")?;
    let (folders, rest) = rest.split_once(" folders, ")?;
    let (bytes, rest) = rest.split_once(" logical bytes, ")?;
    let skipped = rest.strip_suffix(" scan errors")?;
    Some(Progress {
        files: files.parse().ok()?,
        folders: folders.parse().ok()?,
        bytes: bytes.parse().ok()?,
        skipped: skipped.parse().ok()?,
    })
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

    #[test]
    #[cfg(any(unix, windows))]
    fn reads_summary_from_an_external_process() {
        #[cfg(windows)]
        let mut command = {
            use std::os::windows::process::CommandExt;
            let mut command = Command::new("cmd.exe");
            command
                .creation_flags(0x0800_0000)
                .args(["/d", "/c", "echo"]);
            command
        };
        #[cfg(unix)]
        let mut command = Command::new("/bin/echo");
        command
            .args("2 files, 1 folders, 1234 logical bytes, 0 scan errors".split_ascii_whitespace());
        let scan = Scan::default();
        let report = run(command, &scan).unwrap().unwrap();
        assert_eq!(report.progress.bytes, 1234);
        assert_eq!(report.progress, scan.progress());
    }

    #[test]
    fn only_a_clear_unsupported_export_error_allows_retrying() {
        for error in [
            "error: unexpected argument '--export' found",
            "error: unrecognized arguments: --export sizes.csv",
            "Unknown option: --export",
            "No such option: `--export`",
        ] {
            assert!(rejects_export(error), "{error}");
        }
        for error in [
            "Cannot write --export",
            "Unknown option --other\nUsage: --scan --export",
            "unknown flag --export-json",
            "Missing argument for --export",
            "",
        ] {
            assert!(!rejects_export(error), "{error}");
        }
    }

    #[test]
    fn summary_includes_large_totals_and_partial_scans() {
        let output = "5 files, 3 folders, 1099511627776 logical bytes, 2 scan errors\r\n";
        assert_eq!(
            parse_summary(output),
            Some(Progress {
                files: 5,
                folders: 3,
                bytes: 1 << 40,
                skipped: 2
            })
        );
        assert_eq!(parse_summary("0 files, 0 folders"), None);
        assert_eq!(parse_summary(&output.replace('5', "-5")), None);
        assert_eq!(parse_summary(&output.repeat(10)), None);
    }
}
