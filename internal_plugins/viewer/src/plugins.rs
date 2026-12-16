//! Explicit per-user associations. Directory browsing and quick preview never run a viewer.
use crate::{Format, Preview, read_prefix};
use itinavis_viewer_sdk as sdk;
use std::{
    fs,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

const EXAMPLES: &str = r"# md,markdown=itinavis-viewer-v1|plugins/itinavis-outline/itinavis-outline
# csv,tsv,jsonl,ndjson=itinavis-viewer-v1|plugins/itinavis-table/itinavis-table
# flow=itinavis-viewer-v3|plugins/flow-syntax/flow-syntax
# pdf,djvu=C:\Viewers\reader.wlx64
# log=C:\Viewers\text.exe
# txt=/opt/viewers/text
";

/// Returns the per-user viewer associations file, independent of the current folder.
pub fn plugin_config_path() -> io::Result<PathBuf> {
    itinavis_config::config_file("viewers.conf")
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

#[derive(Clone, Debug)]
pub struct ViewerPlugin {
    program: PathBuf,
    extension: String,
    protocol: Option<&'static str>,
}

fn extension(path: &Path) -> Option<&str> {
    path.extension()?.to_str()
}

fn is_wlx(path: &Path) -> bool {
    extension(path)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wlx") || ext.eq_ignore_ascii_case("wlx64"))
}

// Keep existing F3 rules working after an in-place upgrade. Only the two
// shipped SDK helpers moved. An existing or custom program always wins.
fn relocated_viewer(program: &Path, app: &Path) -> Option<PathBuf> {
    let name = program.file_name()?;
    let bundled = ["itinavis-outline", "itinavis-table"].iter().any(|stem| {
        name == std::ffi::OsStr::new(&format!("{stem}{}", std::env::consts::EXE_SUFFIX))
    });
    let plugins = app.join("plugins");
    let mut beside_app = program.parent() == Some(app) || program.parent() == Some(&plugins);
    if cfg!(target_os = "macos") && app.ends_with("Itinavis.app/Contents/MacOS") {
        beside_app |= program.parent() == app.ancestors().nth(3);
    }
    if !bundled || !beside_app {
        return None;
    }
    let directory = plugins.join(program.file_stem()?);
    // On Unix the new plugin directory has the same path as the old executable.
    match program.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Ok(meta) if program == directory && meta.is_dir() => {}
        _ => return None,
    }
    let flat = plugins.join(name);
    let nested = directory.join(name);
    [flat, nested].into_iter().find(|path| path.is_file())
}

impl ViewerPlugin {
    /// Resolve only declarative syntax associations. Never starts a process.
    pub fn syntax_for_file(file: &Path) -> Option<&'static str> {
        itinavis_plugins::registry()
            .addons()
            .iter()
            .find_map(|addon| {
                let token = addon.syntax.as_deref()?;
                (addon.kind == "viewer" && addon.matches_path(file)).then_some(token)
            })
    }

    /// Resolve the first explicitly configured association. A missing file or
    /// unknown extension leaves the built-in viewer in charge.
    pub fn for_file(file: &Path) -> io::Result<Option<Self>> {
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Viewer) {
            return Ok(None);
        }
        let registry = itinavis_plugins::registry();
        let fallback = || {
            registry
                .addons()
                .iter()
                .filter(|a| !matches!(a.adapter.as_deref(), Some("manual" | "wlx")))
                .find_map(|a| Self::from_addon(a, file))
        };
        match fs::read_to_string(plugin_config_path()?) {
            Ok(config) => {
                let mut selected = Self::resolve(file, &config)?;
                if let Some(plugin) = &mut selected
                    && plugin.is_preview()
                    && let Ok(exe) = itinavis_config::installation_exe()
                    && let Some(app) = exe.parent()
                {
                    if let Some(moved) = relocated_viewer(&plugin.program, app) {
                        plugin.program = moved;
                    } else if let Some(stem @ ("itinavis-outline" | "itinavis-table")) =
                        plugin.program.file_stem().and_then(|s| s.to_str())
                        && !plugin.program.exists()
                        && [
                            app.to_owned(),
                            app.join("plugins"),
                            app.join("plugins").join(stem),
                        ]
                        .iter()
                        .any(|dir| plugin.program.parent() == Some(dir.as_path()))
                    {
                        // Old stock F3 associations fall through to native readers.
                        selected = None;
                    }
                }
                Ok(selected
                    .or_else(fallback)
                    .filter(|p| registry.viewer_enabled(&p.program)))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(fallback()),
            Err(e) => Err(e),
        }
    }

    pub fn from_addon(addon: &itinavis_plugins::Addon, file: &Path) -> Option<Self> {
        (addon.kind == "viewer" && addon.can_launch() && addon.matches_path(file)).then(|| Self {
            program: addon.program.clone(),
            extension: extension(file).unwrap_or_default().into(),
            protocol: match addon.adapter.as_deref() {
                Some("wlx") => None,
                Some("syntax") => Some(sdk::SYNTAX_VERSION),
                _ => Some(sdk::VERSION),
            },
        })
    }

    /// Resolve a file name against trusted viewer configuration. An association
    /// authorizes execution of the configured program on explicit user request.
    ///
    /// # Errors
    /// Returns an error for malformed configuration or unsupported viewers.
    pub fn resolve(file: &Path, config: &str) -> io::Result<Option<Self>> {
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
            let viewer = viewer.trim();
            let (protocol, program) = match viewer.split_once('|') {
                Some((version, path)) if !Path::new(viewer).is_absolute() => {
                    let protocol = [sdk::VERSION, sdk::BLOCKS_VERSION, sdk::SYNTAX_VERSION]
                        .into_iter()
                        .find(|&v| v == version)
                        .ok_or(io::ErrorKind::Unsupported)?;
                    (
                        Some(protocol),
                        itinavis_config::plugin_path(Path::new(path))?,
                    )
                }
                _ => (None, PathBuf::from(viewer)),
            };
            if !program.is_absolute() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            // In particular, never route file names through a command interpreter.
            if is_wlx(&program) {
                if protocol.is_some() || !cfg!(windows) {
                    return Err(io::ErrorKind::Unsupported.into());
                }
            } else if cfg!(windows)
                && !extension(&program).is_some_and(|s| s.eq_ignore_ascii_case("exe"))
            {
                return Err(io::ErrorKind::Unsupported.into());
            }
            return Ok(Some(Self {
                program,
                extension: ext.to_owned(),
                protocol,
            }));
        }
        Ok(None)
    }

    /// Whether this association returns an in-app preview using the SDK.
    pub fn is_preview(&self) -> bool {
        self.protocol.is_some()
    }

    /// Run a trusted preview plugin on a worker. Only a temporary file with
    /// the first [crate::PREVIEW_LIMIT] bytes is passed to the executable.
    ///
    /// # Errors
    /// Rejects external viewers, I/O errors, timeouts and invalid responses.
    pub fn preview(&self, input: impl Read) -> io::Result<Preview> {
        self.preview_while(input, || true)
    }

    /// Cancel the helper when the originating pane no longer needs its result.
    pub fn preview_while(
        &self,
        input: impl Read,
        active: impl Fn() -> bool,
    ) -> io::Result<Preview> {
        self.document_while(input, active)
            .map(|(preview, _)| preview)
    }

    /// Accept text (v1), source-linked blocks (v2) or source highlighting (v3).
    pub fn document_while(
        &self,
        input: impl Read,
        active: impl Fn() -> bool,
    ) -> io::Result<(Preview, Option<crate::document::Document>)> {
        use crate::document::{Document, Row, Style};
        let protocol = self.protocol.ok_or(io::ErrorKind::InvalidInput)?;
        if !active() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let (bytes, truncated) = read_prefix(input)?;
        let temp = self.stage(bytes.as_slice(), None)?;
        let mut command = itinavis_plugins::helper_command(&self.program);
        command
            .current_dir(self.program.parent().ok_or(io::ErrorKind::InvalidInput)?)
            .arg(protocol)
            .arg(std::path::absolute(&temp)?)
            .arg(if truncated { "truncated" } else { "complete" });
        let output = run_preview(command, Duration::from_secs(5), active)?;
        if protocol == sdk::SYNTAX_VERSION {
            let (source, syntax) = sdk::decode_syntax(&output, &bytes, truncated)?;
            return Ok((
                Preview {
                    body: source.to_owned(),
                    format: Format::Syntax(syntax),
                    truncated,
                },
                None,
            ));
        }
        if protocol == sdk::BLOCKS_VERSION {
            let (title, blocks) = sdk::decode_blocks(&output, &bytes)?;
            let source =
                crate::text_fragment(&bytes, truncated).ok_or(io::ErrorKind::InvalidData)?;
            let rows = blocks
                .into_iter()
                .map(|b| Row {
                    text: b.text,
                    line: b.start,
                    end_line: Some(b.end),
                    style: match b.kind {
                        sdk::BlockKind::Heading => Style::Heading(2),
                        sdk::BlockKind::Code => Style::Code,
                        sdk::BlockKind::Quote => Style::Quote,
                        sdk::BlockKind::Paragraph => Style::Paragraph,
                    },
                    ..Row::default()
                })
                .collect();
            return Ok((
                Preview {
                    body: source.to_owned(),
                    format: Format::Text,
                    truncated,
                },
                Some(Document {
                    title,
                    rows,
                    prefix_blocks: truncated,
                    ..Default::default()
                }),
            ));
        }
        let (name, body) = sdk::decode(&output)?;
        Ok((
            Preview {
                body,
                format: Format::Custom(name),
                truncated,
            },
            None,
        ))
    }

    /// Run a trusted viewer, blocking until it exits. Call on a worker thread.
    /// Pass a stream for remote files and None only for a local path. Changes
    /// to the temporary copy are discarded when the viewer process exits.
    pub fn open(&self, file: &Path, remote: Option<Box<dyn Read + Send>>) -> io::Result<()> {
        self.open_limited(file, remote, None)
    }

    /// Do not launch an external application with a partial file. A stale
    /// listing can report a smaller size than the actual remote object.
    pub fn open_limited(
        &self,
        file: &Path,
        remote: Option<Box<dyn Read + Send>>,
        budget: Option<u64>,
    ) -> io::Result<()> {
        if self.is_preview() || extension(file).unwrap_or_default() != self.extension {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(windows)]
        if is_wlx(&self.program) {
            crate::wlx::check_architecture(&self.program)?;
        }
        let temp;
        let path = if let Some(input) = remote {
            temp = self.stage(input, budget)?;
            temp.as_ref()
        } else {
            file
        };
        let path = std::path::absolute(path)?;
        if !fs::metadata(&path)?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut command = itinavis_plugins::helper_command(&self.program);
        #[cfg(windows)]
        if is_wlx(&self.program) {
            command = itinavis_plugins::helper_command(&std::env::current_exe()?);
            itinavis_plugins::compat::worker_environment(&mut command);
            command.arg(HOST_MODE);
            if let Some(addon) = itinavis_plugins::registry()
                .addons()
                .iter()
                .find(|a| a.adapter.as_deref() == Some("wlx") && a.program == self.program)
            {
                command.arg(&addon.id);
            }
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

    fn stage(&self, mut input: impl Read, budget: Option<u64>) -> io::Result<tempfile::TempPath> {
        let mut temp = tempfile::Builder::new()
            .prefix("itinavis-")
            .suffix(&format!(".{}", self.extension))
            .tempfile()?;
        if let Some(budget) = budget {
            // Read at most one extra byte to distinguish exact EOF from a
            // changed file. Nothing past the consent threshold goes to disk.
            if io::copy(&mut input.by_ref().take(budget), &mut temp)? == budget
                && input.read(&mut [0])? != 0
            {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
        } else {
            io::copy(&mut input, &mut temp)?;
        }
        Ok(temp.into_temp_path())
    }
}

const MAX_HELPERS: usize = 4;
static HELPERS: AtomicUsize = AtomicUsize::new(0);

struct Permit;

impl Permit {
    fn acquire() -> io::Result<Self> {
        HELPERS
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < MAX_HELPERS).then_some(n + 1)
            })
            .map(|_| Self)
            .map_err(|_| io::ErrorKind::WouldBlock.into())
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        HELPERS.fetch_sub(1, Ordering::Relaxed);
    }
}

fn run_preview(
    mut command: Command,
    timeout: Duration,
    active: impl Fn() -> bool,
) -> io::Result<Vec<u8>> {
    if !active() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let _permit = Permit::acquire()?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    // A pipe can stay open indefinitely if a descendant inherits stdout.
    let mut output = tempfile::tempfile()?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    loop {
        let error = match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(io::Error::other(status.to_string())),
            Ok(None) if !active() => io::ErrorKind::Interrupted.into(),
            Ok(None) if started.elapsed() >= timeout => io::ErrorKind::TimedOut.into(),
            Ok(None) => match output.metadata() {
                Ok(meta) if meta.len() > sdk::OUTPUT_LIMIT as u64 => {
                    io::ErrorKind::InvalidData.into()
                }
                Ok(_) => {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                }
                Err(error) => error,
            },
            Err(error) => error,
        };
        child.kill()?;
        child.wait()?;
        return Err(error);
    }
    output.rewind()?;
    let mut bytes = Vec::new();
    output
        .take(sdk::OUTPUT_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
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
            itinavis_plugins::compat::init_worker()?;
            let first = args.next().ok_or(io::ErrorKind::InvalidInput)?;
            let (id, path) = match args.next() {
                Some(path) => (
                    Some(
                        first
                            .into_string()
                            .map_err(|_| io::ErrorKind::InvalidInput)?,
                    ),
                    PathBuf::from(path),
                ),
                None => (None, PathBuf::from(first)),
            };
            if !path.is_absolute() || args.next().is_some() || !path.is_file() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let plugin = if let Some(id) = id {
                itinavis_plugins::registry()
                    .addons()
                    .iter()
                    .find(|a| a.id == id && a.adapter.as_deref() == Some("wlx"))
                    .and_then(|a| ViewerPlugin::from_addon(a, &path))
            } else {
                ViewerPlugin::for_file(&path)?
            }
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
    fn portable_viewer_rules_are_anchored_to_the_application_and_opt_in() {
        let exe = std::env::current_exe().unwrap();
        for (file, name) in [
            ("test.md", "itinavis-outline"),
            ("data.csv", "itinavis-table"),
        ] {
            let file = Path::new(file);
            assert!(ViewerPlugin::resolve(file, EXAMPLES).unwrap().is_none());
            let rules = EXAMPLES.replace("# ", "");
            let viewer = ViewerPlugin::resolve(file, &rules).unwrap().unwrap();
            assert!(viewer.is_preview());
            assert_eq!(
                viewer.program,
                exe.with_file_name("plugins")
                    .join(name)
                    .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
            );
        }
        for invalid in [
            "md=plugins/app.exe",
            "md=itinavis-viewer-v1|plugins/../app.exe",
        ] {
            assert!(ViewerPlugin::resolve(Path::new("x.md"), invalid).is_err());
        }
    }

    #[test]
    fn legacy_rules_follow_only_missing_bundled_viewers() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path();
        let plugins = app.join("plugins");
        fs::create_dir(&plugins).unwrap();
        for name in ["itinavis-outline", "itinavis-table", "other"] {
            let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            let old = app.join(&name);
            let moved = plugins.join(&name);
            assert!(relocated_viewer(&old, app).is_none());
            fs::write(&moved, []).unwrap();
            assert_eq!(
                relocated_viewer(&old, app),
                name.starts_with("itinavis-").then_some(moved)
            );
            assert!(relocated_viewer(&app.join("custom").join(name), app).is_none());
            fs::write(&old, []).unwrap();
            assert!(relocated_viewer(&old, app).is_none());
        }
    }

    #[test]
    fn both_legacy_layouts_find_the_viewer_next_to_its_manifest() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path();
        let dir = app.join("plugins/itinavis-outline");
        fs::create_dir_all(&dir).unwrap();
        let name = format!("itinavis-outline{}", std::env::consts::EXE_SUFFIX);
        let nested = dir.join(&name);
        fs::write(&nested, []).unwrap();
        for from in [app.join(&name), app.join("plugins").join(&name)] {
            assert_eq!(relocated_viewer(&from, app).as_ref(), Some(&nested));
        }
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
        assert!(!plugin.is_preview());
        assert!(plugin.preview(io::empty()).is_err());
        assert!(
            ViewerPlugin::resolve(Path::new("no_ext"), &config)
                .unwrap()
                .is_none()
        );
        assert!(ViewerPlugin::resolve(path, "pdf=relative.exe").is_err());
        assert!(ViewerPlugin::resolve(path, "pdf").is_err());
    }

    #[test]
    fn preview_requires_a_supported_version_and_an_absolute_executable() {
        let file = Path::new("remote.MD");
        let config = format!("txt,md={}|{}", sdk::VERSION, demo().display());
        let plugin = ViewerPlugin::resolve(file, &config).unwrap().unwrap();
        assert!(plugin.is_preview());
        assert_eq!(plugin.program, demo());
        assert_eq!(
            plugin.open(file, None).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );

        for protocol in [sdk::BLOCKS_VERSION, sdk::SYNTAX_VERSION] {
            let rule = format!("md={protocol}|{}", demo().display());
            assert_eq!(
                ViewerPlugin::resolve(file, &rule)
                    .unwrap()
                    .unwrap()
                    .protocol,
                Some(protocol)
            );
        }
        for version in ["itinavis-viewer-v4", "itinavis-viewer-v1 ", ""] {
            let config = format!("md={version}|{}", demo().display());
            assert_eq!(
                ViewerPlugin::resolve(file, &config).unwrap_err().kind(),
                io::ErrorKind::Unsupported
            );
        }
        for program in [
            PathBuf::from("relative.exe"),
            demo().with_extension("wlx64"),
        ] {
            let config = format!("md={}|{}", sdk::VERSION, program.display());
            assert!(ViewerPlugin::resolve(file, &config).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn pipe_inside_a_legacy_absolute_path_is_preserved() {
        let plugin = ViewerPlugin::resolve(Path::new("notes.md"), "md=/opt/a|b")
            .unwrap()
            .unwrap();
        assert!(!plugin.is_preview());
        assert_eq!(plugin.program, Path::new("/opt/a|b"));
    }

    #[test]
    fn preview_stops_helpers_that_hang_or_overflow_stdout() {
        const MODE: &str = "ITINAVIS_TEST_PREVIEW_HELPER";
        if let Some(mode) = std::env::var_os(MODE) {
            if mode == "overflow" {
                io::stdout()
                    .write_all(&vec![b'x'; sdk::OUTPUT_LIMIT + 1])
                    .unwrap();
                io::stdout().flush().unwrap();
            }
            thread::sleep(Duration::from_secs(10));
            return;
        }
        for (mode, millis, kind) in [
            ("hang", 100, io::ErrorKind::TimedOut),
            ("cancel", 5000, io::ErrorKind::Interrupted),
            ("overflow", 5000, io::ErrorKind::InvalidData),
        ] {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "plugins::tests::preview_stops_helpers_that_hang_or_overflow_stdout",
                ])
                .env(MODE, mode);
            let started = Instant::now();
            assert_eq!(
                run_preview(command, Duration::from_millis(millis), || {
                    mode != "cancel" || started.elapsed() < Duration::from_millis(100)
                })
                .unwrap_err()
                .kind(),
                kind
            );
        }
        let mut permits: Vec<_> = (0..MAX_HELPERS)
            .map(|_| Permit::acquire().unwrap())
            .collect();
        assert_eq!(
            Permit::acquire().err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        permits.pop();
        assert!(Permit::acquire().is_ok());
    }

    #[test]
    fn remote_stream_is_complete_and_temporary() {
        let path = Path::new("/data/案内.PDF");
        let plugin = ViewerPlugin::resolve(path, &format!("pdf={}", demo().display()))
            .unwrap()
            .unwrap();
        let bytes = vec![0x42; crate::PREVIEW_LIMIT * 2];
        let temp = plugin
            .stage(bytes.as_slice(), Some(bytes.len() as u64))
            .unwrap();
        let local = temp.to_path_buf();
        assert_eq!(extension(&local), Some("PDF"));
        assert_eq!(fs::read(&local).unwrap(), bytes);
        drop(temp);
        assert!(!local.exists());
    }

    #[test]
    fn larger_than_advertised_external_file_stops_before_launch() {
        let file = Path::new("remote.txt");
        let plugin = ViewerPlugin::resolve(file, &format!("txt={}", demo().display()))
            .unwrap()
            .unwrap();
        let mut input = io::Cursor::new(vec![b'x'; 65_536]);
        let error = plugin.stage(&mut input, Some(1024)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(input.position(), 1025);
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
