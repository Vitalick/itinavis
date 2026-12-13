//! Only native copy jobs are serialized. No endpoints, credential contexts,
//! command lines, delete intentions or replacement approvals are persisted.
use super::super::*;
use itinavis_files::{
    Kind,
    transfer::{LocalJournal, PartialCopy},
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;
#[cfg(test)]
mod tests;

const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Stamp {
    id: String,
    size: Option<u64>,
    modified: Option<SystemTime>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u8,
    source: PathBuf,
    target: PathBuf,
    source_id: String,
    target_id: String,
    selected: Vec<PathBuf>,
    tree: BTreeMap<PathBuf, Stamp>,
    name: Option<String>,
    include: String,
    exclude: String,
    preserve_time: bool,
    preserve_attributes: bool,
}

#[derive(Serialize, Deserialize)]
struct Piece {
    source: PathBuf,
    target: PathBuf,
    stage: PathBuf,
    id: String,
    confirmed: u64,
}

pub(in crate::transfer) struct Ticket {
    dir: PathBuf,
    _lease: File,
    plan: Plan,
    resumed: AtomicBool,
}

fn local(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .to_str()
            .is_none_or(|s| s.chars().any(char::is_control))
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    true
}

fn directory(path: &Path) -> io::Result<String> {
    if !local(path)
        || !LocalFiles
            .transfer_info(path)?
            .is_some_and(|e| e.kind == Kind::Folder)
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    for p in path.ancestors() {
        if LocalFiles.is_link(p)? {
            return Err(ErrorKind::InvalidInput.into());
        }
    }
    Ok(LocalFiles
        .transfer_id(path)?
        .ok_or(ErrorKind::Unsupported)?
        .to_string())
}

fn tree(m: &Manifest) -> io::Result<BTreeMap<PathBuf, Stamp>> {
    m.entries()
        .iter()
        .map(|e| {
            let path = e
                .path
                .strip_prefix(&m.source.path)
                .map_err(|_| ErrorKind::InvalidInput)?;
            if path.to_str().is_none()
                || e.kind == Kind::File && (e.size.is_none() || e.metadata.modified.is_none())
            {
                return Err(ErrorKind::Unsupported.into());
            }
            Ok((
                path.to_owned(),
                Stamp {
                    id: m
                        .reviewed_id(&e.path)
                        .ok_or(ErrorKind::Unsupported)?
                        .to_string(),
                    size: e.size,
                    modified: e.metadata.modified,
                },
            ))
        })
        .collect()
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<T> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_BYTES || LocalFiles.is_link(path)? {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn lease(dir: &Path) -> io::Result<File> {
    let path = dir.join("lock");
    let file = File::options()
        .read(true)
        .write(true)
        .truncate(false)
        .create(true)
        .open(path)?;
    file.try_lock().map_err(|e| match e {
        fs::TryLockError::WouldBlock => ErrorKind::WouldBlock.into(),
        fs::TryLockError::Error(e) => e,
    })?;
    Ok(file)
}

impl Ticket {
    pub(super) fn eligible(work: &Transfer) -> bool {
        work.action == TaskAction::Copy
            && work.manifest.source.source.local_staging()
            && local(&work.manifest.source.path)
            && work
                .target
                .as_ref()
                .is_some_and(|f| f.source.local_staging() && local(&f.path))
    }

    pub(super) fn create(root: &Path, work: &Transfer) -> io::Result<Self> {
        if !Self::eligible(work) {
            return Err(ErrorKind::Unsupported.into());
        }
        let m = &work.manifest;
        let target = work
            .target
            .as_ref()
            .ok_or(ErrorKind::InvalidInput)?
            .path
            .clone();
        let source = m.source.path.clone();
        let source_id = directory(&source)?;
        let target_id = directory(&target)?;
        if m.reviewed_id(&source).map(|id| id.to_string()).as_ref() != Some(&source_id) {
            return Err(ErrorKind::InvalidData.into());
        }
        let plan = Plan {
            version: 1,
            selected: m
                .entries()
                .iter()
                .filter(|e| e.path.parent() == Some(&source))
                .map(|e| e.path.clone())
                .collect(),
            tree: tree(m)?,
            source,
            target,
            source_id,
            target_id,
            name: work.options.name.clone(),
            include: work.options.include.clone(),
            exclude: work.options.exclude.clone(),
            preserve_attributes: work.options.preserve_attributes,
            preserve_time: work.options.preserve_time,
        };
        let bytes = serde_json::to_vec(&plan)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(ErrorKind::FileTooLarge.into());
        }
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let id = format!(
            "{:x}-{:x}-{:x}",
            std::process::id(),
            std::time::UNIX_EPOCH
                .elapsed()
                .unwrap_or_default()
                .as_nanos(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        );
        let dir = root.join(id);
        fs::create_dir_all(root)?;
        fs::create_dir(&dir)?;
        let lock = lease(&dir)?;
        itinavis_config::write_config(&dir.join("task.json"), &bytes)?;
        Ok(Self {
            dir,
            _lease: lock,
            plan,
            resumed: AtomicBool::new(false),
        })
    }

    pub(super) fn scan(root: &Path) -> io::Result<(Vec<Arc<Self>>, usize)> {
        let mut tickets = vec![];
        let mut invalid = 0;
        if !root.try_exists()? {
            return Ok((tickets, 0));
        }
        for entry in fs::read_dir(root)? {
            let item = entry?;
            let dir = item.path();
            let name = item.file_name();
            if !item.file_type()?.is_dir()
                || !name
                    .as_encoded_bytes()
                    .iter()
                    .all(|c| c.is_ascii_hexdigit() || *c == b'-')
                || LocalFiles.is_link(&dir)?
                || !dir.join("task.json").try_exists()?
            {
                continue;
            }
            let lock = match lease(&dir) {
                Ok(f) => f,
                Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
                Err(_) => {
                    invalid += 1;
                    continue;
                }
            };
            let plan: Plan = match read(&dir.join("task.json")) {
                Ok(p) => p,
                Err(_) => {
                    invalid += 1;
                    continue;
                }
            };
            if plan.version != 1
                || !local(&plan.source)
                || !local(&plan.target)
                || plan.selected.is_empty()
                || plan
                    .selected
                    .iter()
                    .any(|p| !local(p) || p.parent() != Some(&plan.source))
            {
                invalid += 1;
                continue;
            }
            tickets.push(Arc::new(Self {
                dir,
                _lease: lock,
                plan,
                resumed: AtomicBool::new(true),
            }));
        }
        Ok((tickets, invalid))
    }

    pub(super) fn summary(&self) -> String {
        let p = &self.plan;
        let names = p
            .selected
            .iter()
            .take(3)
            .filter_map(|s| s.file_name())
            .map(|s| s.to_string_lossy())
            .collect::<Vec<_>>()
            .join(", ");
        let mut line = format!(
            "{} · {names} ({})\n{} → {}",
            label("tx_recovery"),
            p.tree.len(),
            p.source.display(),
            p.target.display()
        );
        if let Some(name) = &p.name {
            line.push_str(&format!(" · {name}"))
        }
        line
    }

    pub(super) fn resume(&self) -> io::Result<Transfer> {
        let p = &self.plan;
        if directory(&p.source)? != p.source_id || directory(&p.target)? != p.target_id {
            return Err(ErrorKind::InvalidData.into());
        }
        let items = p
            .selected
            .iter()
            .map(|path| {
                LocalFiles
                    .transfer_info(path)?
                    .ok_or_else(|| io::Error::from(ErrorKind::NotFound))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let location = |path: &Path| Location {
            source: Arc::new(LocalFiles),
            path: path.to_owned(),
        };
        let manifest = Manifest::scan(location(&p.source), items, &CopyProgress::default())?;
        if tree(&manifest)? != p.tree {
            return Err(ErrorKind::InvalidData.into());
        }
        self.resumed.store(true, Ordering::Relaxed);
        Ok(Transfer {
            manifest: Arc::new(manifest),
            target: Some(location(&p.target)),
            action: TaskAction::Copy,
            queued: true,
            options: Options {
                name: p.name.clone(),
                include: p.include.clone(),
                exclude: p.exclude.clone(),
                collision: Collision::Ask,
                verify: true,
                preserve_time: p.preserve_time,
                preserve_attributes: p.preserve_attributes,
            },
        })
    }

    /// Never remove a partial file, source or published file when forgetting.
    pub(super) fn forget(&self) -> io::Result<()> {
        fs::remove_file(self.dir.join("task.json"))?;
        let _ = fs::remove_file(self.dir.join("partial.json"));
        let _ = fs::remove_file(self.dir.join("lock"));
        let _ = fs::remove_dir(&self.dir);
        Ok(())
    }
}

impl LocalJournal for Ticket {
    fn recovering(&self) -> bool {
        self.resumed.load(Ordering::Relaxed)
    }
    fn partial(&self, source: &Path, target: &Path) -> io::Result<Option<PartialCopy>> {
        let file = self.dir.join("partial.json");
        if !file.try_exists()? {
            return Ok(None);
        }
        let piece: Piece = read(&file)?;
        if source != piece.source
            || target != piece.target
            || piece.stage.parent() != target.parent()
            || !piece.stage.try_exists()?
        {
            return Ok(None);
        }
        Ok(Some(PartialCopy {
            stage: piece.stage,
            identity: piece.id.parse().map_err(|_| ErrorKind::InvalidData)?,
            confirmed: piece.confirmed,
        }))
    }
    fn record(&self, source: &Path, target: &Path, piece: &PartialCopy) -> io::Result<()> {
        settings::write_json(
            &self.dir.join("partial.json"),
            &Piece {
                source: source.to_owned(),
                target: target.to_owned(),
                stage: piece.stage.clone(),
                id: piece.identity.to_string(),
                confirmed: piece.confirmed,
            },
        )
    }
}
