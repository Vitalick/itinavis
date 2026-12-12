use crate::{Analyzer, FolderSize, Progress, Report, Scan};
use itinavis_files::Location;
use std::{
    io::{self, Read, Seek},
    path::{Path, PathBuf},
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

// Stream the snapshot. Only the names in the active directory are needed.
fn read_sizes(path: &Path, root: &Path, report: &mut Report, scan: &Scan) -> io::Result<()> {
    let mut reader = csv::Reader::from_path(path)?;
    let headers = reader.headers()?;
    let index = |name| {
        headers
            .iter()
            .position(|v| v == name)
            .ok_or(io::ErrorKind::InvalidData)
    };
    let (path, kind, bytes) = (index("path")?, index("kind")?, index("logical_bytes")?);
    let mut row = csv::StringRecord::new();
    let mut found = false;
    while reader.read_record(&mut row)? {
        scan.check()?;
        let entry = Path::new(&row[path]);
        if entry == root && &row[kind] == "directory" {
            found = true;
        }
        if entry.parent() == Some(root) && matches!(&row[kind], "file" | "directory") {
            let name = entry.file_name().ok_or(io::ErrorKind::InvalidData)?;
            let size = row[bytes].parse().map_err(|_| io::ErrorKind::InvalidData)?;
            if report.sizes.insert(name.into(), size).is_some() {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
    if !found {
        return Err(io::ErrorKind::InvalidData.into());
    }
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
