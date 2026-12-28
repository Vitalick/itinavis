//! Password protection for active settings. Only known application files
//! participate. Exports, SSH identities, OS credentials and arbitrary files
//! in a portable directory keep their own storage and protection rules.
mod cipher;
#[cfg(test)]
mod tests;
use cipher::{Key, Phase};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};
use zeroize::Zeroizing;

const MARKER: &str = "itinavis-settings.key";
const FILES: &[&str] = &[
    "appearance",
    "appearance.bak",
    "before-import-0.json",
    "before-import-1.json",
    "bookmarks.json",
    "local-shell.json",
    "login-accounts.json",
    "plugin-settings.json",
    "plugins-disabled.json",
    "quick-connect.json",
    "rename-presets.json",
    "search-presets.json",
    "ssh-profiles.json",
    "ssh-profiles.before-storage.json",
    "ssh-profiles.before-toml.json",
    "terminal-commands.json",
    "terminal-commands.pinned.json",
    "viewers.conf",
    "window.json",
    "workspace.json",
    "workspace.json.bak",
    "workspace.json.invalid",
    "workspaces.json",
];

struct Session {
    marker: Vec<u8>,
    key: Key,
}

static SESSIONS: LazyLock<Mutex<HashMap<PathBuf, Session>>> = LazyLock::new(Default::default);

/// The settings directory is resolved before any UI, plugins or CLI commands
/// start. Tests can use a separate temporary directory per profile.
#[derive(Clone)]
pub struct Protection {
    root: PathBuf,
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn file_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn read_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(data)
}

fn marker(root: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = root.join(MARKER);
    if file_exists(&file)? {
        read_limited(&file, 128).map(Some)
    } else {
        Ok(None)
    }
}

fn lock(root: &Path) -> io::Result<File> {
    fs::create_dir_all(root)?;
    let guard = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("itinavis-settings.lock"))?;
    guard.lock()?;
    Ok(guard)
}

fn encrypted(path: &Path) -> io::Result<bool> {
    let mut prefix = Vec::new();
    File::open(path)?
        .take(cipher::MAGIC.len() as u64)
        .read_to_end(&mut prefix)?;
    Ok(prefix == cipher::MAGIC)
}

impl Protection {
    pub fn current() -> io::Result<Self> {
        Self::for_settings(&crate::config_file("appearance")?)
    }

    pub fn for_settings(path: &Path) -> io::Result<Self> {
        let root = path
            .parent()
            .filter(|p| p.is_absolute())
            .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(Self {
            root: root.to_owned(),
        })
    }

    /// Check before initializing defaults. A missing key file must never
    /// turn an encrypted profile into an apparently empty writable one.
    pub fn required(&self) -> io::Result<bool> {
        if marker(&self.root)?.is_some() {
            return Ok(true);
        }
        for name in FILES {
            let path = self.root.join(name);
            if path.is_file() && encrypted(&path)? {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        Ok(false)
    }

    pub fn unlock(&self, password: &str) -> io::Result<()> {
        let bytes = marker(&self.root)?.ok_or_else(denied)?;
        let (phase, key) = cipher::unwrap(password, &bytes)?;
        let _guard = lock(&self.root)?;
        self.ensure_current(Some(&bytes))?;
        if phase == Phase::Protected {
            self.remember(key, bytes);
            Ok(())
        } else {
            self.convert(password, key, phase)
        }
    }

    fn ensure_current(&self, expected: Option<&Vec<u8>>) -> io::Result<()> {
        if marker(&self.root)?.as_ref() != expected {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok(())
    }

    fn remember(&self, key: Key, marker: Vec<u8>) {
        SESSIONS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(self.root.clone(), Session { key, marker });
    }

    /// Set, change or remove a password. Rotation rewraps the random data
    /// key, without exposing plaintext or rewriting the individual files.
    pub fn change_password(&self, current: &str, next: Option<&str>) -> io::Result<()> {
        let original = marker(&self.root)?;
        let (key, phase, password) = match (&original, next) {
            (None, Some(password)) if current.is_empty() => {
                (cipher::generate()?, Phase::Enabling, password)
            }
            (Some(data), _) => {
                let (phase, key) = cipher::unwrap(current, data)?;
                if phase != Phase::Protected {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                match next {
                    Some(password) => (key, Phase::Protected, password),
                    None => (key, Phase::Removing, current),
                }
            }
            _ => return Err(denied()),
        };
        let wrapped = cipher::wrap(password, phase, &key)?;
        let _guard = lock(&self.root)?;
        self.ensure_current(original.as_ref())?;
        if phase == Phase::Protected {
            crate::replace(&self.root.join(MARKER), &wrapped)?;
            self.remember(key, wrapped);
            return Ok(());
        }
        // Validate every file before changing the first one. A pending
        // marker makes an interrupted conversion resumable on next unlock.
        for name in FILES {
            let path = self.root.join(name);
            if !file_exists(&path)? {
                continue;
            }
            let bytes = Zeroizing::new(fs::read(path)?);
            if phase == Phase::Removing {
                let _data = Zeroizing::new(cipher::decrypt(&key, name, &bytes)?);
            } else if bytes.starts_with(cipher::MAGIC) {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        crate::replace(&self.root.join(MARKER), &wrapped)?;
        self.convert(password, key, phase)
    }

    fn convert(&self, password: &str, key: Key, phase: Phase) -> io::Result<()> {
        for name in FILES {
            let path = self.root.join(name);
            if !file_exists(&path)? {
                continue;
            }
            let bytes = Zeroizing::new(fs::read(&path)?);
            if bytes.starts_with(cipher::MAGIC) {
                let data = Zeroizing::new(cipher::decrypt(&key, name, &bytes)?);
                if phase == Phase::Removing {
                    crate::replace(&path, &data)?;
                }
            } else if phase == Phase::Enabling {
                crate::replace(&path, &cipher::encrypt(&key, name, &bytes)?)?;
            }
        }
        let marker = self.root.join(MARKER);
        if phase == Phase::Removing {
            fs::remove_file(marker)?;
            SESSIONS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&self.root);
        } else {
            let bytes = cipher::wrap(password, Phase::Protected, &key)?;
            crate::replace(&marker, &bytes)?;
            self.remember(key, bytes);
        }
        Ok(())
    }
}

fn managed(path: &Path) -> Option<(&Path, &str)> {
    let name = path.file_name()?.to_str()?;
    FILES.contains(&name).then_some((path.parent()?, name))
}

fn active_key(root: &Path) -> io::Result<Option<Key>> {
    let bytes = marker(root)?;
    let sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    match (sessions.get(root), bytes) {
        (None, None) => Ok(None),
        (Some(session), Some(bytes)) if session.marker == bytes => Ok(Some(session.key.clone())),
        _ => Err(denied()),
    }
}

pub(super) fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let Some((root, name)) = managed(path) else {
        return read_limited(path, limit);
    };
    let key = active_key(root)?;
    if let Some(key) = key {
        let bytes = read_limited(path, limit.saturating_add(cipher::OVERHEAD as u64))?;
        cipher::decrypt(&key, name, &bytes)
    } else {
        let bytes = read_limited(path, limit)?;
        if bytes.starts_with(cipher::MAGIC) {
            return Err(denied());
        }
        Ok(bytes)
    }
}

pub(super) fn write(path: &Path, data: &[u8], create: bool) -> io::Result<()> {
    let mut guard = None;
    let encrypted;
    let data = if let Some((root, name)) = managed(path) {
        guard = Some(lock(root)?);
        if let Some(key) = active_key(root)? {
            encrypted = cipher::encrypt(&key, name, data)?;
            &encrypted
        } else {
            if path.is_file() && self::encrypted(path)? {
                return Err(denied());
            }
            data
        }
    } else {
        data
    };
    let result = if create {
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(data)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path)?;
        Ok(())
    } else {
        crate::replace(path, data)
    };
    drop(guard);
    result
}
