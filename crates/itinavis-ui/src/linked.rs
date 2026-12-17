//! Mirror relative navigation in a second tab without changing its selection on a failed lookup.
use super::{Arc, Context, EntityId, Location, PaneId, PathBuf, Task, Workspace, label};
use gpui_kit::AppContext;
use itinavis_files::{Entry, Kind};

#[gpui_kit::test]
async fn paired_navigation_changes_the_peer_once_and_stops_before_a_missing_folder(
    cx: &mut gpui_kit::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let left = temp.path().join("a");
    let right = temp.path().join("b");
    std::fs::create_dir_all(left.join("sub/missing")).unwrap();
    std::fs::create_dir_all(right.join("sub")).unwrap();
    let folder = Location {
        source: std::sync::Arc::new(itinavis_files::LocalFiles),
        path: left.clone(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let peer = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                w.split(crate::SplitAxis::Columns, win, cx);
                let id = w.active;
                w.files[&id]
                    .pane
                    .update(cx, |p, cx| p.go_to(right.clone(), cx));
                id
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        w.update(cx, |w, cx| {
            w.activate(0, cx);
            w.link_folders(cx);
            assert!(w.linked.is_some());
            w.files[&0]
                .pane
                .update(cx, |p, cx| p.go_to(left.join("sub"), cx));
        })
    });
    cx.run_until_parked();
    cx.update(|cx| {
        w.update(cx, |w, cx| {
            assert_eq!(
                w.files[&peer].pane.read(cx).folder().path,
                right.join("sub")
            );
            w.files[&0]
                .pane
                .update(cx, |p, cx| p.go_to(left.join("sub/missing"), cx));
        })
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(w.read(cx).linked.is_none());
        assert_eq!(
            w.read(cx).files[&peer].pane.read(cx).folder().path,
            right.join("sub")
        );
    });
}
use std::{
    io,
    path::{Component, Path},
};

pub(super) struct Pair {
    tabs: [PaneId; 2],
    entities: [EntityId; 2],
    roots: [Location; 2],
    previous: [PathBuf; 2],
    pending: Option<Task<()>>,
}

fn corresponding(
    source: &Location,
    root: &Path,
    dest: &Location,
) -> io::Result<(PathBuf, Vec<Entry>)> {
    let relative = source
        .path
        .strip_prefix(root)
        .map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut path = dest.path.clone();
    let mut from = root.to_owned();
    if dest.source.is_link(&path)? || source.source.is_link(&from)? {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for part in relative.components() {
        let Component::Normal(name) = part else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        from.push(name);
        if source.source.is_link(&from)? {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let real = source.source.transfer_name(&from)?;
        path = dest.source.child(&path, &real)?;
        if dest
            .source
            .transfer_info(&path)?
            .is_none_or(|item| item.kind != Kind::Folder)
            || dest.source.is_link(&path)?
        {
            return Err(io::ErrorKind::NotFound.into());
        }
    }
    let entries = dest.source.list(&path)?;
    Ok((path, entries))
}

impl Workspace {
    pub(super) fn link_folders(&mut self, cx: &mut Context<Self>) {
        if self.linked.take().is_some() {
            self.notice = Some(label("navigation.disabled"));
        } else if let Some(roots) = self.sync_pair(cx)
            && let Some(other) = self.layout.neighbor(self.group(self.active))
        {
            let tabs = [self.active, self.groups[&other].active];
            if tabs
                .iter()
                .any(|id| self.files[id].pane.read(cx).path_locked() || self.locked(*id, cx))
            {
                self.notice = Some(label("tabs.status.path_locked"));
            } else {
                self.linked = Some(Pair {
                    tabs,
                    entities: tabs.map(|id| self.files[&id].pane.entity_id()),
                    previous: roots.each_ref().map(|l| l.path.clone()),
                    roots,
                    pending: None,
                });
                self.notice = Some(label("navigation.enabled"));
            }
        }
        cx.notify();
    }

    pub(super) fn follow_folder(&mut self, id: PaneId, cx: &mut Context<Self>) {
        let Some(link) = &self.linked else { return };
        let Some(i) = link.tabs.iter().position(|&n| n == id) else {
            return;
        };
        let peer = link.tabs[1 - i];
        if link
            .tabs
            .iter()
            .zip(link.entities)
            .zip(&link.roots)
            .any(|((&n, entity), root)| {
                self.files.get(&n).is_none_or(|s| {
                    s.pane.entity_id() != entity
                        || s.terminal_tab
                        || !Arc::ptr_eq(&s.pane.read(cx).folder().source, &root.source)
                }) || self.locked(n, cx)
            })
        {
            self.linked = None;
            self.notice = Some(label("navigation.disabled"));
            return;
        }
        let pane = self.files[&id].pane.read(cx);
        if !pane.ready() || pane.folder().path == link.previous[i] {
            return;
        }
        let other = self.files[&peer].pane.clone();
        let target = other.read(cx);
        if !target.ready()
            || target.path_locked()
            || self.groups[&self.group(peer)].active != peer
            || self.groups[&self.group(id)].active != id
            || self.solo
        {
            self.linked = None;
            self.notice = Some(label("navigation.disabled"));
            return;
        }
        let source = pane.folder().clone();
        let before = target.folder().clone();
        let root = link.roots[i].path.clone();
        let dest = link.roots[1 - i].clone();
        let present = source.path.clone();
        let link = self.linked.as_mut().unwrap();
        link.previous[i] = present.clone();
        let job = cx.background_spawn(async move { corresponding(&source, &root, &dest) });
        link.pending = Some(cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |w, cx| {
                let mut ok = false;
                if let Ok((path, entries)) = result
                    && w.files
                        .get(&id)
                        .is_some_and(|s| s.pane.read(cx).folder().path == present)
                    && w.files.get(&peer).is_some_and(|s| s.pane == other)
                    && !w.locked(peer, cx)
                    && !w.locked(id, cx)
                    && let Some(pair) = w.linked.as_mut()
                {
                    pair.previous[1 - i] = path.clone();
                    ok = other.update(cx, |p, cx| p.follow_folder(&before, path, entries, cx));
                }
                if !ok {
                    w.linked = None;
                    w.notice = Some(label("navigation.missing"))
                }
                cx.notify();
            });
        }));
    }
}

#[test]
fn nested_siblings_must_exist_and_cannot_escape_the_original_root() {
    let temp = tempfile::tempdir().unwrap();
    let left = temp.path().join("left");
    let right = temp.path().join("right");
    for p in [&left, &right] {
        std::fs::create_dir_all(p.join("same/leaf")).unwrap()
    }
    let src = Location {
        source: std::sync::Arc::new(itinavis_files::LocalFiles),
        path: left.join("same/leaf"),
    };
    let dest = src.at(right.clone());
    assert_eq!(
        corresponding(&src, &left, &dest).unwrap().0,
        right.join("same/leaf")
    );
    assert!(corresponding(&src, temp.path().join("outside").as_path(), &dest).is_err());
    std::fs::create_dir(left.join("missing")).unwrap();
    assert!(corresponding(&src.at(left.join("missing")), &left, &dest).is_err());
    assert!(!right.join("missing").exists());
}
