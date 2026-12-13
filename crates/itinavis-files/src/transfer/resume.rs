//! Durable local staging. A journal never authorizes replacing a destination.
//! It can only reopen a matching private sibling after verifying the prefix.
use super::{CopyProgress, CountingReader, Entry, Path, PathBuf, Read, io, local};
use std::fs;
use std::io::Write;
use std::sync::{Arc, atomic::Ordering::Relaxed};

#[derive(Clone, Debug)]
pub struct PartialCopy {
    pub stage: PathBuf,
    pub identity: u128,
    pub confirmed: u64,
}

pub trait LocalJournal: Send + Sync {
    fn recovering(&self) -> bool;
    fn partial(&self, source: &Path, target: &Path) -> io::Result<Option<PartialCopy>>;
    fn record(&self, source: &Path, target: &Path, piece: &PartialCopy) -> io::Result<()>;
}

impl CopyProgress {
    /// Attach a single local copy journal before running its manifest. The
    /// worker takes ownership so completed UI history retains only counters.
    pub fn track_local_copy(&self, journal: Arc<dyn LocalJournal>) -> io::Result<()> {
        let mut slot = self.journal.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        *slot = Some(journal);
        Ok(())
    }
}

pub(super) fn compare_prefix(
    mut source: impl Read,
    mut target: impl Read,
    mut len: u64,
    progress: &CopyProgress,
) -> io::Result<()> {
    let (mut a, mut b) = (vec![0; 65536], vec![0; 65536]);
    while len > 0 {
        progress.checkpoint()?;
        let n = len.min(a.len() as u64) as usize;
        source.read_exact(&mut a[..n])?;
        target.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Prefix mismatch",
            ));
        }
        len -= n as u64;
    }
    Ok(())
}

fn private_sibling(stage: &Path, target: &Path) -> bool {
    stage != target
        && stage.parent() == target.parent()
        && stage
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|s| s.strip_prefix(".itinavis-"))
            .and_then(|s| s.strip_suffix(".part"))
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c == b'-' || c.is_ascii_hexdigit()))
}

fn open(stage: &Path, new: bool) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create_new(new);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(0);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if !new && !fs::symlink_metadata(stage)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let file = options.open(stage)?;
    file.try_lock().map_err(io::Error::other)?;
    Ok(file)
}

pub(super) fn write(
    journal: &dyn LocalJournal,
    source: &Entry,
    target: &Path,
    proposed: PathBuf,
    reader: &mut CountingReader<'_>,
) -> io::Result<PathBuf> {
    let partial = journal.partial(&source.path, target)?;
    let stage = partial.as_ref().map_or(proposed, |p| p.stage.clone());
    if !private_sibling(&stage, target) || stage == source.path {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut file = open(&stage, partial.is_none())?;
    let identity = local::handle_id(&file, true)?;
    let mut piece = PartialCopy {
        stage: stage.clone(),
        identity,
        confirmed: 0,
    };
    if let Some(saved) = partial {
        let len = file.metadata()?.len();
        if saved.identity != identity
            || len < saved.confirmed
            || len > source.size.ok_or(io::ErrorKind::InvalidData)?
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // A crash can leave bytes after the last synced boundary. Never count
        // those bytes until the complete current prefix has been compared.
        compare_prefix(&mut reader.input, &mut file, len, reader.progress)?;
        reader.remaining = source.size.map(|n| n - len);
        reader.progress.bytes.fetch_add(len, Relaxed);
        piece.confirmed = len;
    }
    let save = |f: &fs::File, p: &PartialCopy| {
        f.sync_data()?;
        journal.record(&source.path, target, p)
    };
    let result = (|| {
        save(&file, &piece)?;
        let mut bytes = piece.confirmed;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            bytes += n as u64;
            if bytes - piece.confirmed >= 8 * 1024 * 1024 {
                piece.confirmed = bytes;
                save(&file, &piece)?;
            }
        }
        file.sync_all()?;
        if local::handle_id(&file, true)? != identity || file.metadata()?.len() != bytes {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    })();
    drop(file);
    if local::identity(&stage)? != identity {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if result.is_err() && reader.progress.cancelled() {
        let _ = fs::remove_file(&stage);
    }
    result.map(|()| stage)
}
