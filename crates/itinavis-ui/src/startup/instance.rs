//! One desktop writer per workspace. The file lock is authoritative, even
//! if a crash left a stale socket address or startup is still asking for a password.
use crate::{Workspace, settings::config_file};
use async_channel::{Receiver, Sender};
use gpui_kit::{App, Global, TaskExt};
use itinavis_files::{LocalFiles, Location};
use std::{
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};
#[cfg(windows)]
use windows::Native;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(unix)]
use unix::Native;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;

trait DesktopInstance {
    fn socket_root() -> io::Result<PathBuf>;
    fn secure_directory(_builder: &mut tempfile::Builder<'_, '_>) {}
    fn folder_bytes(folder: &Path) -> Vec<u8>;
    fn folder(bytes: Vec<u8>) -> io::Result<PathBuf>;
    fn allow_activation(_stream: &UnixStream) {}
    fn can_open_target(_stream: &UnixStream) -> bool {
        true
    }
    fn watch_reopen(_sender: Sender<Open>, _cx: &mut App) {}
}

const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_PATH_BYTES: usize = 128 * 1024;
const PREFIX: &str = "itinavis-";
const ID_LENGTH: usize = 16;

#[derive(Debug, PartialEq, Eq)]
enum Open {
    Empty,
    Folder(PathBuf),
    Server(u64),
}

impl Open {
    fn show(self, cx: &mut App) {
        let Some(owner) = Workspace::workspaces(cx)
            .filter(|w| !w.read(cx).layout_finished)
            .max_by_key(|w| Some(w.read(cx).handle) == cx.active_window())
        else {
            return;
        };
        let handle = owner.read(cx).handle;
        cx.activate(true);
        let _ = handle.update(cx, |_, win, cx| {
            owner.update(cx, |w, cx| match self {
                Self::Empty => w.new_window(None, win, cx),
                Self::Folder(path) => {
                    let folder = Location {
                        source: Arc::new(LocalFiles),
                        path,
                    };
                    Workspace::workspace_window(folder, cx).detach_and_log_err(cx);
                }
                Self::Server(id) => {
                    win.activate_window();
                    w.open_saved_profile(id, win, cx);
                }
            });
        });
    }

    // A nonzero ID requests a saved server. Otherwise the optional path is
    // encoded in the launcher's native representation, including non-UTF-8 names.
    fn send(&self, mut stream: UnixStream) -> io::Result<()> {
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let (id, path) = match self {
            Self::Server(id) => (*id, Vec::new()),
            Self::Folder(path) => (0, Native::folder_bytes(path)),
            Self::Empty => (0, Vec::new()),
        };
        if path.len() > MAX_PATH_BYTES {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Native::allow_activation(&stream);
        stream.write_all(&id.to_le_bytes())?;
        stream.write_all(&(path.len() as u32).to_le_bytes())?;
        stream.write_all(&path)?;
        let mut accepted = [0];
        stream.read_exact(&mut accepted)?;
        if accepted != [1] {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn receive(stream: &mut UnixStream) -> io::Result<Self> {
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let mut server = [0; 8];
        let mut length = [0; 4];
        stream.read_exact(&mut server)?;
        stream.read_exact(&mut length)?;
        match (
            u64::from_le_bytes(server),
            u32::from_le_bytes(length) as usize,
        ) {
            (0, 0) => Ok(Self::Empty),
            _ if !Native::can_open_target(stream) => Err(io::ErrorKind::PermissionDenied.into()),
            (id, 0) => Ok(Self::Server(id)),
            (0, length) if length <= MAX_PATH_BYTES => {
                let mut bytes = vec![0; length];
                stream.read_exact(&mut bytes)?;
                let folder = Native::folder(bytes)?;
                if folder.is_absolute() {
                    return Ok(Self::Folder(folder));
                }
                Err(io::ErrorKind::InvalidInput.into())
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
}

pub(crate) struct Instance {
    _lock: File,
    address: PathBuf,
    directory: TempDir,
    sender: Sender<Open>,
    receiver: Receiver<Open>,
}

impl Global for Instance {}

impl Instance {
    pub(crate) fn launch(path: &Path) -> io::Result<Option<Self>> {
        let request = match super::server() {
            Some(id) => Open::Server(id),
            None if super::explicit_folder() => Open::Folder(path.to_owned()),
            None => Open::Empty,
        };
        Self::acquire(config_file("itinavis-window")?, Some(request))
    }

    pub(crate) fn after_restart(cx: &mut App) -> io::Result<()> {
        // The UAC parent releases its lock only after receiving the ready message.
        let instance = Self::acquire(config_file("itinavis-window")?, None)?
            .ok_or(io::ErrorKind::AlreadyExists)?;
        instance.listen(cx);
        Ok(())
    }

    fn acquire(address: PathBuf, request: Option<Open>) -> io::Result<Option<Self>> {
        let root = address.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(root)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(address.with_extension("lock"))?;
        let start = Instant::now();
        loop {
            match lock.try_lock() {
                Ok(()) => return Self::bind(lock, address).map(Some),
                Err(TryLockError::Error(e)) => return Err(e),
                Err(TryLockError::WouldBlock) => {}
            }
            if let Some(request) = &request
                && let Ok(stream) = Self::connect(&address)
            {
                // Never retry after sending. A lost acknowledgement must not
                // create a second window or repeat an explicit login.
                request.send(stream)?;
                return Ok(None);
            }
            if start.elapsed() >= TIMEOUT {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    fn connect(address: &Path) -> io::Result<UnixStream> {
        let mut name = String::new();
        File::open(address)?.take(64).read_to_string(&mut name)?;
        if !name.strip_prefix(PREFIX).is_some_and(|id| {
            id.len() == ID_LENGTH && id.bytes().all(|b| b.is_ascii_alphanumeric())
        }) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        UnixStream::connect(Native::socket_root()?.join(name).join("ui"))
    }

    fn bind(lock: File, address: PathBuf) -> io::Result<Self> {
        // Keep the socket path short even for a deeply nested portable profile.
        let mut builder = tempfile::Builder::new();
        Native::secure_directory(&mut builder);
        let directory = builder
            .prefix(PREFIX)
            .rand_bytes(ID_LENGTH)
            .tempdir_in(Native::socket_root()?)?;
        let listener = UnixListener::bind(directory.path().join("ui"))?;
        let (sender, receiver) = async_channel::bounded(64);
        let name = directory
            .path()
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(io::ErrorKind::InvalidData)?;
        let mut temp = tempfile::NamedTempFile::new_in(address.parent().unwrap())?;
        temp.write_all(name.as_bytes())?;
        temp.persist(&address)?;
        let requests = sender.clone();
        thread::Builder::new()
            .name("window-requests".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if requests.is_closed() {
                        break;
                    }
                    let Ok(mut stream) = stream else { continue };
                    if let Ok(request) = Open::receive(&mut stream)
                        && requests.try_send(request).is_ok()
                    {
                        let _ = stream.write_all(&[1]);
                    }
                }
            })?;
        Ok(Self {
            _lock: lock,
            address,
            directory,
            sender,
            receiver,
        })
    }

    pub(crate) fn listen(self, cx: &mut App) {
        Native::watch_reopen(self.sender.clone(), cx);
        let requests = self.receiver.clone();
        cx.set_global(self);
        // AppKit can terminate the process without dropping GPUI globals.
        cx.on_app_quit(|cx| {
            cx.remove_global::<Self>();
            std::future::ready(())
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Ok(request) = requests.recv().await {
                cx.update(|cx| request.show(cx));
            }
        })
        .detach();
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.sender.close();
        let _ = fs::remove_file(&self.address);
        // Wake the blocking accept before the temporary directory is removed.
        let _ = UnixStream::connect(self.directory.path().join("ui"));
    }
}
