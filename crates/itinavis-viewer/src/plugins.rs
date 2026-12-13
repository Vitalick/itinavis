//! Explicit per-user associations. Directory browsing and quick preview never run a viewer.
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

const EXAMPLES: &str = r"# pdf,djvu=C:\Viewers\reader.wlx64
# log=C:\Viewers\text.exe
# txt=/opt/viewers/text
";

/// Returns the per-user viewer associations file, independent of the current folder.
pub fn plugin_config_path() -> io::Result<PathBuf> {
    let dir = dirs::config_dir().ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("Itinavis").join("viewers.conf"))
}

/// Create a commented example only on the first visit to the plugin settings.
pub fn ensure_plugin_config() -> io::Result<PathBuf> {
    let file = plugin_config_path()?;
    fs::create_dir_all(file.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    match fs::File::create_new(&file) {
        Ok(mut f) => f.write_all(EXAMPLES.as_bytes())?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    Ok(file)
}

#[derive(Debug)]
pub struct ViewerPlugin {
    program: PathBuf,
    extension: String,
}

fn extension(path: &Path) -> Option<&str> {
    path.extension()?.to_str()
}

fn is_wlx(path: &Path) -> bool {
    extension(path)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wlx") || ext.eq_ignore_ascii_case("wlx64"))
}

impl ViewerPlugin {
    /// Resolve the first explicitly configured association. A missing file or
    /// unknown extension leaves the built-in viewer in charge.
    pub fn for_file(file: &Path) -> io::Result<Option<Self>> {
        match fs::read_to_string(plugin_config_path()?) {
            Ok(config) => Self::resolve(file, &config),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn resolve(file: &Path, config: &str) -> io::Result<Option<Self>> {
        let Some(ext) = extension(file) else {
            return Ok(None);
        };
        // A remote extension may become the suffix of a local temporary file.
        if ext.is_empty()
            || !ext
                .chars()
                .all(|c| c.is_alphanumeric() || "+_-".contains(c))
        {
            return Ok(None);
        }
        for line in config.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (extensions, viewer) = line.split_once('=').ok_or(io::ErrorKind::InvalidData)?;
            if !extensions
                .split(',')
                .any(|s| s.trim().eq_ignore_ascii_case(ext))
            {
                continue;
            }
            let program = PathBuf::from(viewer.trim());
            if !program.is_absolute() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            // In particular, never route file names through a command interpreter.
            #[cfg(windows)]
            if !is_wlx(&program)
                && !extension(&program).is_some_and(|s| s.eq_ignore_ascii_case("exe"))
            {
                return Err(io::ErrorKind::Unsupported.into());
            }
            #[cfg(not(windows))]
            if is_wlx(&program) {
                return Err(io::ErrorKind::Unsupported.into());
            }
            return Ok(Some(Self {
                program,
                extension: ext.to_owned(),
            }));
        }
        Ok(None)
    }

    /// Run a trusted viewer, blocking until it exits. Call on a worker thread.
    /// Pass a stream for remote files and None only for a local path. Changes
    /// to the temporary copy are discarded when the viewer process exits.
    pub fn open(&self, file: &Path, remote: Option<Box<dyn Read + Send>>) -> io::Result<()> {
        if extension(file) != Some(&self.extension) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(windows)]
        if is_wlx(&self.program) {
            crate::wlx::check_architecture(&self.program)?;
        }
        let temp;
        let path = if let Some(input) = remote {
            temp = self.stage(input)?;
            temp.as_ref()
        } else {
            file
        };
        let path = std::path::absolute(path)?;
        if !fs::metadata(&path)?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut command = Command::new(&self.program);
        #[cfg(windows)]
        if is_wlx(&self.program) {
            command = Command::new(std::env::current_exe()?);
            command.arg(HOST_MODE);
        }
        let status = command
            .current_dir(self.program.parent().ok_or(io::ErrorKind::InvalidInput)?)
            .arg(path)
            .status()?;
        if status.success() {
            return Ok(());
        }
        #[cfg(windows)]
        if is_wlx(&self.program)
            && let Some(code) = status.code()
        {
            return Err(io::Error::from_raw_os_error(code));
        }
        Err(io::Error::other(status.to_string()))
    }

    fn stage(&self, mut input: impl Read) -> io::Result<tempfile::TempPath> {
        let mut temp = tempfile::Builder::new()
            .prefix("itinavis-")
            .suffix(&format!(".{}", self.extension))
            .tempfile()?;
        io::copy(&mut input, &mut temp)?;
        Ok(temp.into_temp_path())
    }
}

#[cfg(windows)]
const HOST_MODE: &str = "--itinavis-wlx";

/// Call once before starting the desktop. The helper takes only the document
/// path, never a library name from the command line.
pub fn run_plugin_host() {
    #[cfg(windows)]
    {
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() != Some(std::ffi::OsStr::new(HOST_MODE)) {
            return;
        }
        let result = (|| -> io::Result<()> {
            let path = PathBuf::from(args.next().ok_or(io::ErrorKind::InvalidInput)?);
            if !path.is_absolute() || args.next().is_some() || !path.is_file() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let plugin = ViewerPlugin::for_file(&path)?
                .filter(|plugin| is_wlx(&plugin.program))
                .ok_or(io::ErrorKind::Unsupported)?;
            crate::wlx::show(&plugin.program, &path)
        })();
        let code = result.err().map(crate::wlx::exit_code).unwrap_or_default();
        std::process::exit(code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> PathBuf {
        std::env::temp_dir().join("Viewer with spaces.exe")
    }

    #[test]
    fn only_explicit_associations_launch() {
        let path = Path::new("remote.Report.PDF");
        assert!(ViewerPlugin::resolve(path, EXAMPLES).unwrap().is_none());
        let config = format!(
            "\u{feff} # setup\n djvu, pdf = {}\npdf=relative.exe",
            demo().display()
        );
        let plugin = ViewerPlugin::resolve(path, &config).unwrap().unwrap();
        assert_eq!(plugin.program, demo());
        assert!(
            ViewerPlugin::resolve(Path::new("no_ext"), &config)
                .unwrap()
                .is_none()
        );
        assert!(ViewerPlugin::resolve(path, "pdf=relative.exe").is_err());
        assert!(ViewerPlugin::resolve(path, "pdf").is_err());
    }

    #[test]
    fn remote_stream_is_complete_and_temporary() {
        let path = Path::new("/data/案内.PDF");
        let plugin = ViewerPlugin::resolve(path, &format!("pdf={}", demo().display()))
            .unwrap()
            .unwrap();
        let bytes = vec![0x42; crate::PREVIEW_LIMIT * 2];
        let temp = plugin.stage(bytes.as_slice()).unwrap();
        let local = temp.to_path_buf();
        assert_eq!(extension(&local), Some("PDF"));
        assert_eq!(fs::read(&local).unwrap(), bytes);
        drop(temp);
        assert!(!local.exists());
    }

    #[cfg(windows)]
    #[test]
    fn windows_rejects_batch_files_and_accepts_both_plugin_suffixes() {
        let path = Path::new("example.txt");
        assert!(ViewerPlugin::resolve(path, r"txt=C:\test\read.cmd").is_err());
        for suffix in ["wlx", "WLX64"] {
            let config = format!(r"txt=C:\test\reader.{suffix}");
            let plugin = ViewerPlugin::resolve(path, &config).unwrap().unwrap();
            assert!(is_wlx(&plugin.program));
        }
    }

    #[cfg(windows)]
    #[test]
    fn invalid_wlx_never_reads_the_remote_document() {
        struct Unread;
        impl Read for Unread {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                panic!("unexpected remote download");
            }
        }
        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("broken.wlx64");
        fs::write(&program, b"not a library").unwrap();
        let file = Path::new("/remote/path.txt");
        let plugin = ViewerPlugin::resolve(file, &format!("txt={}", program.display()))
            .unwrap()
            .unwrap();
        assert!(plugin.open(file, Some(Box::new(Unread))).is_err());
    }
}
