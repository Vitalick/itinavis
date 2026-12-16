use super::*;
use std::{io, path::Component};

// A snapshot is not permission to traverse a directory that has become a link.
pub(super) fn resolve(
    root: &Location,
    relative: &Path,
    kind: Kind,
    open: bool,
    options: PaneOptions,
    mask: &filter::Mask,
) -> io::Result<(Visit, Vec<Entry>)> {
    let mut path = root.path.clone();
    if relative.as_os_str().is_empty() || root.source.is_link(&path)? {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        let next = if root.source.is_remote() {
            path.join(name)
        } else {
            itinavis_files::child_path(&path, name)?
        };
        if root.source.is_link(&next)? {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let last = parts.peek().is_none();
        let expected = if last { kind } else { Kind::Folder };
        let entries = root.source.list(&path)?;
        let Some(entry) = entries
            .iter()
            .find(|e| e.path == next && e.kind == expected)
        else {
            return Err(io::Error::other(label("map_changed")));
        };
        if !filter::visible(entry, options) || (last && !mask.accepts(entry)) {
            return Err(io::Error::other(label("map_filtered")));
        }
        if last && !(open && kind == Kind::Folder) {
            return Ok((
                Visit {
                    path,
                    cursor: Some(next),
                    computer: false,
                },
                entries,
            ));
        }
        path = next;
    }
    let entries = root.source.list(&path)?;
    Ok((
        Visit {
            path,
            cursor: None,
            computer: false,
        },
        entries,
    ))
}

impl FilePane {
    pub(super) fn open_tile(&mut self, id: usize, open: bool, cx: &mut Context<Self>) {
        if !self.ready() {
            return;
        }
        let Some(map) = self.map.as_mut() else { return };
        let relative = map.report.path_below(map.root, id);
        let kind = map.report.nodes[id].kind;
        let root = self.folder.clone();
        let options = self.options;
        let mask = self.mask.clone();
        self.error = None;
        // Closing the map, picking another item or refreshing the listing
        // drops this task, even if the source is still answering the request.
        map.opening = Some(cx.spawn(async move |owner, cx| {
            let (root, result) = cx
                .background_spawn(async move {
                    let result = resolve(&root, &relative, kind, open, options, &mask);
                    (root, result)
                })
                .await;
            let _ = owner.update(cx, |pane, cx| {
                let Some(map) = pane.map.as_mut() else { return };
                map.opening = None;
                cx.notify();
                if !pane.ready()
                    || pane.folder.path != root.path
                    || !Arc::ptr_eq(&pane.folder.source, &root.source)
                {
                    return;
                }
                let (visit, entries) = match result {
                    Ok(listing) => listing,
                    Err(error) => {
                        pane.error = Some(error.to_string());
                        return;
                    }
                };
                let ix = (visit.path == pane.folder.path).then_some(pane.history_ix);
                if pane.blocked_by_lock(&visit.path, cx) {
                    return;
                }
                pane.accept_listing(visit, ix, entries, cx);
                if open && kind == Kind::File {
                    pane.open(cx);
                }
            });
        }));
        cx.notify();
    }
}
