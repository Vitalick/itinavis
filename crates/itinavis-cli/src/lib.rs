//! Compare two complete trees before allowing a change to either one.
mod scan;
use itinavis_files::{
    CopyProgress, Kind, Location, Publication,
    transfer::{Action, Collision, Manifest, Options},
};
use itinavis_plugins::{Plugin, require};
use scan::{Record, Tree, invalid, project};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    #[default]
    Push,
    Pull,
    Both,
    Mirror,
    MirrorPull,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SyncOptions {
    pub mode: Mode,
    pub include: String,
    pub exclude: String,
    pub depth: Option<usize>,
    pub checksum: bool,
    pub tolerance_secs: u32,
    pub include_hidden: bool,
    /// Relative paths excluded symmetrically after reviewing a preview.
    pub omit: BTreeSet<PathBuf>,
    /// Explicit per-file direction, for resolving conflicting edits.
    pub prefer: BTreeMap<PathBuf, Side>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Change {
    CreateLeft,
    CreateRight,
    CopyLeft,
    CopyRight,
    ReplaceLeft,
    ReplaceRight,
    DeleteLeft,
    DeleteRight,
    Conflict,
}
impl Change {
    pub fn deletes(self) -> bool {
        matches!(self, Self::DeleteLeft | Self::DeleteRight)
    }
    pub fn replaces(self) -> bool {
        matches!(self, Self::ReplaceLeft | Self::ReplaceRight)
    }
    fn targets_left(self) -> bool {
        matches!(
            self,
            Self::CreateLeft | Self::CopyLeft | Self::ReplaceLeft | Self::DeleteLeft
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    OnlyLeft,
    OnlyRight,
    NewerLeft,
    NewerRight,
    TypeMismatch,
    Ambiguous,
    PreferredLeft,
    PreferredRight,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub path: PathBuf,
    pub action: Change,
    pub reason: Reason,
    pub bytes: u64,
    pub folder: bool,
}

pub struct Plan {
    roots: [Location; 2],
    trees: [Tree; 2],
    options: SyncOptions,
    rows: Vec<Row>,
    token: String,
}

/// Read both complete listings. An inaccessible or malformed subtree aborts
/// comparison rather than making its opposite appear eligible for deletion.
pub fn compare(
    left: Location,
    right: Location,
    options: SyncOptions,
    progress: &CopyProgress,
) -> io::Result<Plan> {
    progress.checkpoint()?;
    require(Plugin::Transfers)?;
    if left.same_storage(&right) {
        let l = storage_root(&left)?;
        let r = storage_root(&right)?;
        if l.starts_with(&r) || r.starts_with(&l) {
            return Err(invalid("overlapping sync roots"));
        }
    }
    let masks = Options {
        include: options.include.clone(),
        exclude: options.exclude.clone(),
        ..Default::default()
    };
    let mut blocked = BTreeSet::new();
    let a = Tree::read(&left, &options, &masks, &mut blocked, progress)?;
    let b = Tree::read(&right, &options, &masks, &mut blocked, progress)?;
    let mut changes = vec![];
    let mut deletes = vec![];
    let mut folders_to_keep = BTreeSet::new();
    for path in &blocked {
        folders_to_keep.extend(path.ancestors().skip(1));
    }
    let paths = a
        .entries
        .keys()
        .chain(b.entries.keys())
        .collect::<BTreeSet<_>>();
    #[cfg(windows)]
    if !left.source.is_remote() || !right.source.is_remote() {
        let mut seen = BTreeSet::new();
        if paths
            .iter()
            .any(|p| !seen.insert(p.to_string_lossy().to_lowercase()))
        {
            return Err(invalid("names collide on Windows"));
        }
    }
    for path in paths {
        progress.checkpoint()?;
        if path.ancestors().any(|parent| blocked.contains(parent)) {
            continue;
        }
        let l = a.entries.get(path);
        let r = b.entries.get(path);
        let Some((action, reason)) = choose(l, r, &options, options.prefer.get(path).copied())
        else {
            continue;
        };
        if action.deletes() && folders_to_keep.contains(path.as_path()) {
            continue;
        }
        let (source, target) = if action.targets_left() {
            (r, l)
        } else {
            (l, r)
        };
        let entry = source
            .or(target)
            .ok_or_else(|| invalid("missing comparison record"))?;
        let row = Row {
            path: path.clone(),
            action,
            reason,
            bytes: entry.size.unwrap_or_default(),
            folder: entry.folder,
        };
        if action.deletes() {
            deletes.push(row);
        } else {
            changes.push(row);
        }
    }
    // A replacement or addition that fails must never be followed by deletions.
    changes.extend(deletes.into_iter().rev());
    let mut hash = Sha256::new();
    for root in [&left, &right] {
        hash.update(serde_json::to_vec(&(
            root.source.transfer_endpoint(),
            root.storage_path(),
        ))?);
    }
    serde_json::to_writer(&mut hash, &(&options, &a, &b, &changes))?;
    let token = format!("{:x}", hash.finalize());
    Ok(Plan {
        roots: [left, right],
        trees: [a, b],
        options,
        rows: changes,
        token,
    })
}

fn storage_root(location: &Location) -> io::Result<PathBuf> {
    if location.source.is_remote() {
        Ok(location.storage_path())
    } else {
        location.path.canonicalize()
    }
}

fn choose(
    l: Option<&Record>,
    r: Option<&Record>,
    options: &SyncOptions,
    preferred: Option<Side>,
) -> Option<(Change, Reason)> {
    use Change::*;
    use Mode::*;
    use Reason::*;
    let (a, b) = match (l, r) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => {
            return match options.mode {
                Pull => None,
                MirrorPull => Some((DeleteLeft, OnlyLeft)),
                _ => Some((if a.folder { CreateRight } else { CopyRight }, OnlyLeft)),
            };
        }
        (None, Some(b)) => {
            return match options.mode {
                Push => None,
                Mirror => Some((DeleteRight, OnlyRight)),
                _ => Some((if b.folder { CreateLeft } else { CopyLeft }, OnlyRight)),
            };
        }
        (None, None) => return None,
    };
    if a.folder != b.folder {
        return Some((Conflict, TypeMismatch));
    }
    if a.folder {
        return None;
    }
    let delta = a.modified_ns.zip(b.modified_ns).map(|(x, y)| x - y);
    let tolerance = i128::from(options.tolerance_secs) * 1_000_000_000;
    let same_time = delta.is_some_and(|d| d.abs() <= tolerance);
    let same_content = if options.checksum {
        a.sha256.is_some() && a.sha256 == b.sha256
    } else {
        same_time && a.size.is_some() && a.size == b.size
    };
    if same_content {
        return None;
    }
    match preferred {
        Some(Side::Left) => return Some((ReplaceRight, PreferredLeft)),
        Some(Side::Right) => return Some((ReplaceLeft, PreferredRight)),
        None => {}
    }
    let reason = match delta {
        Some(d) if d > tolerance => NewerLeft,
        Some(d) if d < -tolerance => NewerRight,
        _ => Ambiguous,
    };
    let action = match (options.mode, reason) {
        (Mirror, _) | (Push | Both, NewerLeft) => ReplaceRight,
        (MirrorPull, _) | (Pull | Both, NewerRight) => ReplaceLeft,
        (Push, NewerRight) | (Pull, NewerLeft) => return None,
        _ => Conflict,
    };
    Some((action, reason))
}

impl Plan {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn options(&self) -> &SyncOptions {
        &self.options
    }
    pub fn roots(&self) -> &[Location; 2] {
        &self.roots
    }
    pub fn token(&self) -> &str {
        &self.token
    }
    pub fn has_conflicts(&self) -> bool {
        self.rows.iter().any(|r| r.action == Change::Conflict)
    }
    pub fn bytes(&self) -> u64 {
        self.rows
            .iter()
            .filter(|r| !r.action.deletes() && r.action != Change::Conflict)
            .fold(0u64, |sum, row| sum.saturating_add(row.bytes))
    }

    /// Include instantaneous operations in the progress bar, as Manifest does.
    pub fn prepare_progress(&self, progress: &CopyProgress) {
        let total = self
            .rows
            .iter()
            .fold(0u64, |sum, row| sum.saturating_add(row.bytes));
        progress.prepare_batch(total, self.rows.len());
    }

    pub fn read_only_target(&self) -> bool {
        self.rows.iter().any(|row| {
            row.action != Change::Conflict
                && self.roots[usize::from(!row.action.targets_left())]
                    .source
                    .publication()
                    == Publication::ReadOnly
        })
    }

    /// Re-list both sides and reject stale confirmations before doing any work.
    /// Each operation rechecks its source, destination and parent directories.
    pub fn apply(&self, progress: &CopyProgress) -> io::Result<u64> {
        if self.has_conflicts() {
            return Err(invalid("unresolved conflicts"));
        }
        if self.read_only_target() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "read-only destination",
            ));
        }
        let current = compare(
            self.roots[0].clone(),
            self.roots[1].clone(),
            self.options.clone(),
            progress,
        )?;
        if current.token != self.token {
            return Err(invalid("sync preview changed, compare again"));
        }
        drop(current);
        self.prepare_progress(progress);
        let mut created = [BTreeMap::new(), BTreeMap::new()];
        for (index, row) in self.rows.iter().enumerate() {
            progress.checkpoint()?;
            self.apply_row(row, &mut created, progress)
                .map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!(
                            "completed {index} of {} · {} · {error}",
                            self.rows.len(),
                            row.path.display()
                        ),
                    )
                })?;
        }
        Ok(self.rows.len() as u64)
    }

    fn apply_row(
        &self,
        row: &Row,
        created: &mut [BTreeMap<PathBuf, Option<u128>>; 2],
        progress: &CopyProgress,
    ) -> io::Result<()> {
        use Change::*;
        let dst = usize::from(!row.action.targets_left());
        let src = 1 - dst;
        let path = &row.path;
        let origin = &self.roots[src];
        let target = &self.roots[dst];
        let from = project(origin, path)?;
        let to = project(target, path)?;
        for (side, additions) in created.iter().enumerate() {
            self.trees[side].check_parents(&self.roots[side], path, additions)?;
        }
        let dest_entry = self.trees[dst].check_item(target, path, progress)?;
        let source_entry = self.trees[src].check_item(origin, path, progress)?;
        progress.checkpoint()?;
        match row.action {
            CreateLeft | CreateRight => {
                let source = source_entry.ok_or_else(|| invalid("folder vanished"))?;
                target.source.create_dir(&to)?;
                progress.completed_directory(&source, Some(&to));
                created[dst].insert(path.clone(), target.source.transfer_id(&to)?);
            }
            DeleteLeft | DeleteRight => {
                let Some(existing) = dest_entry else {
                    return Ok(());
                };
                // Never expand a directory at deletion time. Only the exact
                // children in the reviewed snapshot were approved for removal.
                if existing.kind == Kind::Folder {
                    if !target.source.list_tree(&to)?.is_empty() {
                        return Err(io::ErrorKind::DirectoryNotEmpty.into());
                    }
                    progress.checkpoint()?;
                    target.source.remove_checked(
                        &to,
                        Kind::Folder,
                        self.trees[dst].entries[path].id,
                    )?;
                    progress.completed_directory(&existing, None);
                } else {
                    let manifest = Manifest::scan(parent(target, &to)?, vec![existing], progress)?;
                    self.trees[dst].check_item(target, path, progress)?;
                    self.trees[src].check_item(origin, path, progress)?;
                    manifest.execute(Action::Delete, None, &transfer_options(None), progress)?;
                }
            }
            CopyLeft | CopyRight | ReplaceLeft | ReplaceRight => {
                let source = source_entry.ok_or(io::ErrorKind::NotFound)?;
                let dest = parent(target, &to)?;
                let manifest = Manifest::scan(parent(origin, &from)?, vec![source], progress)?;
                self.trees[src].check_item(origin, path, progress)?;
                let options = transfer_options(Some(&dest));
                if let Some(previous) = dest_entry {
                    let id = self.trees[dst].entries[path].id;
                    manifest.replace_matching(&dest, &previous, id, &options, progress)?;
                } else {
                    manifest.execute(Action::Copy, Some(&dest), &options, progress)?;
                }
            }
            Conflict => return Err(invalid("unresolved conflict")),
        }
        Ok(())
    }
}

fn parent(root: &Location, path: &Path) -> io::Result<Location> {
    Ok(root.at(path.parent().ok_or(io::ErrorKind::InvalidInput)?.into()))
}

/// Object stores assign a publication timestamp and cannot preserve mtime.
pub fn transfer_options(destination: Option<&Location>) -> Options {
    Options {
        collision: Collision::Fail,
        verify: true,
        preserve_time: destination
            .is_some_and(|dest| dest.source.publication() == Publication::Staged),
        ..Default::default()
    }
}
