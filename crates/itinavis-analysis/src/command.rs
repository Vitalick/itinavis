use crate::{Analyzer, FolderSize, Progress, Report, Scan};
use itinavis_files::{Entry, Kind, Location};
use std::{
    collections::BTreeMap,
    io::{self, Read, Seek},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

/// Adapter for a local disk scanner with a one-line summary on stdout.
pub(super) struct SizeCommand(pub(super) PathBuf);

impl Analyzer for SizeCommand {
    fn analyze(&self, root: &Location, scan: &Scan) -> io::Result<Report> {
        if root.source.is_remote() {
            return FolderSize.analyze(root, scan);
        }
        run(self.command(root, scan)?, scan)
    }

    fn breakdown(&self, root: &Location, scan: &Scan) -> io::Result<Report> {
        if root.source.is_remote() {
            return FolderSize.breakdown(root, scan);
        }
        let mut command = self.command(root, scan)?;
        let dir = tempfile::tempdir()?;
        let export = dir.path().join("sizes.csv");
        command.arg("--export").arg(&export);
        let mut result = run(command, scan)?;
        read_sizes(&export, &root.path.canonicalize()?, &mut result, scan)?;
        Ok(result)
    }
}

impl SizeCommand {
    fn command(&self, root: &Location, scan: &Scan) -> io::Result<Command> {
        scan.check()?;
        if !self.0.is_absolute() || !root.path.is_absolute() || root.source.is_link(&root.path)? {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut command = Command::new(&self.0);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            if !self
                .0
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

fn read_sizes(path: &Path, root: &Path, report: &mut Report, scan: &Scan) -> io::Result<()> {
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
        let relative = entry.strip_prefix(root).map_err(|_| invalid)?;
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
            .insert(entry.to_owned(), (kind, size, complete))
            .is_some()
        {
            return Err(invalid.into());
        }
    }
    let Some((Kind::Folder, bytes, complete)) = rows.remove(root) else {
        return Err(invalid.into());
    };
    let summary = report.progress;
    if bytes != summary.bytes || files > summary.files || folders > summary.folders {
        return Err(invalid.into());
    }
    let root_id = report.add_node(None, &Entry::from_scan(root.into(), Kind::Folder, bytes));
    report.nodes[root_id].complete =
        complete && files == summary.files && folders == summary.folders;
    let mut parents = vec![(root.to_owned(), root_id)];
    for (path, (kind, size, complete)) in rows {
        scan.check()?;
        let parent = path.parent().ok_or(invalid)?;
        while parents.last().is_some_and(|(p, _)| p != parent) {
            parents.pop();
        }
        let &(_, parent) = parents.last().ok_or(invalid)?;
        if kind == Kind::Other {
            report.nodes[parent].complete &= complete;
            continue;
        }
        let entry = Entry::from_scan(path, kind, size);
        let id = report.add_node(Some(parent), &entry);
        report.nodes[id].complete = complete;
        if kind == Kind::Folder {
            parents.push((entry.path, id));
        }
    }
    report.progress.skipped = summary.skipped.max(skipped);
    report.finish_tree(scan, true)?;
    scan.publish(report.progress);
    Ok(())
}

fn run(mut command: Command, scan: &Scan) -> io::Result<Report> {
    // A temporary handle avoids blocking on a full stdout pipe while
    // polling for cancellation. Never persist a directory inventory.
    let mut summary = tempfile::tempfile()?;
    scan.check()?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(summary.try_clone()?)
        .stderr(Stdio::null())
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
        thread::sleep(Duration::from_millis(50));
    };
    if !status.success() {
        return Err(io::Error::other(status.to_string()));
    }
    summary.rewind()?;
    let mut output = String::new();
    summary.take(257).read_to_string(&mut output)?;
    let progress = parse_summary(&output).ok_or(io::ErrorKind::InvalidData)?;
    scan.check()?;
    scan.publish(progress);
    Ok(Report {
        progress,
        ..Report::default()
    })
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
        read_sizes(&path, Path::new("root"), &mut report, scan)?;
        Ok(report)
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
        let report = run(command, &scan).unwrap();
        assert_eq!(report.progress.bytes, 1234);
        assert_eq!(report.progress, scan.progress());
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
