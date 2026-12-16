//! Run a trusted helper and validate its export before producing snapshot rows.
use crate::export::{Bytes, Event, Export, Kind, Request, Source, Status, Summary};
use std::{
    collections::BTreeMap,
    io::{self, Read, Seek},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const _: Export = itinavis_analysis_export_v1;
const _: crate::export::ConfiguredExport = itinavis_analysis_export_v2;

/// # Safety
/// All input path buffers and the serial event callback must remain valid
/// until return. The callback must copy any borrowed strings it retains.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_analysis_export_v1(request: Request) -> Status {
    export(request, None)
}

/// # Safety
/// As for v1. The caller also lends a valid settings byte slice until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_analysis_export_v2(request: Request, settings: Bytes) -> Status {
    if settings.data.is_null() || settings.len > 65536 {
        return Status::InvalidInput;
    }
    // SAFETY: the caller keeps the settings borrowed throughout this call.
    let bytes = unsafe { std::slice::from_raw_parts(settings.data, settings.len) };
    let Ok(value) = std::str::from_utf8(bytes) else {
        return Status::InvalidInput;
    };
    export(request, Some(value))
}

fn export(request: Request, settings: Option<&str>) -> Status {
    std::panic::catch_unwind(|| {
        let sink = Sink(&request);
        match sink.export(settings) {
            Ok(true) => Status::Success,
            Ok(false) => Status::Unsupported,
            Err(error) => {
                if let Some(code) = error.raw_os_error() {
                    return Status::Os(code);
                }
                match error.kind() {
                    io::ErrorKind::Interrupted => Status::Cancelled,
                    io::ErrorKind::InvalidData => Status::InvalidData,
                    io::ErrorKind::InvalidInput => Status::InvalidInput,
                    _ => {
                        let _ = sink.emit(Event::Error(error.to_string().as_bytes().into()));
                        Status::Failed
                    }
                }
            }
        }
    })
    .unwrap_or(Status::Failed)
}

struct Sink<'a>(&'a Request);
impl Sink<'_> {
    fn emit(&self, event: Event) -> io::Result<()> {
        // SAFETY: the module runs synchronously and never retains or shares this callback.
        if unsafe { (self.0.emit)(self.0.context, event) } {
            Ok(())
        } else {
            Err(io::ErrorKind::Interrupted.into())
        }
    }

    fn check(&self) -> io::Result<()> {
        self.emit(Event::Poll)
    }

    fn export(&self, settings: Option<&str>) -> io::Result<bool> {
        self.check()?;
        let requested = path(self.0.requested)?;
        let canonical = path(self.0.canonical)?;
        match self.0.source {
            Source::Program(program) => {
                let program = path(program)?;
                if !requested.is_absolute() || !canonical.is_absolute() || !program.is_absolute() {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                let mut command = command(&program, &requested)?;
                if let Some(json) = settings {
                    command.env("ITINAVIS_PLUGIN_SETTINGS", json);
                }
                let dir = tempfile::tempdir()?;
                let export = dir.path().join("sizes.csv");
                command.arg("--export").arg(&export);
                let Some(summary) = run(command, self)? else {
                    return Ok(false);
                };
                if export.try_exists()? {
                    read_sizes(&export, &canonical, &requested, summary, self)?;
                }
            }
            Source::Inventory(csv, summary) => {
                read_sizes(&path(csv)?, &canonical, &requested, summary, self)?;
            }
        }
        Ok(true)
    }
}

fn path(input: Bytes) -> io::Result<PathBuf> {
    if input.data.is_null() || input.len > isize::MAX as usize {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: only called on the request's borrowed path buffers.
    let bytes = unsafe { std::slice::from_raw_parts(input.data, input.len) };
    #[cfg(windows)]
    {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        let (units, rest) = bytes.as_chunks::<2>();
        if !rest.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let wide = units
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect::<Vec<_>>();
        Ok(OsString::from_wide(&wide).into())
    }
    #[cfg(unix)]
    {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        Ok(OsStr::from_bytes(bytes).into())
    }
    #[cfg(not(any(windows, unix)))]
    Ok(std::str::from_utf8(bytes)
        .map_err(|_| io::ErrorKind::InvalidInput)?
        .into())
}

fn command(program: &Path, requested: &Path) -> io::Result<Command> {
    let mut command = itinavis_plugins::client::helper_command(program);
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
        .arg(requested);
    Ok(command)
}

fn read_sizes(
    path: &Path,
    root: &Path,
    requested: &Path,
    summary: Summary,
    scan: &Sink,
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
            scan.emit(Event::Issue(
                row[path].as_bytes().into(),
                message.unwrap_or_default().as_bytes().into(),
            ))?;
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
    if bytes != summary.bytes || files > summary.files || folders > summary.folders {
        return Err(invalid.into());
    }

    let complete = complete && files == summary.files && folders == summary.folders;
    scan.emit(Event::Row(
        [].as_slice().into(),
        Kind::Folder,
        bytes,
        complete,
    ))?;
    for (relative, (kind, size, complete)) in rows {
        let path = relative.to_str().ok_or(invalid)?;
        scan.emit(Event::Row(path.as_bytes().into(), kind, size, complete))?;
    }
    scan.emit(Event::Progress(Summary {
        skipped: summary.skipped.max(skipped),
        ..summary
    }))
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

fn run(mut command: Command, scan: &Sink) -> io::Result<Option<Summary>> {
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
        if scan.check().is_err() {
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
    scan.emit(Event::Progress(progress))?;
    Ok(Some(progress))
}

fn parse_summary(output: &str) -> Option<Summary> {
    if output.len() > 256 {
        return None;
    }
    let (files, rest) = output.trim().split_once(" files, ")?;
    let (folders, rest) = rest.split_once(" folders, ")?;
    let (bytes, rest) = rest.split_once(" logical bytes, ")?;
    let skipped = rest.strip_suffix(" scan errors")?;
    Some(Summary {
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
        unsafe extern "C" fn accept(_: *mut std::ffi::c_void, _: Event) -> bool {
            true
        }
        let input = Bytes::from(&[][..]);
        let request = Request {
            source: Source::Program(input),
            requested: input,
            canonical: input,
            context: std::ptr::null_mut(),
            emit: accept,
        };
        let result = run(command, &Sink(&request)).unwrap().unwrap();
        assert_eq!(result.bytes, 1234);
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
            Some(Summary {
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
