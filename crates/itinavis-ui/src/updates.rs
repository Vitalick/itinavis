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
#[cfg(test)]
mod tests;
pub(super) use notification::{
    check_at_startup, check_now, has_update_action, render_about_updates, render_error,
    render_update_action,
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
const REPOSITORY: &str = "https://github.com/Vitalick/itinavis/releases/download";
const LATEST: &str = "https://api.github.com/repos/Vitalick/itinavis/releases/latest";
const WORKER: &str = "--itinavis-apply-update";
const FAILURE: &str = "ITINAVIS_UPDATE_FAILED";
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

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
}

#[derive(Clone)]
pub(super) struct Update {
    target: Installation,
    version: Version,
    size: u64,
    signed: bool,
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

impl Release {
    fn select(self, target: Installation) -> Option<Update> {
        if self.draft || self.prerelease {
            return None;
        }
        let version = newer(self.tag_name.strip_prefix('v')?)?;
        let name = asset_name(&version, &target);
        let size = self.assets.iter().find(|asset| asset.name == name)?.size;
        let sig = format!("{name}.sig");
        let signed = self.assets.iter().any(|asset| asset.name == sig);
        Some(Update {
            target,
            version,
            size,
            signed,
        })
    }
}

fn client() -> reqwest::Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .https_only(true)
        .user_agent(concat!("Itinavis/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .build()
}

fn check() -> Result<Option<Update>, &'static str> {
    let target = itinavis_config::installation_exe()
        .ok()
        .and_then(|exe| Native::detect(&exe))
        .ok_or("update.unsupported")?;
    Native::validate_profile(&target, itinavis_config::workspace())?;
    let response = client()
        .map_err(|_| "update.check_error")?
        .get(LATEST)
        .timeout(Duration::from_secs(20))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| "update.check_error")?;
    let release = serde_json::from_reader::<_, Release>(response.take(1024 * 1024))
        .map_err(|_| "update.check_error")?;
    Ok(release.select(target))
}

fn verify(mut file: &File, name: &str, sig: &[u8], key: &[u8]) -> io::Result<()> {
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

impl Update {
    fn download(&self) -> Result<Download, &'static str> {
        if !self.signed {
            return Err("update.unsigned");
        }
        if !(1..=MAX_PACKAGE).contains(&self.size) {
            return Err("update.download_error");
        }
        let name = asset_name(&self.version, &self.target);
        let url = format!("{REPOSITORY}/v{}/{name}", self.version);
        let client = client().map_err(|_| "update.download_error")?;
        let mut sig = Vec::new();
        client
            .get(format!("{url}.sig"))
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|_| "update.unsigned")?
            .take(65)
            .read_to_end(&mut sig)
            .map_err(|_| "update.download_error")?;
        if sig.len() != 64 {
            return Err("update.invalid");
        }
        let response = client
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|_| "update.download_error")?;
        self.stage(response, sig)
    }

    fn stage(&self, source: impl Read, signature: Vec<u8>) -> Result<Download, &'static str> {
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
        verify(&file, &name, &signature, KEY).map_err(|_| "update.invalid")?;
        Ok(Download {
            job: Job {
                version: self.version.to_string(),
                launcher: self.target.launcher.clone(),
                directory: directory.path().to_owned(),
                signature,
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
            app.env(FAILURE, "1");
        } else {
            app.env_remove(FAILURE);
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
