use super::*;
use itinavis_import::Tab;
use std::path::{Component, Path};

// Imported locations are data only. Even explicit batch opening excludes mapped
// drives, junctions and symlinks, including those in intermediate directories.
fn available(path: &Path) -> bool {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::{os::windows::fs::MetadataExt, path::Prefix};
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return false;
        };
        let root = [letter as u16, 58, 92, 0];
        // SAFETY: root is a NUL-terminated drive root, valid for this call.
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) } != 3 {
            return false;
        }
        if path.to_string_lossy()[2..].contains(':') {
            return false;
        }
        path.ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .all(|p| {
                fs::symlink_metadata(p)
                    .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
            })
    }
    #[cfg(not(windows))]
    {
        !path.to_string_lossy().starts_with("//")
            && path
                .ancestors()
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .all(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
    }
}

impl Workspace {
    pub(super) fn import_groups(&self) -> [PaneId; 2] {
        let mut panes = self
            .layout
            .panes()
            .into_iter()
            .filter(|id| self.groups.contains_key(id));
        [
            panes.next().unwrap_or_else(|| self.group(self.active)),
            panes.next().unwrap_or(self.next_id),
        ]
    }

    pub(super) fn open_imported(&self, win: &mut Window, cx: &mut Context<Self>) {
        let lists = self.settings.imported.tabs.clone();
        let job = cx.background_spawn(async move {
            let mut skipped = 0;
            let lists = lists.map(|mut list| {
                let before = list.len();
                list.retain(|t| available(Path::new(&t.path)));
                skipped += before - list.len();
                list
            });
            (lists, skipped)
        });
        cx.spawn_in(win, async move |owner, cx| {
            let (lists, skipped) = job.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                w.append_imported(lists, win, cx);
                w.notice = Some(format!("{} · {skipped}", label("tabs_pending")));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn append_imported(
        &mut self,
        lists: [Vec<Tab>; 2],
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if lists.iter().all(Vec::is_empty) {
            return;
        }
        self.dismiss_preview();
        let groups = self.import_groups();
        let initial = self.group(self.active);
        let mut chosen = self.active;
        // Allocate the right pane before adding any tabs to preserve its settings ID.
        if !lists[1].is_empty() && !self.groups.contains_key(&groups[1]) {
            let id = self.split_leaf(self.active, SplitAxis::Columns);
            self.solo = false;
            self.add_files(id, self.local.at(PathBuf::from(&lists[1][0].path)), win, cx);
            self.configure_tab(id, &lists[1][0], cx);
        }
        for (group, list) in groups.into_iter().zip(lists) {
            if list.is_empty() {
                continue;
            }
            let mut last = *self.groups[&group].tabs.last().unwrap();
            let mut active = None;
            for tab in list {
                let path = PathBuf::from(&tab.path);
                let found = self.groups[&group]
                    .tabs
                    .iter()
                    .find(|id| {
                        let slot = &self.files[id];
                        let p = slot.pane.read(cx);
                        !p.folder().source.is_remote()
                            && p.folder().path == path
                            && p.filter() == tab.filter
                            && (tab.filter.is_empty()
                                || p.filter_mode() == itinavis_files_ui::FilterMode::EXACT)
                            && slot.title.as_deref().unwrap_or("") == tab.title
                    })
                    .copied();
                let id = if let Some(id) = found {
                    id
                } else {
                    self.create_tab(last, Some(self.local.at(path)), win, cx);
                    self.configure_tab(self.active, &tab, cx);
                    self.active
                };
                if tab.active {
                    active = Some(id);
                }
                last = id;
            }
            if let Some(id) = active {
                self.select_tab(id, win, cx);
                if group == initial {
                    chosen = id;
                }
            }
        }
        self.select_tab(chosen, win, cx);
        self.save_layout(cx);
    }

    fn configure_tab(&mut self, id: usize, tab: &Tab, cx: &mut Context<Self>) {
        let slot = self.files.get_mut(&id).unwrap();
        slot.title = (!tab.title.is_empty()).then(|| tab.title.clone());
        slot.pinned = tab.pinned;
        slot.pane.update(cx, |p, cx| {
            let mut columns = p.columns().clone();
            if let Some(brief) = tab.brief {
                columns.local.brief = brief;
                columns.local.layout = itinavis_files_ui::FileLayout::List;
            }
            if !tab.sort.is_empty() {
                columns.local.sort = plan::sort_keys(&tab.sort);
            }
            p.set_columns(columns, cx);
            if tab.tree {
                p.set_navigation(itinavis_files_ui::Navigation::Tree, cx);
            } else if tab.brief.is_some() {
                p.set_navigation(itinavis_files_ui::Navigation::Panels, cx);
            }
            if !tab.filter.is_empty() {
                p.set_filter_with_mode(&tab.filter, itinavis_files_ui::FilterMode::EXACT, cx);
            }
            p.set_path_locked(tab.locked, cx);
        });
    }
}
#[cfg(test)]
#[::core::prelude::v1::test]
fn explicit_open_never_uses_network_or_relative_paths() {
    for s in [
        r"\\example\files",
        r"\\?\C:\",
        r"..\here",
        "sftp://host/files",
        "",
    ] {
        assert!(!available(Path::new(s)));
    }
    let dir = crate::tests::unlinked_tempdir();
    assert!(available(dir.path()));
    assert!(!available(&dir.path().join("missing")));
}
