use super::{
    File, MetadataExt, OpenOptions, OpenOptionsExt, Path, PathBuf, Read, Scan, Scope, io, label,
    pin_folder,
};
use sha2::{Digest, Sha256};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

const EXE_MAX: u64 = 16 << 20;
const OUTPUT_MAX: u64 = 32 << 20;
const PATHS_MAX: usize = 100_000;
const TIME_LIMIT: Duration = Duration::from_secs(15);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub(in super::super) struct Executable {
    pub(super) path: PathBuf,
    fingerprint: [u8; 32],
}

// Bind the choice to the file the user selected. This guards against changes
// after selection, not against an untrusted program chosen in the picker.
fn fingerprint(path: &Path) -> io::Result<([u8; 32], Vec<File>)> {
    let bad = || io::Error::other(label("search.index.bad_program"));
    if !path
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("es.exe"))
    {
        return Err(bad());
    }
    let mut guards = pin_folder(path.parent().ok_or_else(bad)?)?;
    let program = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = program.metadata()?;
    if !meta.is_file()
        || meta.len() > EXE_MAX
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(bad());
    }
    let mut data = Vec::new();
    (&program).take(EXE_MAX + 1).read_to_end(&mut data)?;
    if data.len() as u64 > EXE_MAX || !data.starts_with(b"MZ") {
        return Err(bad());
    }
    guards.push(program);
    Ok((Sha256::digest(&data).into(), guards))
}

impl Executable {
    pub(super) fn select(path: PathBuf) -> io::Result<Self> {
        let (fingerprint, _) = fingerprint(&path)?;
        Ok(Self { path, fingerprint })
    }

    fn verify(&self) -> io::Result<Vec<File>> {
        let (current, pins) = fingerprint(&self.path)?;
        if current != self.fingerprint {
            return Err(io::Error::other(label("search.index.changed")));
        }
        Ok(pins)
    }

    fn command(&self, root: &Path) -> Command {
        let mut command = Command::new(&self.path);
        // Only the pinned, absolute folder from the originating pane is passed.
        // No masks, preset fields, shell expansions or relative executable names.
        command
            .current_dir(self.path.parent().expect("selected absolute executable"))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .args(["-txt", "-full-path", "-timeout", "3000", "-n"])
            .arg((PATHS_MAX + 1).to_string())
            .arg("-path")
            .arg(root);
        command
    }

    pub(in super::super) fn run(&self, scope: &Scope, scan: &Scan) -> io::Result<String> {
        let _guards = self.verify()?;
        if scan.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut child = self.command(&scope.path).spawn()?;
        let result = collect(&mut child, scan);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
}

fn overflow() -> io::Error {
    io::Error::other(label("search.index.overflow"))
}

fn read_output(input: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    input.take(OUTPUT_MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > OUTPUT_MAX {
        return Err(overflow());
    }
    let text =
        String::from_utf8(bytes).map_err(|_| io::Error::other(label("search.index.output")))?;
    if text.lines().count() > PATHS_MAX {
        return Err(overflow());
    }
    Ok(text)
}

fn collect(child: &mut Child, scan: &Scan) -> io::Result<String> {
    let start = Instant::now();
    let fail = || io::Error::other(label("search.index.failed"));
    let pipe = child.stdout.take().ok_or_else(fail)?;
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("everything-output".into())
        .spawn(move || {
            let _ = tx.send(read_output(pipe));
        })?;
    let mut output = None;
    loop {
        if scan.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if start.elapsed() >= TIME_LIMIT {
            return Err(io::Error::other(label("search.index.timeout")));
        }
        if output.is_none() {
            match rx.try_recv() {
                Ok(data) => output = Some(data?),
                Err(TryRecvError::Disconnected) => return Err(fail()),
                Err(TryRecvError::Empty) => (),
            }
        }
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(fail());
            }
            if let Some(text) = output {
                return Ok(text);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::{Executable, PATHS_MAX, read_output};
    use std::{ffi::OsStr, fs};

    #[test]
    fn only_explicit_exe_path_and_fixed_arguments_are_accepted() {
        let base = tempfile::tempdir().unwrap();
        let other = base.path().join("other.exe");
        let path = base.path().join("es.exe");
        fs::write(&other, b"MZtest").unwrap();
        assert!(Executable::select(other).is_err());
        assert!(Executable::select("es.exe".into()).is_err());
        fs::write(&path, b"MZtest").unwrap();
        let selected = Executable::select(path.clone()).unwrap();
        let scope = base.path().join("a & b");
        let command = selected.command(&scope);
        assert_eq!(command.get_program(), path.as_os_str());
        assert_eq!(command.get_args().last(), Some(scope.as_os_str()));
        assert_eq!(command.get_args().nth(6), Some(OsStr::new("-path")));
        fs::write(&path, b"MZchanged").unwrap();
        assert!(selected.verify().is_err());
    }

    #[test]
    fn index_output_rejects_non_utf8_and_too_many_lines() {
        assert!(read_output(&[0xff, 0x09][..]).is_err());
        assert!(read_output("x\n".repeat(PATHS_MAX + 1).as_bytes()).is_err());
        assert_eq!(
            read_output("C:\\тест\r\n".as_bytes()).unwrap(),
            "C:\\тест\r\n"
        );
    }
}
