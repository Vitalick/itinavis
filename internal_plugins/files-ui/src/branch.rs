//! The flat view keeps the real paths. No files are moved into the root.
use super::*;
use itinavis_files::FileSource;
use std::io;

pub(super) fn collect(
    source: &dyn FileSource,
    root: &Path,
    options: PaneOptions,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<(Vec<Entry>, usize)> {
    check()?;
    // Use the same no-follow server inventory as a recursive file search.
    let mut tree = source
        .flat_tree(root, check)
        .ok()
        .flatten()
        .filter(|t| t.contains_key(root));
    let mut pending = vec![root.to_owned()];
    let mut files = Vec::new();
    let mut skipped = 0;
    while let Some(dir) = pending.pop() {
        check()?;
        let rows = tree
            .as_mut()
            .and_then(|t| t.remove(&dir))
            .map_or_else(|| source.list_tree(&dir), Ok);
        let entries = match rows {
            Ok(entries) => entries,
            Err(error) if dir == root || error.kind() == io::ErrorKind::Interrupted => {
                return Err(error);
            }
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        for entry in entries {
            check()?;
            if entry.path.parent() != Some(&dir) || entry.path.file_name().is_none() {
                skipped += 1;
                continue;
            }
            if entry.metadata.symlink == Some(true) {
                continue;
            }
            match entry.kind {
                Kind::File => files.push(entry),
                Kind::Folder if filter::visible(&entry, options) => pending.push(entry.path),
                _ => {}
            }
        }
    }
    Ok((files, skipped))
}

impl FilePane {
    pub fn branch_view(&self) -> bool {
        self.branch.is_some()
    }

    pub fn toggle_branch_view(&mut self, cx: &mut Context<Self>) {
        if self.is_computer() || self.is_activity() || self.history.is_empty() {
            return;
        }
        if self
            .load
            .as_ref()
            .is_some_and(|job| job.branch != self.branch_view())
        {
            self.interrupt_navigation(cx);
            return;
        }
        let path = self.folder.path.clone();
        let cursor = self.current().and_then(|entry| {
            let first = entry.path.strip_prefix(&path).ok()?.components().next()?;
            Some(path.join(first))
        });
        self.start_listing(
            Visit {
                path,
                cursor,
                computer: false,
            },
            Some(self.history_ix),
            true,
            !self.branch_view(),
            cx,
        );
    }

    pub(super) fn branch_bar(&self, skipped: usize, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .h_8()
            .flex_shrink_0()
            .bg(cx.theme().list_hover)
            .text_sm()
            .child(
                Button::new("leave-branch")
                    .small()
                    .ghost()
                    .label(format!(
                        "{} · {}",
                        label("menu_branch"),
                        itinavis::shortcut("Ctrl+B")
                    ))
                    .on_click(cx.listener(|p, _, _, cx| p.toggle_branch_view(cx))),
            )
            .when(skipped > 0, |d| {
                d.child(format!("{} · {skipped}", label("scan_skipped")))
            })
    }
}
