use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod named;
pub(crate) use named::Resume;

#[derive(Serialize, Deserialize)]
struct SavedLayout {
    version: u8,
    startup: view::Environment,
    layout: Layout,
    active: PaneId,
    groups: BTreeMap<PaneId, SavedGroup>,
    ratios: BTreeMap<PaneId, f32>,
    #[serde(default)]
    servers_pinned: bool,
}

#[derive(Serialize, Deserialize)]
struct SavedGroup {
    selected: usize,
    tabs: Vec<SavedTab>,
}

#[derive(Serialize, Deserialize)]
struct SavedTab {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resume: Option<Resume>,
    path: Option<PathBuf>,
    title: Option<String>,
    pinned: bool,
    locked: bool,
    navigation: itinavis_files_ui::Navigation,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    filter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    columns: Option<itinavis_files_ui::ColumnSet>,
}

impl SavedLayout {
    fn valid(&self) -> bool {
        let ids = self.layout.panes();
        let unique = ids.iter().copied().collect::<BTreeSet<_>>();
        ids.len() == unique.len()
            && ids.len() == self.groups.len()
            && unique.contains(&self.active)
            && ids.iter().all(|id| {
                *id < usize::MAX / 2
                    && self
                        .groups
                        .get(id)
                        .is_some_and(|group| group.selected < group.tabs.len())
            })
            && self.ratios.values().all(|v| (0.01..=0.99).contains(v))
    }
}

impl Workspace {
    fn snapshot(&self, cx: &App) -> SavedLayout {
        self.capture_layout(false, cx)
    }
    fn capture_layout(&self, named: bool, cx: &App) -> SavedLayout {
        let mut layout = self.layout.clone();
        if let Some(preview) = &self.preview
            && preview.temporary
        {
            layout.close(preview.target);
        }
        let groups = self
            .groups
            .iter()
            .map(|(&id, group)| {
                let mut selected = 0;
                let mut tabs = Vec::new();
                let defaults = self.settings.columns_for(id);
                for &tab in &group.tabs {
                    let slot = &self.files[&tab];
                    let pane = slot.pane.read(cx);
                    let folder = pane.folder();
                    // Do not store connection information or reopen a network session on startup.
                    let resume = named.then(|| Resume::capture(slot, cx)).flatten();
                    if resume.is_none() && (folder.source.is_remote() || !restorable(&folder.path))
                    {
                        continue;
                    }
                    if tab == group.active {
                        selected = tabs.len();
                    }
                    tabs.push(SavedTab {
                        path: resume.is_none().then(|| folder.path.clone()),
                        title: slot
                            .title
                            .clone()
                            .filter(|_| !matches!(resume, Some(Resume::Hidden))),
                        pinned: slot.pinned,
                        locked: pane.path_locked(),
                        navigation: pane.navigation(),
                        filter: if resume.is_some() {
                            String::new()
                        } else {
                            pane.filter().to_owned()
                        },
                        resume,
                        columns: (pane.columns().local != defaults.local)
                            .then(|| pane.columns().local.clone()),
                    });
                }
                if tabs.is_empty() {
                    tabs.push(SavedTab {
                        resume: None,
                        path: None,
                        title: None,
                        pinned: false,
                        locked: false,
                        navigation: self.settings.startup.navigation,
                        filter: String::new(),
                        columns: None,
                    });
                }
                (id, SavedGroup { selected, tabs })
            })
            .collect();
        SavedLayout {
            version: 1,
            // A new startup preference must take precedence over this window on restart.
            startup: self.layout_startup,
            layout,
            active: self.group(self.active),
            groups,
            ratios: self.ratios.clone(),
            servers_pinned: self.servers_visible(),
        }
    }

    pub(crate) fn save_layout(&mut self, cx: &mut Context<Self>) {
        if self.secondary_window
            || !self.settings.restore_layout
            || !self.settings.configured
            || self.settings.read_error.is_some()
        {
            return;
        }
        let result = settings::config_file("workspace.json").and_then(|path| {
            if path.exists() {
                let previous: SavedLayout = serde_json::from_slice(&std::fs::read(&path)?)?;
                if previous.version != 1 {
                    return Err(std::io::ErrorKind::Unsupported.into());
                }
            }
            settings::write_json(&path, &self.snapshot(cx))
        });
        if let Err(e) = result {
            self.settings_error = Some(e.to_string());
            cx.notify();
        }
    }

    pub(crate) fn restore_layout(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.settings.restore_layout
            || !self.settings.configured
            || self.mode != view::WorkMode::Files
        {
            return false;
        }
        let Ok(path) = settings::config_file("workspace.json") else {
            return false;
        };
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        let Ok(saved) = serde_json::from_slice::<SavedLayout>(&bytes) else {
            return false;
        };
        if saved.version != 1 || !saved.valid() || saved.startup != self.settings.startup {
            return false;
        }
        self.install_layout(saved, false, win, cx);
        true
    }

    fn install_layout(
        &mut self,
        saved: SavedLayout,
        named: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.files.clear();
        self.layout = saved.layout;
        self.ratios = saved.ratios;
        self.next_id = saved.groups.keys().max().copied().unwrap_or_default() + 1;
        self.groups.clear();
        let mut sources = Vec::new();
        for (pane, group) in saved.groups {
            let mut tabs = Vec::new();
            for (ix, tab) in group.tabs.into_iter().enumerate() {
                let id = if ix == 0 {
                    pane
                } else {
                    self.next_id += 1;
                    self.next_id - 1
                };
                tabs.push(id);
                sources.push((id, tab));
            }
            self.groups.insert(
                pane,
                Group {
                    active: tabs[group.selected],
                    tabs,
                },
            );
        }
        self.active = self.groups[&saved.active].active;
        self.recent = vec![self.active];
        for (id, tab) in sources {
            let explicit = !named && id == self.active && crate::startup::explicit_folder();
            if named && let Some(resume) = tab.resume {
                self.add_files(id, remote::channels::terminal_location(), win, cx);
                let slot = self.files.get_mut(&id).unwrap();
                slot.resume = Some(resume);
                slot.title = tab.title;
                slot.pinned = tab.pinned;
                continue;
            }
            let path = tab.path.filter(|p| !explicit && restorable(p));
            let restored = path.is_some();
            let folder = path.map_or_else(|| self.local.clone(), |p| self.local.at(p));
            self.add_files(id, folder, win, cx);
            let slot = self.files.get_mut(&id).unwrap();
            slot.title = tab.title.filter(|_| restored);
            slot.pinned = tab.pinned && restored;
            slot.pane.update(cx, |p, cx| {
                p.set_navigation(tab.navigation, cx);
                if restored {
                    if let Some(local) = tab.columns {
                        let mut columns = p.columns().clone();
                        columns.local = local;
                        p.set_columns(columns, cx);
                    }
                    p.set_filter(&tab.filter, cx);
                }
                p.set_path_locked(tab.locked && restored, cx);
            });
        }
        if saved.servers_pinned && !self.servers_visible() {
            self.toggle_servers(win, cx);
        }
        cx.notify();
    }
}

fn restorable(path: &std::path::Path) -> bool {
    if !path.is_absolute() || path.to_str().is_none() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    {
        true
    }
}
