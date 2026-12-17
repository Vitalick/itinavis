//! Windows Everything is a source of candidate names only. A trusted ES path
//! belongs to one open search and is never part of a preset.
use super::*;
use itinavis_files::{EntryMetadata, child_path};
use std::fs::{File, OpenOptions};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Prefix};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
};

mod process;
pub(super) use process::Executable;

#[derive(Default)]
pub(super) struct Selection {
    program: Option<Executable>,
    pub enabled: bool,
}

impl Selection {
    pub fn attach(&self, mut query: Query, root: &Location) -> Result<Query, &'static str> {
        if self.enabled {
            if !available(root) || !query.roots.is_empty() {
                return Err("search.index.scope");
            }
            query.index = Some(self.program.clone().ok_or("search.index.bad_program")?);
        }
        Ok(query)
    }
}

impl Search {
    fn choose_index(&mut self, cx: &mut Context<Self>) {
        if !self.location(cx).as_ref().is_some_and(available) {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("search.index.choose").into()),
        });
        cx.spawn(async move |owner, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_spawn(async move { Executable::select(path) })
                .await;
            let _ = owner.update(cx, |s, cx| {
                s.reset(cx);
                s.index = Selection::default();
                match result {
                    Ok(program) => s.index.program = Some(program),
                    Err(e) => s.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn index_form(&self, cx: &Context<Self>) -> Div {
        let path = self
            .index
            .program
            .as_ref()
            .map(|p| p.path.display().to_string());
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("search.index.choose")
                            .small()
                            .label(label("search.index.choose"))
                            .on_click(cx.listener(|s, _, _, cx| s.choose_index(cx))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(path.clone().unwrap_or_else(|| label("search.index.empty"))),
                    )
                    .child(
                        Button::new("search.index.enable")
                            .small()
                            .label(label("search.index.enable"))
                            .disabled(path.is_none())
                            .selected(self.index.enabled)
                            .toggled(self.index.enabled)
                            .on_click(cx.listener(|s, _, _, cx| {
                                if s.index.program.is_some() {
                                    s.index.enabled = !s.index.enabled;
                                    s.reset(cx);
                                }
                            })),
                    ),
            )
            .child(div().text_xs().child(label("search.index.hint")))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("search.index.limits")),
            )
    }
}

pub(super) fn available(root: &Location) -> bool {
    root.source.local_staging() && !root.source.is_remote() && drive(&root.path).is_some()
}

fn drive(path: &Path) -> Option<u8> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return None;
    };
    (parts.next() == Some(Component::RootDir)).then_some(letter)
}

fn scope_error() -> io::Error {
    io::Error::other(label("search.index.scope"))
}

// Pin every component without following reparse points, including junctions.
// Exclude delete sharing to prevent renames while a candidate is being read.
fn pin(path: &Path) -> io::Result<(File, Entry)> {
    let guard = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = guard.metadata()?;
    let attrs = meta.file_attributes();
    if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !(meta.is_file() || meta.is_dir()) {
        return Err(scope_error());
    }
    let entry = Entry {
        path: path.to_owned(),
        kind: if meta.is_dir() {
            Kind::Folder
        } else {
            Kind::File
        },
        size: meta.is_file().then_some(meta.len()),
        metadata: EntryMetadata {
            attributes: Some(attrs),
            modified: meta.modified().ok(),
            ..Default::default()
        },
        hidden: attrs & FILE_ATTRIBUTE_HIDDEN != 0,
        system: attrs & FILE_ATTRIBUTE_SYSTEM != 0,
    };
    Ok((guard, entry))
}

fn pin_folder(path: &Path) -> io::Result<Vec<File>> {
    let letter = drive(path).ok_or_else(scope_error)?;
    let volume = [u16::from(letter), 58, 92, 0];
    // SAFETY: volume is a live NUL-terminated drive root, for example C:\.
    if unsafe { GetDriveTypeW(volume.as_ptr()) } != 3 {
        // DRIVE_FIXED
        return Err(scope_error());
    }
    let mut parent = PathBuf::from(format!("{}:\\", char::from(letter)));
    let mut guards = Vec::new();
    for component in path.components().skip(2) {
        let Component::Normal(name) = component else {
            return Err(scope_error());
        };
        parent = child_path(&parent, name)?;
        let (guard, item) = pin(&parent)?;
        if item.kind != Kind::Folder {
            return Err(scope_error());
        }
        guards.push(guard);
    }
    Ok(guards)
}

/// Pin a local search result and all parent directories during property reads.
/// The returned handles deny renames until the caller finishes reading.
pub(super) fn pin_property(path: &Path) -> io::Result<(Vec<File>, File, Entry)> {
    let parent = path.parent().ok_or_else(scope_error)?;
    let mut guards = pin_folder(parent)?;
    if guards.is_empty() {
        guards.push(pin(parent)?.0);
    }
    let path = child_path(parent, path.file_name().ok_or_else(scope_error)?)?;
    let (file, entry) = pin(&path)?;
    Ok((guards, file, entry))
}

pub(super) struct Scope {
    path: PathBuf,
    _guards: Vec<File>,
}

impl Scope {
    pub fn new(root: &Location) -> io::Result<Self> {
        if !available(root) {
            return Err(scope_error());
        }
        Ok(Self {
            path: root.path.clone(),
            _guards: pin_folder(&root.path)?,
        })
    }

    pub fn candidate(
        &self,
        path: &Path,
        q: &Query,
        options: PaneOptions,
    ) -> io::Result<Option<(Entry, Vec<File>)>> {
        let Ok(relative) = path.strip_prefix(&self.path) else {
            return Ok(None);
        };
        let depth = relative.components().count();
        if depth == 0 || depth - 1 > q.depth || !q.index_candidate(relative) {
            return Ok(None);
        }
        let mut guards = Vec::new();
        let mut parent = self.path.clone();
        for (i, part) in relative.components().enumerate() {
            let Component::Normal(name) = part else {
                return Ok(None);
            };
            parent = child_path(&parent, name)?;
            if i == 0 && q.rules.selected && !q.selection.contains(&parent) {
                return Ok(None);
            }
            let (guard, item) = pin(&parent)?;
            guards.push(guard);
            if !q.visible(&item, options)
                || (item.kind == Kind::Folder
                    && !q.descend(parent.strip_prefix(&self.path).map_err(|_| scope_error())?))
            {
                return Ok(None);
            }
            if i + 1 == depth {
                return Ok(Some((item, guards)));
            }
            if item.kind != Kind::Folder {
                return Ok(None);
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::{Executable, Location, PaneOptions, Query, Scope, Selection, drive};
    use itinavis_files::LocalFiles;
    use std::{fs, path::Path, sync::Arc};

    fn location(folder: &Path) -> Location {
        Location {
            source: Arc::new(LocalFiles),
            path: folder.to_owned(),
        }
    }

    #[test]
    fn local_search_needs_both_an_explicit_program_and_opt_in() {
        for invalid in [
            r"relative",
            r"C:name",
            r"\\server\share",
            r"\\?\C:\temp",
            r"\\.\dev",
        ] {
            assert!(drive(Path::new(invalid)).is_none());
        }
        let dir = tempfile::tempdir().unwrap();
        let root = location(dir.path());
        let q = || Query::new([""; 4], true, false).unwrap();
        let mut choice = Selection {
            enabled: true,
            ..Default::default()
        };
        assert!(choice.attach(q(), &root).is_err());
        let path = dir.path().join("es.exe");
        fs::write(&path, b"MZtest").unwrap();
        choice.program = Some(Executable::select(path).unwrap());
        choice.enabled = false;
        assert!(choice.attach(q(), &root).unwrap().index.is_none());
        choice.enabled = true;
        let mut other = q();
        other.roots.push("@list.txt".to_owned());
        assert!(choice.attach(other, &root).is_err());
        assert!(choice.attach(q(), &root).unwrap().index.is_some());
        assert!(
            choice
                .attach(q(), &location(Path::new(r"\\server\share")))
                .is_err()
        );
    }

    #[test]
    fn candidates_require_live_files_inside_scope_and_reapply_criteria() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("scope");
        let file = folder.join("ok").join("Тест.txt");
        let outside = dir.path().join("outside.txt");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"abc").unwrap();
        fs::write(&outside, b"outside").unwrap();
        let scope = Scope::new(&location(&folder)).unwrap();
        let options = PaneOptions::default();
        let mut q = Query::new(["*.txt", "", "3", "3"], true, false).unwrap();
        for invalid in [
            outside,
            folder.join(r"..\outside.txt"),
            folder.join(r"ok\NUL.txt"),
            folder.join(r"ok\missing.txt"),
            folder.join(r"ok\Тест.txt:secret.txt"),
        ] {
            assert!(
                scope
                    .candidate(&invalid, &q, options)
                    .ok()
                    .flatten()
                    .is_none()
            );
        }
        let (entry, guards) = scope.candidate(&file, &q, options).unwrap().unwrap();
        assert_eq!(entry.size, Some(3));
        assert_eq!(guards.len(), 2);
        assert!(q.accepts(&entry));
        q.depth = 0;
        assert!(scope.candidate(&file, &q, options).unwrap().is_none());
        q.depth = 1;
        q.rules.selected = true;
        assert!(scope.candidate(&file, &q, options).unwrap().is_none());
        q.selection.insert(folder.join("ok"));
        assert!(scope.candidate(&file, &q, options).unwrap().is_some());
        let exclude = Query::new(["*.txt | ok/", "", "", ""], true, false).unwrap();
        assert!(scope.candidate(&file, &exclude, options).unwrap().is_none());
    }
}
