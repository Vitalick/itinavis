use super::{Entry, Kind, Location};
use std::{
    ffi::OsStr,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
};

/// Never reinterpret a remote file name as a drive, device, stream or path.
pub fn child_path(folder: &Path, name: &OsStr) -> io::Result<PathBuf> {
    if Path::new(name).file_name() != Some(name) || name.as_encoded_bytes().contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(windows)]
    {
        let s = name.to_string_lossy();
        let base = s
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        let device = base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
        if s.contains([':', '*', '?', '"', '<', '>', '|'])
            || s.ends_with(['.', ' '])
            || s.chars().any(char::is_control)
            || device
            || matches!(
                base.as_str(),
                "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
            )
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    Ok(folder.join(name))
}

#[derive(Default)]
pub struct CopyProgress {
    bytes: AtomicU64,
    files: AtomicU64,
    folders: AtomicU64,
    total: AtomicU64,
    ready: AtomicBool,
    control: Mutex<Control>,
    wake: Condvar,
}

#[derive(Default, PartialEq, Eq)]
enum Control {
    #[default]
    Running,
    Paused,
    Cancelled,
}

impl CopyProgress {
    /// Files published and folders created, excluding any unfinished item.
    pub fn completed(&self) -> (u64, u64) {
        (self.files.load(Relaxed), self.folders.load(Relaxed))
    }

    pub fn bytes(&self) -> (u64, Option<u64>) {
        (
            self.bytes.load(Relaxed),
            self.ready.load(Relaxed).then(|| self.total.load(Relaxed)),
        )
    }
    pub fn cancel(&self) {
        *self.control.lock().unwrap_or_else(|e| e.into_inner()) = Control::Cancelled;
        self.wake.notify_all();
    }
    pub fn cancelled(&self) -> bool {
        *self.control.lock().unwrap_or_else(|e| e.into_inner()) == Control::Cancelled
    }
    pub fn paused(&self) -> bool {
        *self.control.lock().unwrap_or_else(|e| e.into_inner()) == Control::Paused
    }
    pub fn set_paused(&self, paused: bool) {
        let mut state = self.control.lock().unwrap_or_else(|e| e.into_inner());
        if *state != Control::Cancelled {
            *state = if paused {
                Control::Paused
            } else {
                Control::Running
            };
            if !paused {
                self.wake.notify_all();
            }
        }
    }
    /// Blocks only the transfer's own worker, with no locks held during file I/O.
    pub fn checkpoint(&self) -> io::Result<()> {
        let state = self.control.lock().unwrap_or_else(|e| e.into_inner());
        let state = self
            .wake
            .wait_while(state, |s| *s == Control::Paused)
            .unwrap_or_else(|e| e.into_inner());
        // io::copy retries Interrupted, so cancellation must use a different kind.
        if *state == Control::Cancelled {
            Err(io::ErrorKind::ConnectionAborted.into())
        } else {
            Ok(())
        }
    }
}

struct CountingReader<'a> {
    input: Box<dyn Read + Send>,
    progress: &'a CopyProgress,
    remaining: Option<u64>,
}

impl Read for CountingReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.progress.checkpoint()?;
        let n = self.input.read(buf)?;
        self.progress.checkpoint()?;
        if let Some(remaining) = &mut self.remaining {
            if !buf.is_empty() && n == 0 && *remaining != 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            *remaining = remaining
                .checked_sub(n as u64)
                .ok_or(io::ErrorKind::InvalidData)?;
        }
        self.progress.bytes.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

/// Plan before writing so that the destination never becomes part of the scan.
/// Existing items are never replaced. Cancellation keeps completed files.
pub fn copy_items(
    source: &Location,
    items: Vec<Entry>,
    dest: &Location,
    progress: &CopyProgress,
) -> io::Result<()> {
    let mut pending: Vec<_> = items
        .into_iter()
        .rev()
        .map(|e| (e, source.path.clone(), dest.path.clone()))
        .collect();
    let mut plan = Vec::new();
    let mut total = 0u64;
    let mut known = true;
    while let Some((item, parent, target)) = pending.pop() {
        progress.checkpoint()?;
        if item.path.parent() != Some(&parent) || item.kind == Kind::Other {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = item.path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let path = child_path(&target, name)?;
        if item.kind == Kind::Folder {
            if Arc::ptr_eq(&source.source, &dest.source) && dest.path.starts_with(&item.path)
                || !source.source.is_remote()
                    && !dest.source.is_remote()
                    && dest
                        .path
                        .canonicalize()?
                        .starts_with(item.path.canonicalize()?)
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if source.source.is_link(&item.path)? {
                return Err(io::ErrorKind::Unsupported.into());
            }
            for child in source.source.list_tree(&item.path)? {
                pending.push((child, item.path.clone(), path.clone()));
            }
        } else if let Some(size) = item.size {
            total = total.saturating_add(size);
        } else {
            known = false;
        }
        plan.push((item, path));
    }
    progress.total.store(total, Relaxed);
    progress.ready.store(known, Relaxed);
    for (item, path) in plan {
        progress.checkpoint()?;
        let result = if item.kind == Kind::Folder {
            dest.source.create_dir(&path)
        } else {
            let mut reader = CountingReader {
                input: source.source.open(&item.path)?,
                progress,
                remaining: item.size,
            };
            dest.source.write_new(&path, &mut reader)
        };
        result.map_err(|e| io::Error::new(e.kind(), format!("{} · {e}", path.display())))?;
        if item.kind == Kind::Folder {
            progress.folders.fetch_add(1, Relaxed);
        } else {
            progress.files.fetch_add(1, Relaxed);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LocalFiles;

    #[test]
    fn paused_reader_can_resume_or_cancel_without_losing_its_offset() {
        use std::{sync::mpsc, time::Duration};
        for cancel in [false, true] {
            let progress = CopyProgress::default();
            let mut reader = CountingReader {
                input: Box::new(&b"first second"[..]),
                progress: &progress,
                remaining: Some(12),
            };
            reader.read_exact(&mut [0; 6]).unwrap();
            progress.set_paused(true);
            std::thread::scope(|scope| {
                let (tx, rx) = mpsc::channel();
                scope.spawn(move || {
                    let mut rest = String::new();
                    tx.send(reader.read_to_string(&mut rest).map(|_| rest))
                        .unwrap();
                });
                assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
                assert_eq!(progress.bytes().0, 6);
                if cancel {
                    progress.cancel();
                }
                progress.set_paused(false);
                let result = rx.recv_timeout(Duration::from_secs(2)).unwrap();
                if cancel {
                    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::ConnectionAborted);
                } else {
                    assert_eq!(result.unwrap(), "second");
                    assert_eq!(progress.bytes().0, 12);
                }
            });
        }
    }

    #[test]
    fn rejects_paths_and_reserved_names() {
        for name in ["..", ".", "a/b", "/absolute", ""] {
            assert!(child_path(Path::new("root"), name.as_ref()).is_err());
        }
        #[cfg(windows)]
        for name in ["a:b", "LPT3.txt", "NUL", r"..\x", "foo."] {
            assert!(child_path(Path::new("root"), name.as_ref()).is_err());
        }
    }

    #[test]
    fn truncated_source_does_not_publish_a_partial_copy() {
        let root = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let from = Location {
            source: Arc::new(LocalFiles),
            path: root.path().into(),
        };
        let path = root.path().join("sample");
        std::fs::write(&path, b"original").unwrap();
        let items = from.source.list(&from.path).unwrap();
        std::fs::write(&path, b"short").unwrap();
        let to = from.at(target.path().into());
        let progress = CopyProgress::default();
        let error = copy_items(&from, items, &to, &progress).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(progress.completed(), (0, 0));
        assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    fn recursive_batch_is_counted_and_never_overwrites() {
        let root = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let from = Location {
            source: Arc::new(LocalFiles),
            path: root.path().to_owned(),
        };
        let to = from.at(target.path().to_owned());
        std::fs::create_dir(root.path().join("d")).unwrap();
        std::fs::write(root.path().join("d/a"), b"123").unwrap();
        std::fs::write(root.path().join("b"), b"45").unwrap();
        let items = from.source.list(&from.path).unwrap();
        let p = CopyProgress::default();
        copy_items(&from, items.clone(), &to, &p).unwrap();
        assert_eq!(p.bytes(), (5, Some(5)));
        assert_eq!(p.completed(), (2, 1));
        assert_eq!(std::fs::read(target.path().join("d/a")).unwrap(), b"123");
        assert_eq!(
            copy_items(&from, items.clone(), &to, &p)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(copy_items(&from, items.clone(), &from.at(root.path().join("d")), &p).is_err());
        p.cancel();
        assert_eq!(
            copy_items(&from, items, &to, &p).unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted
        );
    }
}
