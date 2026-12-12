use super::{Entry, Kind, Location};
use std::{
    ffi::OsStr,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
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
    total: AtomicU64,
    ready: AtomicBool,
    cancelled: AtomicBool,
}

impl CopyProgress {
    pub fn bytes(&self) -> (u64, Option<u64>) {
        (
            self.bytes.load(Relaxed),
            self.ready.load(Relaxed).then(|| self.total.load(Relaxed)),
        )
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Relaxed)
    }
    fn check(&self) -> io::Result<()> {
        // io::copy retries Interrupted, so cancellation must use a different kind.
        if self.cancelled() {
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
        self.progress.check()?;
        let n = self.input.read(buf)?;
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
        progress.check()?;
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
        progress.check()?;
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
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LocalFiles;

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
        let error = copy_items(&from, items, &to, &CopyProgress::default()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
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
