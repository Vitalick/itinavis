//! Only packaged installations participate. The UI and the detached installer
//! both verify the exact release asset before any installed file is changed.
use crate::Workspace;
use ring::{digest, signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

mod notification;
mod releases;
pub(crate) use releases::repository_url;
use releases::{CheckPhase, Offer, Source, check};
#[cfg(test)]
mod tests;
pub(super) use notification::{
    check_at_startup, check_from_menu, has_update_action, render_about_updates,
    render_update_action, render_update_result, set_automatic_checks,
};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux::Native;
#[cfg(target_os = "macos")]
use macos::Native;
#[cfg(windows)]
use windows::Native;

const KEY: &[u8; 32] = include_bytes!("../../../packaging/update.pub");
const REPOSITORY: &str = "Vitalick/itinavis";
const WORKER: &str = "--itinavis-apply-update";
const FAILURE: &str = "ITINAVIS_UPDATE_FAILED";
pub(super) const UPDATED: &str = "--itinavis-updated";
const MAX_PACKAGE: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug)]
struct Installation {
    launcher: PathBuf,
    suffix: &'static str,
}

trait Platform {
    fn detect(exe: &Path) -> Option<Installation>;
    fn install(target: &Installation, package: &Path) -> io::Result<()>;

    fn validate_profile(
        _target: &Installation,
        _workspace: Option<&Path>,
    ) -> Result<(), &'static str> {
        Ok(())
    }

    fn helper(_directory: &Path) -> io::Result<PathBuf> {
        std::env::current_exe()
    }

    fn cleanup() {}
    fn restart(_app: &mut Command, _directory: &Path) {}
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
struct Native;
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
impl Platform for Native {
    fn detect(_: &Path) -> Option<Installation> {
        None
    }
    fn install(_: &Installation, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[derive(Clone)]
enum ReleaseNotes {
    GitHub(String),
    Website { en: String, ru: String, zh: String },
}

impl ReleaseNotes {
    fn text(&self, language: &str) -> &str {
        match self {
            Self::GitHub(body) => return body,
            Self::Website { ru, .. } if language.starts_with("ru") && !ru.trim().is_empty() => ru,
            Self::Website { zh, .. } if language.starts_with("zh") && !zh.trim().is_empty() => zh,
            Self::Website { en, .. } => en,
        }
        .trim()
    }
}

#[derive(Clone)]
pub(super) struct Update {
    target: Installation,
    version: Version,
    size: u64,
    source: Source,
    notes: ReleaseNotes,
    signature: Vec<u8>,
    mirror: bool,
}

fn newer(version: &str) -> Option<Version> {
    let candidate = Version::parse(version).ok()?;
    (candidate.pre.is_empty()
        && candidate.build.is_empty()
        && candidate > Version::parse(env!("CARGO_PKG_VERSION")).ok()?)
    .then_some(candidate)
}

fn asset_name(version: &Version, target: &Installation) -> String {
    format!("Itinavis-{version}-stable-{}", target.suffix)
}

fn client() -> reqwest::Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .https_only(true)
        .user_agent(concat!("Itinavis/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(300))
        .build()
}

fn verify(mut file: impl Read, name: &str, sig: &[u8], key: &[u8]) -> io::Result<()> {
    let mut sha = digest::Context::new(&digest::SHA256);
    let mut block = [0; 65536];
    loop {
        let n = file.read(&mut block)?;
        if n == 0 {
            break;
        }
        sha.update(&block[..n]);
    }
    let hex: String = sha
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    verify_hash(&hex, name, sig, key)
}

fn verify_hash(hex: &str, name: &str, sig: &[u8], key: &[u8]) -> io::Result<()> {
    let message = format!("{hex}  {name}\n");
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(message.as_bytes(), sig)
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

#[derive(Serialize, Deserialize)]
struct Job {
    version: String,
    launcher: PathBuf,
    directory: PathBuf,
    signature: Vec<u8>,
    workspace: Option<PathBuf>,
}

struct Download {
    job: Job,
    directory: tempfile::TempDir,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DownloadPhase {
    Fetching(Source),
    Verifying,
}

impl Update {
    fn download(&self, report: impl Fn(DownloadPhase)) -> Result<Download, &'static str> {
        let http =
            releases::Http::new(Duration::from_secs(300)).map_err(|_| "update.download_error")?;
        self.download_with(&http, KEY, report)
    }

    fn download_with(
        &self,
        http: &releases::Http,
        key: &[u8],
        report: impl Fn(DownloadPhase),
    ) -> Result<Download, &'static str> {
        if !(1..=MAX_PACKAGE).contains(&self.size) {
            return Err("update.download_error");
        }
        let name = asset_name(&self.version, &self.target);
        let fetch = |source: Source| {
            report(DownloadPhase::Fetching(source));
            let response = http
                .get(&source.url(&self.version, &name))
                .map_err(|_| "update.download_error")?;
            self.stage(response, key, &report)
        };
        match fetch(self.source) {
            Err("update.download_error") if self.mirror => fetch(Source::GitHub),
            result => result,
        }
    }

    fn stage(
        &self,
        source: impl Read,
        key: &[u8],
        report: impl Fn(DownloadPhase),
    ) -> Result<Download, &'static str> {
        let directory = tempfile::Builder::new()
            .prefix("itinavis-update-")
            .tempdir()
            .map_err(|_| "update.download_error")?;
        let name = asset_name(&self.version, &self.target);
        let path = directory.path().join(&name);
        let mut file = File::create_new(&path).map_err(|_| "update.download_error")?;
        let count = io::copy(&mut source.take(self.size + 1), &mut file)
            .map_err(|_| "update.download_error")?;
        drop(file);
        if count != self.size {
            return Err("update.download_error");
        }
        let file = File::open(path).map_err(|_| "update.download_error")?;
        report(DownloadPhase::Verifying);
        verify(&file, &name, &self.signature, key).map_err(|_| "update.invalid")?;
        Ok(Download {
            job: Job {
                version: self.version.to_string(),
                launcher: self.target.launcher.clone(),
                directory: directory.path().to_owned(),
                signature: self.signature.clone(),
                workspace: itinavis_config::workspace().map(Path::to_owned),
            },
            directory,
        })
    }
}

impl Download {
    fn launch(self) -> io::Result<()> {
        // EOF is the release signal. Keeping the pipe open until process exit
        // lets layout persistence finish and releases Windows DLL locks first.
        static EXIT_PIPE: std::sync::OnceLock<std::process::ChildStdin> =
            std::sync::OnceLock::new();
        let data = serde_json::to_vec(&self.job)?;
        let mut child = Command::new(Native::helper(self.directory.path())?)
            .arg(WORKER)
            .stdin(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        pipe.write_all(&data)?;
        EXIT_PIPE
            .set(pipe)
            .map_err(|_| io::ErrorKind::AlreadyExists)?;
        let _ = self.directory.keep();
        Ok(())
    }
}

fn is_download_dir(directory: &Path) -> bool {
    directory.parent() == Some(std::env::temp_dir().as_path())
        && directory
            .file_name()
            .is_some_and(|n| n.as_encoded_bytes().starts_with(b"itinavis-update-"))
}

impl Job {
    fn apply(self) -> io::Result<()> {
        let version = newer(&self.version).ok_or(io::ErrorKind::InvalidInput)?;
        let target = Native::detect(&self.launcher).ok_or(io::ErrorKind::Unsupported)?;
        if target.launcher != self.launcher || !is_download_dir(&self.directory) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = asset_name(&version, &target);
        let path = self.directory.join(&name);
        let result = File::open(&path).and_then(|file| {
            verify(&file, &name, &self.signature, KEY)?;
            Native::validate_profile(&target, self.workspace.as_deref())
                .map_err(io::Error::other)?;
            Native::install(&target, &path)
        });
        let mut app = Command::new(&self.launcher);
        Native::restart(&mut app, &self.directory);
        if let Some(workspace) = self.workspace {
            app.arg("--workspace").arg(workspace);
        }
        if result.is_err() {
            app.env(FAILURE, version.to_string());
        } else {
            // Only this restart should announce the result. Child processes
            // (including terminals) would inherit an environment marker.
            app.env_remove(FAILURE)
                .arg(UPDATED)
                .arg(version.to_string());
        }
        let _ = fs::remove_file(path);
        let _ = fs::remove_dir(&self.directory);
        app.spawn()?;
        result
    }
}

pub(super) fn run_helper() {
    if std::env::args_os().nth(1).as_deref() == Some(WORKER.as_ref()) {
        let result = serde_json::from_reader::<_, Job>(io::stdin().lock().take(128 * 1024))
            .map_err(io::Error::from)
            .and_then(Job::apply);
        std::process::exit(i32::from(result.is_err()));
    }
    Native::cleanup();
}
