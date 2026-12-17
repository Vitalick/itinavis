//! File sources supply directory entries and readable content to independent features.
#[path = "../../../sdk/native/scan.rs"]
mod scan;
pub use scan::ScanFailure;
pub mod addon;
pub mod document;
pub mod drives;
pub mod transfer;
pub mod versions;
use std::{
    ffi::OsStr,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
pub use transfer::{CopyProgress, child_path, copy_items};

/// Whether writes use a staged sibling or a provider's conditional commit.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Publication {
    #[default]
    Staged,
    Conditional,
    ReadOnly,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Listing {
    pub entries: Vec<Entry>,
    pub next: Option<String>,
}

/// Immediate children grouped by parent from a single recursive query.
pub type TreeListing = std::collections::HashMap<PathBuf, Vec<Entry>>;

/// A fallback is not a failed operation. Cancellation and fatal I/O errors
/// are returned separately so a caller cannot accidentally retry cancellation.
pub type ServerResult<T> = io::Result<Result<T, ScanFailure>>;
pub type TextMatches = std::collections::HashMap<PathBuf, bool>;

/// Logical bytes of regular files. Count each name, omit symlinks, include the root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FolderSummary {
    pub bytes: u64,
    pub files: u64,
    pub folders: u64,
    pub skipped: u64,
}

/// Provisional totals for one immediate child of the scanned root.
/// Each update replaces the previous totals for this name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TreeUpdate {
    pub name: String,
    pub kind: Kind,
    pub bytes: u64,
    pub files: u64,
    pub folders: u64,
    pub complete: bool,
}

pub trait FileSource: Send + Sync + std::any::Any {
    /// The file the user entered, even when the provider reads a temporary copy.
    fn archive_file(&self) -> Option<&Location> {
        None
    }

    /// Only the native filesystem supports durable, locked staging files.
    fn local_staging(&self) -> bool {
        false
    }

    fn versions(&self) -> Option<&dyn versions::VersionStore> {
        None
    }

    fn publication(&self) -> Publication {
        Publication::Staged
    }
    /// Some providers present a prefix as a folder while it has children.
    fn virtual_directories(&self) -> bool {
        false
    }
    /// Ok(false) means the caller should fall back to streaming the file.
    fn copy_new_checked(
        &self,
        _from: &Path,
        _to: &Path,
        _expected: Option<u128>,
    ) -> io::Result<bool> {
        Ok(false)
    }
    /// Ask this destination to copy from another authenticated session. A
    /// matching host name alone never grants access. Check the concrete
    /// source and its security context before using server-side paths.
    /// Never overwrite a name. Report deltas only after completed chunks,
    /// abort on callback errors, and leave no partial file on failure.
    /// Ok(false) means unsupported, with no writes or progress to retain.
    fn copy_from_session(
        &self,
        _source: &dyn FileSource,
        _from: &Path,
        _to: &Path,
        _advance: &mut dyn FnMut(u64) -> io::Result<()>,
    ) -> io::Result<bool> {
        Ok(false)
    }
    /// Resolve a driver-specific URI, rejecting addresses outside the current mount.
    fn resolve_uri(&self, _uri: &str) -> Option<PathBuf> {
        None
    }

    /// Path within the physical namespace, including the mounted prefix.
    fn storage_path(&self, path: &Path) -> PathBuf {
        path.to_owned()
    }
    fn display_path(&self, path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }
    /// Convert one entry back to a real name before crossing storage boundaries.
    fn transfer_name(&self, path: &Path) -> io::Result<std::ffi::OsString> {
        path.file_name()
            .map(OsStr::to_owned)
            .ok_or_else(|| io::ErrorKind::InvalidInput.into())
    }
    fn child(&self, parent: &Path, name: &OsStr) -> io::Result<PathBuf> {
        child_path(parent, name)
    }
    fn list_page(&self, folder: &Path, token: Option<&str>) -> io::Result<Listing> {
        if token.is_some() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Listing {
            entries: self.list(folder)?,
            next: None,
        })
    }
    /// Check for cancellation inside a page when it requires multiple network
    /// requests. Ordinary providers are already checked at page boundaries.
    fn list_page_checked(
        &self,
        folder: &Path,
        token: Option<&str>,
        _check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Listing> {
        self.list_page(folder, token)
    }
    fn finish_listing(&self, _entries: &mut [Entry]) -> io::Result<()> {
        Ok(())
    }
    fn list_checked(
        &self,
        folder: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Vec<Entry>> {
        let mut token = None;
        let mut seen = std::collections::HashSet::new();
        let mut entries = Vec::new();
        loop {
            check()?;
            let page = self.list_page_checked(folder, token.as_deref(), check)?;
            entries.extend(page.entries);
            token = page.next;
            let Some(t) = &token else { break };
            if t.is_empty() || !seen.insert(t.clone()) {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        check()?;
        self.finish_listing(&mut entries)?;
        Ok(entries)
    }
    /// Opt in only if concurrent `list_checked` calls on this session provide
    /// tree metadata without following links. A returned `flat_tree` must
    /// already have excluded traversal through links at every depth.
    fn parallel_tree_reads(&self) -> bool {
        false
    }
    /// Prefer these methods when the user needs to see the fallback reason.
    /// Existing providers may return no diagnostic or only offer full trees.
    fn probe_du(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> ServerResult<FolderSummary> {
        Ok(self.du_summary(root, check)?.ok_or(ScanFailure::Unreported))
    }

    /// Maximum number of levels below root, including files. None means unlimited.
    fn probe_tree(
        &self,
        root: &Path,
        levels: Option<u32>,
        check: &dyn Fn() -> io::Result<()>,
        report: Option<&mut dyn FnMut(TreeUpdate)>,
    ) -> ServerResult<TreeListing> {
        if levels.is_some() {
            return Ok(Err(ScanFailure::MissingPluginSupport));
        }
        let tree = match report {
            Some(report) => self.flat_tree_observed(root, check, report)?,
            None => self.flat_tree(root, check)?,
        };
        Ok(tree.ok_or(ScanFailure::Unreported))
    }

    fn probe_text(
        &self,
        root: &Path,
        paths: &[PathBuf],
        text: &str,
        case: bool,
        check: &dyn Fn() -> io::Result<()>,
    ) -> ServerResult<TextMatches> {
        Ok(self
            .search_text(root, paths, text, case, check)?
            .ok_or(ScanFailure::Unreported))
    }

    /// Optional server-side total, without transferring a recursive listing.
    fn du_summary(
        &self,
        _root: &Path,
        _check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<FolderSummary>> {
        Ok(None)
    }
    /// Flat-list providers may avoid one network round trip per directory.
    fn flat_tree(
        &self,
        _root: &Path,
        _check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<TreeListing>> {
        Ok(None)
    }
    /// Report provisional branch totals during a recursive query. Providers
    /// should call `check` regularly to flush updates and observe cancellation.
    /// Discard provisional totals on fallback, failure or final listing.
    fn flat_tree_observed(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
        _report: &mut dyn FnMut(TreeUpdate),
    ) -> io::Result<Option<TreeListing>> {
        self.flat_tree(root, check)
    }
    /// Optional literal text scan of regular files selected from a verified flat
    /// tree. Paths are absolute and restricted to the given root. Return None
    /// for unsupported queries and omit uncertain files from the result so
    /// the caller can decode them normally. Never follow links to run a scan.
    fn search_text(
        &self,
        _root: &Path,
        _paths: &[PathBuf],
        _text: &str,
        _case: bool,
        _check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<std::collections::HashMap<PathBuf, bool>>> {
        Ok(None)
    }
    fn preview(&self, file: &Path, _limit: u64) -> io::Result<Box<dyn Read + Send>> {
        self.open(file)
    }
    fn open_checked(
        &self,
        file: &Path,
        _expected: Option<u128>,
    ) -> io::Result<Box<dyn Read + Send>> {
        self.open(file)
    }
    /// A missing identity means create only. An existing identity must match.
    fn publish(
        &self,
        _path: &Path,
        _expected: Option<u128>,
        _input: &mut dyn Read,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn remove_checked(&self, path: &Path, kind: Kind, _expected: Option<u128>) -> io::Result<()> {
        self.remove(path, kind)
    }
    /// Two independent sessions to one server can expose the same files.
    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        None
    }
    /// Stable object identity when available, including across renames.
    fn transfer_id(&self, _path: &Path) -> io::Result<Option<u128>> {
        Ok(None)
    }
    fn is_remote(&self) -> bool {
        false
    }
    /// True only for a separately authorized, privileged file channel.
    fn is_elevated(&self) -> bool {
        false
    }
    fn is_link(&self, _path: &Path) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn create_dir(&self, _path: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Rename an entry without replacing any existing target.
    fn rename_new(&self, _from: &Path, _to: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Do not follow links or mistake an inaccessible entry for a missing one.
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.list_tree(parent)?.into_iter().find(|e| e.path == path))
    }
    fn set_file_info(
        &self,
        _path: &Path,
        _info: &EntryMetadata,
        _time: bool,
        _attrs: bool,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Replace a regular file with a complete, verified sibling. Never delete the old file first.
    fn replace_file(&self, _staged: &Path, _target: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn can_recycle(&self) -> bool {
        false
    }
    fn recycle(&self, _path: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn remove(&self, _path: &Path, _kind: Kind) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>>;
    /// Return immediate children without following links during recursive operations.
    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        let mut entries = self.list(folder)?;
        for item in &mut entries {
            if self.is_link(&item.path)? {
                item.kind = Kind::Other;
                item.size = None;
            }
        }
        Ok(entries)
    }
    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>>;

    /// Publish a new file only after reading the complete input.
    fn write_new(&self, _file: &Path, _input: &mut dyn Read) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[derive(Clone)]
pub struct Location {
    pub source: Arc<dyn FileSource>,
    pub path: PathBuf,
}

impl Location {
    /// The outermost real entry, without crossing into a temporary copy.
    pub fn host_entry(&self) -> &Self {
        let mut entry = self;
        while let Some(file) = entry.source.archive_file() {
            entry = file;
        }
        entry
    }

    /// The folder to restore outside any transient archive mounts.
    pub fn host_folder(&self) -> Self {
        let mut folder = self.host_entry().clone();
        if self.source.archive_file().is_some() {
            folder.path.pop();
        }
        folder
    }

    /// Show nested archives as directories without passing a synthetic path to a provider.
    pub fn navigation_label(&self) -> String {
        if self.source.archive_file().is_none() {
            return self.display_path();
        }
        let mut members = Vec::new();
        let mut entry = self;
        while let Some(file) = entry.source.archive_file() {
            if entry.path.parent().is_some() {
                members.push(entry.display_path());
            }
            entry = file;
        }
        let mut label = entry.display_path();
        for member in members.into_iter().rev() {
            if cfg!(windows) && !entry.source.is_remote() {
                label.push_str(&member.replace('/', "\\"));
            } else {
                label.push_str(&member);
            }
        }
        label
    }

    /// Only Windows drive paths from the built-in local provider can ask the
    /// desktop to restart. A remote permission error must stay with its provider.
    #[cfg(windows)]
    pub fn local_access_denied(&self, error: &io::Error) -> bool {
        use std::path::{Component, Prefix};
        error.kind() == io::ErrorKind::PermissionDenied
            && (self.source.as_ref() as &dyn std::any::Any).is::<LocalFiles>()
            && self.path.is_absolute()
            && matches!(self.path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }

    /// Format a provider path for display without changing its storage identity.
    pub fn display_path(&self) -> String {
        let text = self.source.display_path(&self.path);
        if self.source.is_remote() && !self.source.virtual_directories() {
            text.replace('\\', "/")
        } else {
            text
        }
    }

    pub fn storage_path(&self) -> PathBuf {
        self.source.storage_path(&self.path)
    }

    /// Navigation must distinguish the roots of different mounts, even if both are "/".
    pub fn same_location(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.source, &other.source) && self.path == other.path
    }

    pub fn same_storage(&self, other: &Location) -> bool {
        Arc::ptr_eq(&self.source, &other.source)
            || (!self.source.is_remote() && !other.source.is_remote())
            || self
                .source
                .transfer_endpoint()
                .is_some_and(|endpoint| Some(endpoint) == other.source.transfer_endpoint())
    }

    pub fn at(&self, path: PathBuf) -> Self {
        Self {
            source: self.source.clone(),
            path,
        }
    }

    pub fn copy_into(&self, folder: &Location) -> io::Result<()> {
        let name = self.source.transfer_name(&self.path)?;
        let target = folder.source.child(&folder.path, &name)?;
        let mut input = self.source.open(&self.path)?;
        if folder.source.copy_from_session(
            self.source.as_ref(),
            &self.path,
            &target,
            &mut |_| Ok(()),
        )? {
            return Ok(());
        }
        folder.source.write_new(&target, &mut input)
    }

    /// Rename this entry in its current directory and return the new path.
    ///
    /// # Errors
    /// Rejects invalid names, occupied targets and unsupported or failed renames.
    pub fn rename(&self, new_name: &OsStr) -> io::Result<PathBuf> {
        let parent = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let target = self.source.child(parent, new_name)?;
        if self.source.publication() == Publication::Conditional {
            let item = self
                .source
                .transfer_info(&self.path)?
                .ok_or(io::ErrorKind::NotFound)?;
            let progress = CopyProgress::default();
            let folder = self.at(parent.to_owned());
            let manifest = transfer::Manifest::scan(folder.clone(), vec![item], &progress)?;
            let options = transfer::Options {
                name: Some(
                    new_name
                        .to_str()
                        .ok_or(io::ErrorKind::InvalidInput)?
                        .to_owned(),
                ),
                collision: transfer::Collision::Fail,
                verify: true,
                ..Default::default()
            };
            manifest.execute(transfer::Action::Move, Some(&folder), &options, &progress)?;
            if progress.stats().skipped != 0 {
                return Err(io::ErrorKind::DirectoryNotEmpty.into());
            }
        } else {
            self.source.rename_new(&self.path, &target)?;
        }
        Ok(target)
    }
}

/// Metadata delivered with the directory listing, with no additional owner lookups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EntryMetadata {
    /// A no-follow listing may distinguish links from special files.
    /// None means an entry of unknown type still needs an is_link query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symlink: Option<bool>,
    #[serde(with = "file_time")]
    pub modified: Option<std::time::SystemTime>,
    /// Native Windows file attribute bits.
    pub attributes: Option<u32>,
    /// Unix permission and special mode bits.
    pub permissions: Option<u32>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
    pub size: Option<u64>,
    pub metadata: EntryMetadata,
    /// Hidden by the source's native convention, independently of readability.
    pub hidden: bool,
    /// The Windows system attribute, independent of the hidden bit.
    pub system: bool,
}

impl Entry {
    /// Unix-style entries, including SFTP listings on Windows.
    pub fn posix(path: PathBuf, kind: Kind, size: Option<u64>) -> Self {
        let hidden = path
            .file_name()
            .is_some_and(|s| s.as_encoded_bytes().starts_with(b"."));
        Self {
            path,
            kind,
            size,
            metadata: EntryMetadata::default(),
            hidden,
            system: false,
        }
    }

    /// Attach local visibility attributes to a path supplied by a disk scanner.
    pub fn from_scan(path: PathBuf, kind: Kind, size: u64) -> Self {
        #[cfg(not(windows))]
        {
            Self::posix(path, kind, Some(size))
        }
        #[cfg(windows)]
        {
            let metadata = fs::symlink_metadata(&path).ok();
            Self::windows(path, kind, Some(size), metadata.as_ref())
        }
    }

    fn local(item: fs::DirEntry, follow: bool) -> Self {
        let path = item.path();
        let listing = item.metadata().ok();
        let link = listing.as_ref().is_some_and(|meta| {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                meta.file_attributes() & 0x400 != 0
            }
            #[cfg(not(windows))]
            meta.is_symlink()
        });
        // Only navigation follows links. Keep the link's own listing attributes.
        let target = (follow && link).then(|| fs::metadata(&path).ok()).flatten();
        let meta = if link {
            target.as_ref()
        } else {
            listing.as_ref()
        };
        let kind = match meta {
            Some(m) if m.is_dir() => Kind::Folder,
            Some(m) if m.is_file() => Kind::File,
            _ => Kind::Other,
        };
        let size = meta.filter(|_| kind == Kind::File).map(fs::Metadata::len);
        #[cfg(not(windows))]
        let mut entry = Self::posix(path, kind, size);
        #[cfg(windows)]
        let mut entry = Self::windows(path, kind, size, listing.as_ref());
        if let Some(meta) = meta.or(listing.as_ref()) {
            entry.attach_metadata(meta);
        }
        entry
    }

    fn attach_metadata(&mut self, meta: &fs::Metadata) {
        self.metadata.modified = meta.modified().ok();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            self.metadata.permissions = Some(meta.mode() & 0o7777);
            self.metadata.uid = Some(meta.uid());
            self.metadata.gid = Some(meta.gid());
        }
    }

    #[cfg(windows)]
    fn windows(path: PathBuf, kind: Kind, size: Option<u64>, meta: Option<&fs::Metadata>) -> Self {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
        };
        let attrs = meta.map_or(0, |m| m.file_attributes());
        Self {
            path,
            kind,
            size,
            hidden: attrs & FILE_ATTRIBUTE_HIDDEN != 0,
            system: attrs & FILE_ATTRIBUTE_SYSTEM != 0,
            metadata: EntryMetadata {
                attributes: meta.map(|_| attrs),
                ..EntryMetadata::default()
            },
        }
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Kind {
    Folder,
    File,
    Other,
}

pub struct LocalFiles;

// serde's standard SystemTime representation rejects files dated before 1970.
mod file_time {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    pub fn serialize<S: Serializer>(
        value: &Option<SystemTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value
            .map(|time| match time.duration_since(UNIX_EPOCH) {
                Ok(d) => (false, d),
                Err(error) => (true, error.duration()),
            })
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<SystemTime>, D::Error> {
        Option::<(bool, Duration)>::deserialize(deserializer)?
            .map(|(before, duration)| {
                let time = if before {
                    UNIX_EPOCH.checked_sub(duration)
                } else {
                    UNIX_EPOCH.checked_add(duration)
                };
                time.ok_or_else(|| serde::de::Error::custom("file timestamp out of range"))
            })
            .transpose()
    }
}

impl FileSource for LocalFiles {
    fn local_staging(&self) -> bool {
        true
    }

    #[cfg(any(windows, unix))]
    fn transfer_id(&self, path: &Path) -> io::Result<Option<u128>> {
        transfer::local::identity(path).map(Some)
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        transfer::local::info(path)
    }
    fn set_file_info(
        &self,
        path: &Path,
        info: &EntryMetadata,
        time: bool,
        attrs: bool,
    ) -> io::Result<()> {
        transfer::local::set_info(path, info, time, attrs)
    }
    fn replace_file(&self, staged: &Path, target: &Path) -> io::Result<()> {
        fs::rename(staged, target)
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    fn can_recycle(&self) -> bool {
        true
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    fn recycle(&self, path: &Path) -> io::Result<()> {
        transfer::local::recycle(path)
    }
    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        fs::read_dir(folder)?
            .map(|item| item.map(|item| Entry::local(item, false)))
            .collect()
    }
    fn is_link(&self, path: &Path) -> io::Result<bool> {
        let meta = fs::symlink_metadata(path)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            // Directory junctions and other reparse points can also create cycles.
            Ok(meta.file_attributes() & 0x400 != 0)
        }
        #[cfg(not(windows))]
        Ok(meta.is_symlink())
    }
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(Into::into)
    }
    #[cfg(windows)]
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

        // Get an extended-length path without following the entry or normalizing its name.
        let wide = |path: &Path| -> io::Result<Vec<u16>> {
            let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let folder = fs::canonicalize(parent.join("."))?;
            let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
            let path = child_path(&folder, name)?;
            Ok(path.as_os_str().encode_wide().chain([0]).collect())
        };

        let from = wide(from)?;
        let to = wide(to)?;
        // SAFETY: both UTF-16 buffers are NUL-terminated and live throughout the call.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn remove(&self, path: &Path, kind: Kind) -> io::Result<()> {
        match kind {
            Kind::Folder => fs::remove_dir(path),
            Kind::File => fs::remove_file(path),
            Kind::Other => Err(io::ErrorKind::Unsupported.into()),
        }
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for item in fs::read_dir(folder)? {
            entries.push(Entry::local(item?, true));
        }
        entries.sort_by_cached_key(|e| {
            (
                e.kind,
                e.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
        });
        Ok(entries)
    }

    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>> {
        if !fs::metadata(file)?.is_file() {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        Ok(Box::new(fs::File::open(file)?))
    }

    fn write_new(&self, file: &Path, input: &mut dyn Read) -> io::Result<()> {
        if file.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let parent = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        io::copy(input, temporary.as_file_mut())?;
        temporary.persist_noclobber(file)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listings_preserve_zero_size_and_native_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("zero");
        fs::write(&path, []).unwrap();
        let native = fs::metadata(path).unwrap();
        for entries in [
            LocalFiles.list(dir.path()),
            LocalFiles.list_tree(dir.path()),
        ] {
            let entry = entries.unwrap().pop().unwrap();
            assert_eq!(entry.size, Some(0));
            assert_eq!(entry.metadata.modified, native.modified().ok());
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                assert_eq!(entry.metadata.attributes, Some(native.file_attributes()));
                assert_eq!(entry.metadata.uid, None);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                assert_eq!(entry.metadata.permissions, Some(native.mode() & 0o7777));
                assert_eq!(entry.metadata.uid, Some(native.uid()));
                assert_eq!(entry.metadata.gid, Some(native.gid()));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_visibility_follows_hidden_and_system_independently_of_names() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, SetFileAttributesW,
        };
        let temp = tempfile::tempdir().unwrap();
        let cases = [
            (".visible", false, false),
            ("hidden", true, false),
            ("system", false, true),
            ("both", true, true),
        ];
        for (name, hidden, system) in cases {
            let path = temp.path().join(name);
            fs::create_dir(&path).unwrap();
            if hidden || system {
                let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
                let flags = (u32::from(hidden) * FILE_ATTRIBUTE_HIDDEN)
                    | (u32::from(system) * FILE_ATTRIBUTE_SYSTEM);
                // SAFETY: path is a live NUL-terminated UTF-16 buffer for this call.
                assert_ne!(unsafe { SetFileAttributesW(path.as_ptr(), flags) }, 0);
            }
        }
        for items in [
            LocalFiles.list(temp.path()),
            LocalFiles.list_tree(temp.path()),
        ] {
            let items = items.unwrap();
            for (name, hidden, system) in cases {
                let entry = items.iter().find(|e| e.path.ends_with(name)).unwrap();
                assert_eq!(entry.kind, Kind::Folder);
                assert_eq!((entry.hidden, entry.system), (hidden, system), "{name}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_visibility_uses_only_the_basename() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join(".private");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("plain.txt"), []).unwrap();
        assert!(LocalFiles.list(temp.path()).unwrap()[0].hidden);
        let item = &LocalFiles.list(&folder).unwrap()[0];
        assert!(!item.hidden && !item.system);
    }

    #[test]
    fn rename_stays_in_the_folder_and_preserves_existing_entries() {
        let root = tempfile::tempdir().unwrap();
        let file = Location {
            source: Arc::new(LocalFiles),
            path: root.path().join("old"),
        };
        fs::write(&file.path, b"source").unwrap();
        let occupied = root.path().join("taken");
        fs::write(&occupied, b"keep").unwrap();
        for invalid in ["", "..", "../escape", "a/b", "bad\0name"] {
            assert_eq!(
                file.rename(invalid.as_ref()).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        #[cfg(windows)]
        assert_eq!(
            file.at(root.path().join("old."))
                .rename("alias".as_ref())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            file.rename("taken".as_ref()).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&occupied).unwrap(), b"keep");
        let renamed = file.rename("новое имя".as_ref()).unwrap();
        assert_eq!(renamed, root.path().join("новое имя"));
        assert_eq!(fs::read(renamed).unwrap(), b"source");
        assert!(!file.path.exists());
    }

    #[test]
    fn rename_keeps_directory_contents_and_supports_long_paths() {
        let root = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: root
                .path()
                .join("long-name".repeat(17))
                .join("part".repeat(32))
                .join("old"),
        };
        fs::create_dir_all(&folder.path).unwrap();
        fs::write(folder.path.join("child"), b"keep").unwrap();
        let renamed = folder.rename("new".as_ref()).unwrap();
        assert_eq!(fs::read(renamed.join("child")).unwrap(), b"keep");
        assert!(!folder.path.exists());
    }

    #[test]
    fn copy_preserves_an_existing_destination() {
        let destination = tempfile::tempdir().unwrap();
        let source = Location {
            source: Arc::new(LocalFiles),
            path: Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
        };
        let folder = source.at(destination.path().into());
        source.copy_into(&folder).unwrap();
        let target = folder.path.join("Cargo.toml");
        assert_eq!(fs::read(&source.path).unwrap(), fs::read(&target).unwrap());
        fs::write(&target, "keep").unwrap();
        assert_eq!(
            source.copy_into(&folder).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(target).unwrap(), b"keep");
    }
    #[test]
    fn local_entries_can_be_opened_through_the_source() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let entries = LocalFiles.list(folder).unwrap();
        assert!(entries[0].kind == Kind::Folder);
        let manifest = entries
            .iter()
            .find(|e| e.path.ends_with("Cargo.toml"))
            .unwrap();
        let mut content = String::new();
        LocalFiles
            .open(&manifest.path)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert!(content.contains("[package]"));
        assert_eq!(manifest.size, Some(content.len() as u64));
    }
}
