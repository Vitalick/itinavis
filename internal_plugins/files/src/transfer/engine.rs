//! Capture the exact tree before confirmation. A worker owns one decision cache.
use super::{
    CopyProgress, CountingReader, Decision, Entry, Issue, Kind, Location, Outcome, Question,
    child_path,
};
use std::{
    collections::BTreeMap,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    Move,
    Delete,
    Recycle,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Collision {
    #[default]
    Ask,
    Skip,
    KeepBoth,
    /// For callers without an interactive UI.
    Fail,
}

#[derive(Default, Clone)]
pub struct Options {
    pub name: Option<String>,
    pub include: String,
    pub exclude: String,
    pub collision: Collision,
    pub verify: bool,
    pub preserve_time: bool,
    pub preserve_attributes: bool,
}

pub struct Manifest {
    pub source: Location,
    entries: Vec<Entry>,
    selected: usize,
    folders: Vec<PathBuf>,
    identities: BTreeMap<PathBuf, Option<u128>>,
    root_id: Option<u128>,
    pub total: Option<u64>,
    pub protected: bool,
}

impl Manifest {
    /// The exact filesystem object included in the reviewed transfer.
    pub fn reviewed_id(&self, path: &Path) -> Option<u128> {
        if path == self.source.path {
            return self.root_id;
        }
        self.identities.get(path).copied().flatten()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn scan(source: Location, items: Vec<Entry>, progress: &CopyProgress) -> io::Result<Self> {
        if items.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let selected = items.len();
        let root_id = source.source.transfer_id(&source.path)?;
        let folders = items
            .iter()
            .filter(|e| e.kind == Kind::Folder)
            .map(|e| e.path.clone())
            .collect();
        let mut pending = items
            .into_iter()
            .rev()
            .map(|e| (e, source.path.clone()))
            .collect::<Vec<_>>();
        let mut entries = Vec::new();
        let mut identities = BTreeMap::new();
        let mut total = Some(0u64);
        let mut protected = false;
        while let Some((mut item, parent)) = pending.pop() {
            progress.checkpoint()?;
            if item.path.parent() != Some(&parent) || identities.contains_key(&item.path) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if item.kind == Kind::Other || source.source.is_link(&item.path)? {
                return Err(path_error(&item.path, io::ErrorKind::Unsupported.into()));
            }
            if parent == source.path || !source.source.is_remote() {
                let fresh = source
                    .source
                    .transfer_info(&item.path)?
                    .ok_or_else(|| path_error(&item.path, io::ErrorKind::NotFound.into()))?;
                // Directory listings can cache timestamps. Use the no-follow stat
                // as the version being shown and confirmed, including its time.
                if item.kind != fresh.kind || (item.kind == Kind::File && item.size != fresh.size) {
                    let kind = if item.kind == Kind::File && fresh.size < item.size {
                        io::ErrorKind::UnexpectedEof
                    } else {
                        io::ErrorKind::InvalidData
                    };
                    return Err(path_error(&item.path, kind.into()));
                }
                item = fresh;
            }
            protected |= item.system || read_only(&item);
            if item.kind == Kind::Folder {
                let children = source
                    .source
                    .list_tree(&item.path)
                    .map_err(|e| path_error(&item.path, e))?;
                pending.extend(children.into_iter().rev().map(|e| (e, item.path.clone())));
            } else {
                total = total.zip(item.size).and_then(|(a, b)| a.checked_add(b));
            }
            identities.insert(item.path.clone(), source.source.transfer_id(&item.path)?);
            entries.push(item);
        }
        Ok(Self {
            source,
            entries,
            selected,
            folders,
            identities,
            root_id,
            total,
            protected,
        })
    }

    /// Counts and known bytes are available even if a queued job is cancelled before starting.
    pub fn prepare(&self, progress: &CopyProgress) {
        if progress.batch.load(Relaxed) {
            return;
        }
        progress.total.store(self.total.unwrap_or(0), Relaxed);
        progress.ready.store(self.total.is_some(), Relaxed);
        progress
            .stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .count = self.entries.len();
    }

    pub fn execute(
        &self,
        action: Action,
        target: Option<&Location>,
        options: &Options,
        progress: &CopyProgress,
    ) -> io::Result<()> {
        self.run(action, target, options, progress, None)
    }

    /// Copy one file over an explicitly approved destination revision without
    /// ever prompting. A target that disappeared or changed invalidates approval.
    pub fn replace_matching(
        &self,
        dest: &Location,
        expected: &Entry,
        expected_id: Option<u128>,
        options: &Options,
        progress: &CopyProgress,
    ) -> io::Result<()> {
        if self.entries.len() != 1
            || self.entries[0].kind != Kind::File
            || expected.kind != Kind::File
            || options.collision != Collision::Fail
            || !options.matches(&self.entries[0])
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.run(
            Action::Copy,
            Some(dest),
            options,
            progress,
            Some((expected, expected_id)),
        )
    }

    fn run(
        &self,
        action: Action,
        target: Option<&Location>,
        options: &Options,
        progress: &CopyProgress,
        approved: Option<(&Entry, Option<u128>)>,
    ) -> io::Result<()> {
        progress.checkpoint()?;
        if action != Action::Copy
            && self.source.source.publication() == crate::Publication::ReadOnly
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if let Some(dest) = target {
            match dest.source.publication() {
                crate::Publication::ReadOnly => return Err(io::ErrorKind::PermissionDenied.into()),
                crate::Publication::Conditional
                    if options.preserve_time || options.preserve_attributes =>
                {
                    return Err(io::ErrorKind::Unsupported.into());
                }
                _ => {}
            }
        }
        if self.selected > 1 && options.name.is_some() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if action == Action::Recycle && !self.source.source.can_recycle() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        self.prepare(progress);
        let mut worker = Worker {
            manifest: self,
            journal: progress
                .journal
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
            action,
            options,
            progress,
            answers: Vec::new(),
            parents: BTreeMap::new(),
            approved,
        };
        match (action, target) {
            (Action::Delete | Action::Recycle, None) => {
                for item in self.entries.iter().rev() {
                    progress.checkpoint()?;
                    worker.current(item);
                    if worker.remove(item, None)? {
                        worker.completed(item, None, true);
                    }
                }
            }
            (Action::Copy | Action::Move, Some(dest)) => worker.transfer(dest)?,
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
        Ok(())
    }
}

fn path_error(path: &Path, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{} · {e}", path.display()))
}

fn same_version(a: &Entry, b: &Entry) -> bool {
    a.kind == b.kind && (a.kind != Kind::File || a.size == b.size) && a.metadata == b.metadata
}

// Do not rely on an unlink or replace to enforce file protection. On Windows,
// std can retry removal with FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.
fn read_only(entry: &Entry) -> bool {
    entry.kind == Kind::File
        && (entry
            .metadata
            .attributes
            .is_some_and(|flags| flags & 1 != 0)
            || entry.metadata.permissions.is_some_and(|p| p & 0o222 == 0))
}

struct Worker<'a> {
    manifest: &'a Manifest,
    journal: Option<Arc<dyn super::LocalJournal>>,
    action: Action,
    options: &'a Options,
    progress: &'a CopyProgress,
    answers: Vec<(Issue, Kind, String, Decision)>,
    parents: BTreeMap<PathBuf, u128>,
    approved: Option<(&'a Entry, Option<u128>)>,
}

enum Step {
    Copied,
    Renamed,
    Merged,
    Skip,
    Retry,
    Changed,
}

impl Worker<'_> {
    fn check_destination_parent(&mut self, dest: &Location, path: &Path) -> io::Result<()> {
        check_parents(dest, path)?;
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        self.check_directory_id(dest, parent)
    }

    fn check_directory_id(&mut self, dest: &Location, folder: &Path) -> io::Result<()> {
        if let Some(id) = dest.source.transfer_id(folder)?
            && *self.parents.entry(folder.to_owned()).or_insert(id) != id
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn current(&self, item: &Entry) {
        let mut stats = self
            .progress
            .stats
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        stats.current.clone_from(&item.path);
        stats.file = (item.kind == Kind::File && self.action != Action::Delete)
            .then(|| (self.progress.bytes.load(Relaxed), item.size));
    }

    fn completed(&self, item: &Entry, target: Option<&Path>, instant: bool) {
        let p = self.progress;
        if item.kind == Kind::File {
            p.files.fetch_add(1, Relaxed);
            if instant {
                p.bytes.fetch_add(item.size.unwrap_or_default(), Relaxed);
            }
        } else {
            p.folders.fetch_add(1, Relaxed);
        }
        p.record(item, target, Outcome::Completed, String::new());
    }

    fn check_source(&self, item: &Entry) -> io::Result<()> {
        let source = &self.manifest.source;
        check_parents(source, &item.path)?;
        let Some(current) = source.source.transfer_info(&item.path)? else {
            if item.kind == Kind::Folder
                && source.source.virtual_directories()
                && self.manifest.identities[&item.path].is_none()
            {
                return Ok(());
            }
            return Err(io::ErrorKind::NotFound.into());
        };
        if current.kind != item.kind
            || source.source.transfer_id(&source.path)? != self.manifest.root_id
            || (item.kind == Kind::File && !same_version(item, &current))
            || source.source.transfer_id(&item.path)? != self.manifest.identities[&item.path]
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn decide(&mut self, question: Question, changed: bool) -> io::Result<Decision> {
        // SFTP v3 maps many different server statuses to ErrorKind::Other.
        // Include the description so one skip does not silence unrelated errors.
        if !changed
            && let Some((_, _, _, choice)) =
                self.answers
                    .iter()
                    .rev()
                    .find(|(issue, kind, detail, choice)| {
                        *issue == question.issue
                            && *kind == question.item.kind
                            && *detail == question.detail
                            && question.allows(choice)
                    })
        {
            return Ok(choice.clone());
        }
        let issue = question.issue;
        let kind = question.item.kind;
        let reply = self.progress.ask(question.clone()).inspect_err(|_| {
            if !matches!(issue, Issue::RemoveAfterCopy(_)) {
                self.progress.record(
                    &question.item,
                    question.target.as_deref(),
                    Outcome::Cancelled,
                    question.detail.clone(),
                );
            }
        })?;
        if reply.all
            && matches!(
                reply.decision,
                Decision::Merge
                    | Decision::Replace
                    | Decision::KeepBoth
                    | Decision::Skip
                    | Decision::Newer
            )
        {
            self.answers
                .push((issue, kind, question.detail, reply.decision.clone()));
        }
        Ok(reply.decision)
    }

    fn failure(
        &mut self,
        item: &Entry,
        target: Option<&Path>,
        error: io::Error,
        copied: bool,
    ) -> io::Result<Decision> {
        self.progress.checkpoint()?;
        if self.options.collision == Collision::Fail {
            return Err(path_error(&item.path, error));
        }
        let issue = if copied {
            Issue::RemoveAfterCopy(error.kind())
        } else {
            Issue::Failure(error.kind())
        };
        let choice = self.decide(
            Question {
                id: 0,
                issue,
                item: item.clone(),
                target: target.map(Path::to_owned),
                existing: None,
                local_target: false,
                detail: error.to_string(),
            },
            false,
        )?;
        if choice == Decision::Retry {
            self.progress
                .record(item, target, Outcome::Retried, error.to_string());
        } else if choice == Decision::Skip {
            self.progress.record(
                item,
                target,
                if copied {
                    Outcome::KeptSource
                } else {
                    Outcome::Failed
                },
                error.to_string(),
            );
        }
        Ok(choice)
    }

    fn verify_published(&mut self, item: &Entry, dest: &Location, path: &Path) -> io::Result<()> {
        self.check_destination_parent(dest, path)?;
        let published = dest
            .source
            .transfer_info(path)?
            .ok_or(io::ErrorKind::NotFound)?;
        if item.kind == Kind::Folder && published.kind == Kind::Folder {
            return self.check_directory_id(dest, path);
        }
        let id = dest.source.transfer_id(path)?;
        if item.kind != Kind::File
            || published.kind != Kind::File
            || item.size.is_some() && item.size != published.size
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // A copy-backed move always checks the final bytes before unlinking.
        // A same-size replacement is not detectable from SFTP v3 metadata alone.
        self.compare(item, dest, path)?;
        self.check_destination_parent(dest, path)?;
        if !dest
            .source
            .transfer_info(path)?
            .is_some_and(|e| same_version(&e, &published))
            || dest.source.transfer_id(path)? != id
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn remove(&mut self, item: &Entry, copy: Option<(&Location, &Path)>) -> io::Result<bool> {
        let source = &self.manifest.source;
        loop {
            let generation = self.progress.ready_generation()?;
            let result = (|| {
                self.check_source(item)?;
                if read_only(item) {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                if let Some((dest, path)) = copy {
                    self.verify_published(item, dest, path)?;
                    self.check_source(item)?;
                }
                if item.kind == Kind::Folder && !source.source.list_tree(&item.path)?.is_empty() {
                    // May include a skipped child or an item created after confirmation.
                    self.progress.record(
                        item,
                        None,
                        Outcome::Skipped,
                        io::ErrorKind::DirectoryNotEmpty.to_string(),
                    );
                    return Ok(Some(false));
                }
                if !self.progress.still_ready(generation)? {
                    return Ok(None);
                }
                if self.action == Action::Recycle {
                    source.source.recycle(&item.path)?;
                } else {
                    source.source.remove_checked(
                        &item.path,
                        item.kind,
                        self.manifest.identities[&item.path],
                    )?;
                }
                Ok(Some(true))
            })();
            match result {
                Ok(None) => continue,
                Ok(Some(removed)) => return Ok(removed),
                Err(e) => {
                    let choice =
                        self.failure(item, copy.map(|(_, path)| path), e, copy.is_some())?;
                    if choice != Decision::Retry {
                        return Ok(false);
                    }
                }
            }
        }
    }

    fn transfer(&mut self, dest: &Location) -> io::Result<()> {
        let source = &self.manifest.source;
        let mut directories = BTreeMap::from([(source.path.clone(), dest.path.clone())]);
        let mut created = Vec::new();
        for item in &self.manifest.entries {
            self.progress.checkpoint()?;
            self.current(item);
            let parent = item.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let Some(folder) = directories
                .get(parent)
                .filter(|_| self.options.matches(item))
            else {
                self.progress
                    .record(item, None, Outcome::Skipped, String::new());
                continue;
            };
            let name = match self
                .options
                .name
                .as_deref()
                .filter(|_| parent == source.path)
            {
                Some(override_name) => std::ffi::OsString::from(override_name),
                None => source.source.transfer_name(&item.path)?,
            };
            let mut path = dest.source.child(folder, &name)?;
            let mut changed = false;
            loop {
                self.progress.checkpoint()?;
                let before = self.progress.bytes.load(Relaxed);
                let result = self.attempt(item, dest, &mut path, std::mem::take(&mut changed));
                match result {
                    Ok(Step::Retry) => continue,
                    Ok(Step::Changed) => {
                        self.progress.bytes.store(before, Relaxed);
                        changed = true;
                        continue;
                    }
                    Ok(Step::Skip) => {
                        self.progress
                            .record(item, Some(&path), Outcome::Skipped, String::new());
                    }
                    Ok(step) => {
                        if item.kind == Kind::Folder {
                            directories.insert(item.path.clone(), path.clone());
                            created.push((item, path.clone(), !matches!(step, Step::Merged)));
                            break;
                        }
                        if self.action == Action::Move && matches!(step, Step::Copied) {
                            match self.remove(item, Some((dest, &path))) {
                                Ok(true) => {}
                                Ok(false) => break,
                                Err(error) => {
                                    self.progress.record(
                                        item,
                                        Some(&path),
                                        Outcome::KeptSource,
                                        error.to_string(),
                                    );
                                    return Err(error);
                                }
                            }
                        }
                        self.completed(item, Some(&path), matches!(step, Step::Renamed));
                    }
                    Err(e) => {
                        self.progress.bytes.store(before, Relaxed);
                        match self.failure(item, Some(&path), e, false)? {
                            Decision::Retry => continue,
                            Decision::Skip => break,
                            choice => {
                                path = redirected(&path, choice, dest.source.is_remote())?;
                                continue;
                            }
                        }
                    }
                }
                break;
            }
        }
        'folders: for (item, path, new_folder) in created.into_iter().rev() {
            self.progress.checkpoint()?;
            self.current(item);
            if new_folder && (self.options.preserve_time || self.options.preserve_attributes) {
                loop {
                    let result = self.verify_published(item, dest, &path).and_then(|_| {
                        dest.source.set_file_info(
                            &path,
                            &item.metadata,
                            self.options.preserve_time,
                            self.options.preserve_attributes,
                        )
                    });
                    let Err(error) = result else {
                        break;
                    };
                    if self.failure(item, None, error, false)? != Decision::Retry {
                        continue 'folders;
                    }
                }
            }
            if self.action != Action::Move || self.remove(item, Some((dest, &path)))? {
                self.completed(item, Some(&path), false);
            }
        }
        Ok(())
    }
    fn validate_destination(
        &mut self,
        item: &Entry,
        dest: &Location,
        path: &Path,
    ) -> io::Result<()> {
        let source = &self.manifest.source;
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        self.check_destination_parent(dest, path)?;
        if source.same_storage(dest)
            && (source.source.storage_path(&item.path) == dest.source.storage_path(path)
                || self.manifest.folders.iter().any(|root| {
                    dest.source
                        .storage_path(parent)
                        .starts_with(source.source.storage_path(root))
                }))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if !dest.source.is_remote() && !source.source.is_remote() {
            let folder = parent.canonicalize()?;
            if self
                .manifest
                .folders
                .iter()
                .any(|p| p.is_dir() && p.canonicalize().is_ok_and(|root| folder.starts_with(root)))
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if path.try_exists()? && path.canonicalize()? == item.path.canonicalize()? {
                return Err(io::ErrorKind::InvalidInput.into());
            }
        }
        Ok(())
    }

    fn attempt(
        &mut self,
        item: &Entry,
        dest: &Location,
        path: &mut PathBuf,
        mut changed: bool,
    ) -> io::Result<Step> {
        let generation = self.progress.ready_generation()?;
        self.check_source(item)?;
        // An identical local target can only become a new copy. Resolve the
        // name first, then run all normal destination checks on the new path.
        if self.action == Action::Copy
            && self.manifest.source.source.local_staging()
            && dest.source.local_staging()
            && item.path == *path
            && self.options.collision != Collision::Fail
        {
            let choice = match self.options.collision {
                Collision::Skip => Decision::Skip,
                Collision::KeepBoth => Decision::KeepBoth,
                _ => self.decide(
                    Question {
                        id: 0,
                        issue: Issue::SameItem,
                        item: item.clone(),
                        target: Some(path.clone()),
                        existing: None,
                        local_target: true,
                        detail: String::new(),
                    },
                    changed,
                )?,
            };
            *path = match choice {
                Decision::Skip => return Ok(Step::Skip),
                Decision::KeepBoth => spare_name(dest, path, item.kind, self.progress)?,
                other => redirected(path, other, false)?,
            };
            return Ok(Step::Retry);
        }
        self.validate_destination(item, dest, path)?;
        let mut existing = dest.source.transfer_info(path)?;
        if self.approved.is_some() && existing.is_none() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut confirmed = None;
        let mut resume = false;
        while let Some(previous) = &existing {
            let identity = dest.source.transfer_id(path)?;
            if identity.is_some()
                && identity == self.manifest.identities[&item.path]
                && !dest.source.is_remote()
                && !self.manifest.source.source.is_remote()
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let issue = match (item.kind, previous.kind) {
                (Kind::Folder, Kind::Folder) => Issue::Folder,
                (Kind::File, Kind::File) => Issue::File,
                _ => Issue::DifferentKinds,
            };
            if self.action == Action::Copy
                && self.journal.as_ref().is_some_and(|j| j.recovering())
                && self.manifest.source.source.local_staging()
                && dest.source.local_staging()
            {
                if issue == Issue::Folder {
                    self.check_directory_id(dest, path)?;
                    return Ok(Step::Merged);
                }
                if issue == Issue::File && previous.size == item.size {
                    match self.compare(item, dest, path) {
                        Ok(()) => {
                            self.check_source(item)?;
                            if dest.source.transfer_id(path)? != identity
                                || !dest
                                    .source
                                    .transfer_info(path)?
                                    .is_some_and(|f| same_version(&f, previous))
                                || !self.progress.still_ready(generation)?
                            {
                                return Ok(Step::Changed);
                            }
                            self.progress
                                .bytes
                                .fetch_add(item.size.unwrap_or_default(), Relaxed);
                            return Ok(Step::Copied);
                        }
                        Err(e) if e.kind() == io::ErrorKind::InvalidData => {}
                        Err(e) => return Err(e),
                    }
                }
            }
            let decision = match self.options.collision {
                Collision::Skip => Decision::Skip,
                Collision::KeepBoth => Decision::KeepBoth,
                Collision::Fail => match self.approved {
                    Some((entry, id))
                        if entry.path == *path
                            && same_version(entry, previous)
                            && id == identity =>
                    {
                        Decision::Replace
                    }
                    Some(_) => return Err(io::ErrorKind::InvalidData.into()),
                    None => return Err(io::ErrorKind::AlreadyExists.into()),
                },
                Collision::Ask => self.decide(
                    Question {
                        id: 0,
                        issue,
                        item: item.clone(),
                        target: Some(path.clone()),
                        existing: Some(previous.clone()),
                        local_target: dest.source.local_staging(),
                        detail: String::new(),
                    },
                    changed,
                )?,
            };
            self.progress.checkpoint()?;
            self.check_source(item)?;
            self.validate_destination(item, dest, path)?;
            let fresh = dest.source.transfer_info(path)?;
            if fresh.is_none() {
                if decision == Decision::Skip {
                    return Ok(Step::Skip);
                }
                return Err(path_error(path, io::ErrorKind::NotFound.into()));
            }
            if !fresh.as_ref().is_some_and(|e| same_version(e, previous))
                || dest.source.transfer_id(path)? != identity
            {
                existing = fresh;
                changed = true;
                continue;
            }
            match decision {
                Decision::Merge => {
                    self.check_directory_id(dest, path)?;
                    return Ok(Step::Merged);
                }
                Decision::Skip => return Ok(Step::Skip),
                Decision::Newer if item.metadata.modified <= previous.metadata.modified => {
                    return Ok(Step::Skip);
                }
                Decision::Newer | Decision::Replace | Decision::Resume => {
                    if read_only(previous) {
                        return Err(io::ErrorKind::PermissionDenied.into());
                    }
                    confirmed = identity;
                    resume = decision == Decision::Resume;
                    break;
                }
                Decision::KeepBoth => {
                    *path = spare_name(dest, path, item.kind, self.progress)?;
                    return Ok(Step::Retry);
                }
                choice => {
                    *path = redirected(path, choice, dest.source.is_remote())?;
                    return Ok(Step::Retry);
                }
            }
        }
        if !self.progress.still_ready(generation)? {
            return Ok(Step::Changed);
        }
        if item.kind == Kind::Folder {
            dest.source.create_dir(path)?;
            self.check_directory_id(dest, path)?;
            return Ok(Step::Copied);
        }
        let source = &self.manifest.source;
        if self.action == Action::Move
            && existing.is_none()
            && source.source.publication() == crate::Publication::Staged
            && (Arc::ptr_eq(&source.source, &dest.source)
                || (!source.source.is_remote() && !dest.source.is_remote()))
        {
            match source.source.rename_new(&item.path, path) {
                Ok(()) => return Ok(Step::Renamed),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::CrossesDevices | io::ErrorKind::Unsupported
                    ) => {}
                Err(e) if source.source.is_remote() && e.kind() == io::ErrorKind::Other => {
                    // SFTP v3 has no dedicated cross-device status. Only fall back
                    // while the confirmed source remains and the target is absent.
                    self.check_source(item)?;
                    if dest.source.transfer_info(path)?.is_some() {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        if existing.is_none()
            && Arc::ptr_eq(&source.source, &dest.source)
            && dest.source.copy_new_checked(
                &item.path,
                path,
                self.manifest.identities[&item.path],
            )?
        {
            self.progress.checkpoint()?;
            if self.options.verify && self.action == Action::Copy {
                self.compare(item, dest, path)?;
            }
            self.progress
                .bytes
                .fetch_add(item.size.unwrap_or_default(), Relaxed);
            return Ok(Step::Copied);
        }
        self.copy(
            item,
            dest,
            path,
            existing.as_ref().map(|previous| (previous, confirmed)),
            resume,
        )
    }

    fn compare(&self, item: &Entry, dest: &Location, path: &Path) -> io::Result<()> {
        let mut source = self.manifest.source.source.open(&item.path)?;
        let mut output = dest.source.open(path)?;
        let (mut a, mut b) = (vec![0; 65536], vec![0; 65536]);
        loop {
            self.progress.checkpoint()?;
            let n = source.read(&mut a)?;
            if n == 0 {
                if output.read(&mut b[..1])? == 0 {
                    return Ok(());
                }
                return Err(io::ErrorKind::InvalidData.into());
            }
            output.read_exact(&mut b[..n])?;
            if a[..n] != b[..n] {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }

    fn copy(
        &mut self,
        item: &Entry,
        dest: &Location,
        path: &Path,
        existing: Option<(&Entry, Option<u128>)>,
        resume: bool,
    ) -> io::Result<Step> {
        let mut reader = CountingReader {
            input: self
                .manifest
                .source
                .source
                .open_checked(&item.path, self.manifest.identities[&item.path])?,
            progress: self.progress,
            remaining: item.size,
        };
        let opts = self.options;
        if resume {
            let (previous, id) = existing.ok_or(io::ErrorKind::NotFound)?;
            let prefix = previous.size.ok_or(io::ErrorKind::InvalidData)?;
            let mut other = dest.source.open_checked(path, id)?;
            super::resume::compare_prefix(&mut reader.input, &mut other, prefix, self.progress)?;
            if other.read(&mut [0])? != 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // Read only the tail from the still-open, checked source. Rebuild
            // the complete sibling before the normal conditional replacement.
            let first = dest.source.open_checked(path, id)?.take(prefix);
            reader.input = Box::new(first.chain(reader.input));
        }
        match dest.source.publication() {
            crate::Publication::ReadOnly => return Err(io::ErrorKind::PermissionDenied.into()),
            crate::Publication::Conditional => {
                let expected = match existing {
                    Some((_, None)) => return Err(io::ErrorKind::Unsupported.into()),
                    Some((_, Some(id))) => Some(id),
                    None => None,
                };
                dest.source.publish(path, expected, &mut reader)?;
                self.progress.checkpoint()?;
                self.check_source(item)?;
                if opts.verify && self.action != Action::Move {
                    self.compare(item, dest, path)?;
                }
                return Ok(Step::Copied);
            }
            crate::Publication::Staged => {}
        }
        // The destination owns the staging file. Never publish or replace before
        // all writes, verification and optional metadata updates have succeeded.
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let stage = path.with_file_name(format!(
            ".itinavis-{}-{:x}-{}.part",
            std::process::id(),
            std::time::UNIX_EPOCH
                .elapsed()
                .unwrap_or_default()
                .as_nanos(),
            SEQUENCE.fetch_add(1, Relaxed)
        ));
        if stage == path {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let stage = if self.action == Action::Copy
            && existing.is_none()
            && self.manifest.source.source.local_staging()
            && dest.source.local_staging()
            && let Some(journal) = self.journal.as_ref()
            // Small new files can restart as units. Avoid syncing a sidecar
            // for every thumbnail in a directory of thousands of files.
            && (journal.recovering() || item.size.is_some_and(|n| n >= 1024 * 1024))
        {
            super::resume::write(journal.as_ref(), item, path, stage, &mut reader)?
        } else {
            // Opening the reviewed source above also checks the originating
            // session's read access. A successful server copy never reads its
            // contents through the client. Keep the same publication, conflict,
            // verification and metadata policy as a streamed copy.
            if resume
                || !dest.source.copy_from_session(
                    self.manifest.source.source.as_ref(),
                    &item.path,
                    &stage,
                    &mut |bytes| {
                        self.progress.checkpoint()?;
                        self.progress.bytes.fetch_add(bytes, Relaxed);
                        Ok(())
                    },
                )?
            {
                dest.source.write_new(&stage, &mut reader)?;
            }
            stage
        };
        let stage_id = dest.source.transfer_id(&stage)?;
        let result = (|| {
            self.progress.checkpoint()?;
            self.check_source(item)?;
            self.check_destination_parent(dest, path)?;
            // A network mount and an SFTP session can expose the same folder.
            // Check for the unique staging name on the source even across protocols.
            let source = &self.manifest.source;
            if existing.is_some()
                && (source.source.is_remote() || dest.source.is_remote())
                && item
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
                    == path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase()
                && source
                    .source
                    .transfer_info(
                        &item
                            .path
                            .with_file_name(stage.file_name().ok_or(io::ErrorKind::InvalidInput)?),
                    )?
                    .is_some()
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if dest.source.transfer_id(&stage)? != stage_id || dest.source.is_link(&stage)? {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if opts.preserve_time || opts.preserve_attributes {
                dest.source.set_file_info(
                    &stage,
                    &item.metadata,
                    opts.preserve_time,
                    opts.preserve_attributes,
                )?;
            }
            let generation = self.progress.ready_generation()?;
            if resume || opts.verify || (self.action == Action::Move && existing.is_some()) {
                self.compare(item, dest, &stage)?;
            }
            self.check_source(item)?;
            self.validate_destination(item, dest, path)?;
            if dest.source.transfer_id(&stage)? != stage_id || dest.source.is_link(&stage)? {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if let Some((previous, identity)) = existing {
                let current = dest
                    .source
                    .transfer_info(path)?
                    .ok_or_else(|| path_error(path, io::ErrorKind::NotFound.into()))?;
                if !same_version(&current, previous)
                    || dest.source.transfer_id(path)? != identity
                    || !self.progress.still_ready(generation)?
                {
                    return Ok(Step::Changed);
                }
                dest.source.replace_file(&stage, path)?;
            } else if self.progress.still_ready(generation)? {
                dest.source.rename_new(&stage, path)?;
            } else {
                return Ok(Step::Changed);
            }
            Ok(Step::Copied)
        })();
        if !matches!(result, Ok(Step::Copied))
            && self.check_destination_parent(dest, path).is_ok()
            && dest
                .source
                .transfer_id(&stage)
                .is_ok_and(|id| id == stage_id)
        {
            let _ = dest.source.remove(&stage, Kind::File);
        }
        result
    }
}

fn check_parents(root: &Location, path: &Path) -> io::Result<()> {
    for parent in path.ancestors().skip(1) {
        if parent.parent().is_none() {
            break;
        }
        if root.source.is_link(parent)? {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if parent == root.path {
            break;
        }
    }
    Ok(())
}

fn spare_name(
    dest: &Location,
    path: &Path,
    kind: Kind,
    progress: &CopyProgress,
) -> io::Result<PathBuf> {
    let stem = if kind == Kind::File {
        path.file_stem()
    } else {
        path.file_name()
    }
    .ok_or(io::ErrorKind::InvalidInput)?;
    for index in 2u64.. {
        progress.checkpoint()?;
        let mut name = stem.to_owned();
        name.push(format!(" ({index})"));
        if kind == Kind::File
            && let Some(ext) = path.extension()
        {
            name.push(".");
            name.push(ext);
        }
        let candidate = path.with_file_name(name);
        if dest.source.transfer_info(&candidate)?.is_none() {
            return Ok(candidate);
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn redirected(path: &Path, decision: Decision, remote: bool) -> io::Result<PathBuf> {
    match decision {
        Decision::Rename(name) => child_path(
            path.parent().ok_or(io::ErrorKind::InvalidInput)?,
            name.as_ref(),
        ),
        Decision::Redirect(folder)
            if (if remote {
                folder.has_root()
            } else {
                folder.is_absolute()
            }) && !folder
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir)) =>
        {
            child_path(
                &folder,
                path.file_name().ok_or(io::ErrorKind::InvalidInput)?,
            )
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

#[cfg(all(test, windows))]
#[test]
fn redirect_requires_a_drive_for_local_windows_paths_only() {
    let file = Path::new("source/file");
    let choice = Decision::Redirect("/backup".into());
    assert!(redirected(file, choice.clone(), false).is_err());
    assert!(redirected(file, choice, true).is_ok());
    assert!(redirected(file, Decision::Redirect("D:/backup".into()), false).is_ok());
}

impl Options {
    pub fn matches(&self, item: &Entry) -> bool {
        let name = item
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let matched = |patterns: &str| {
            patterns
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .any(|pattern| wildcard(&pattern.to_lowercase(), &name))
        };
        !matched(&self.exclude)
            && (item.kind == Kind::Folder
                || self.include.trim().is_empty()
                || matched(&self.include))
    }
}

fn wildcard(pattern: &str, name: &str) -> bool {
    let mut matched = vec![false; name.chars().count() + 1];
    matched[0] = true;
    for ch in pattern.chars() {
        let mut last = matched[0];
        matched[0] &= ch == '*';
        for (i, c) in name.chars().enumerate() {
            let next = if ch == '*' {
                matched[i] || matched[i + 1]
            } else {
                last && (ch == '?' || c == ch)
            };
            last = std::mem::replace(&mut matched[i + 1], next);
        }
    }
    matched.last() == Some(&true)
}
