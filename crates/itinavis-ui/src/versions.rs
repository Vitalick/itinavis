//! S3 revision inspector. Freeze the reviewed file and version IDs when opening
//! a dialog. Never re-resolve them against a subsequently selected tab.
use super::*;
use itinavis_files::{
    Publication,
    transfer::Action,
    versions::{History, Revision},
};
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};

mod render;

impl Workspace {
    pub(super) fn version_dialog(&self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.active_pane(cx).selected_file() else {
            return;
        };
        let owner = cx.weak_entity();
        let history = cx.new(|cx| {
            let mut view = Inspector {
                owner,
                file,
                page: History {
                    entries: vec![],
                    next: None,
                },
                cursors: vec![],
                selected: None,
                latest: None,
                base: None,
                busy: false,
                detail: String::new(),
                cancel: Arc::default(),
            };
            view.load(Vec::new(), cx);
            view
        });
        win.focus(&self.focus, cx);
        win.open_dialog(cx, move |dialog, win, _| {
            dialog
                .title(label("object_versions"))
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 50.))
                .child(history.clone())
        });
    }
}

struct Inspector {
    owner: WeakEntity<Workspace>,
    file: Location,
    page: History,
    cursors: Vec<String>,
    selected: Option<Revision>,
    latest: Option<Revision>,
    base: Option<Revision>,
    busy: bool,
    detail: String,
    cancel: Arc<AtomicBool>,
}

impl Drop for Inspector {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
enum Inspect {
    Preview,
    Compare,
    Properties,
    Tags,
}

impl Inspector {
    fn load(&mut self, cursors: Vec<String>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.detail.clear();
        let file = self.file.clone();
        let cursor = cursors.last().cloned();
        let task = cx.background_spawn(async move {
            file.version_store()?.history(&file.path, cursor.as_deref())
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Err(e) => this.detail = e.to_string(),
                    Ok(page) => {
                        if cursors.is_empty() {
                            this.latest = page.entries.iter().find(|r| r.current).cloned();
                            this.base = this.latest.clone().filter(|v| v.size.is_some());
                        }
                        this.selected = page.entries.first().cloned();
                        this.page = page;
                        if this.page.next.as_ref().is_some_and(|c| cursors.contains(c)) {
                            this.page.next = None;
                            this.detail = label("versions_loop");
                        }
                        this.cursors = cursors;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn inspect(&mut self, what: Inspect, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(selected) = self.selected.clone() else {
            return;
        };
        self.busy = true;
        self.detail.clear();
        let file = self.file.clone();
        let base = self.base.clone();
        let cancel = self.cancel.clone();
        let task =
            cx.background_spawn(
                async move { inspect(&file, &selected, what, base.as_ref(), &cancel) },
            );
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                this.busy = false;
                this.detail = result.unwrap_or_else(|e| e.to_string());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn export(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(selected) = &self.selected else {
            return;
        };
        match self.file.snapshot(selected) {
            Ok((source, entry)) => {
                let name = source.source.display_path(&entry.path);
                win.close_dialog(cx);
                let _ = self.owner.update(cx, |w, cx| {
                    w.transfer_entries(Action::Copy, source, name, vec![entry], win, cx)
                });
            }
            Err(e) => {
                self.detail = e.to_string();
                cx.notify();
            }
        }
    }

    fn restorable(&self) -> Option<(&Revision, &Revision)> {
        let selected = self.selected.as_ref()?;
        let current = self.latest.as_ref()?;
        (self.file.source.publication() == Publication::Conditional
            && current.size.is_some()
            && selected.size.is_some()
            && !selected.current
            && selected.id != current.id
            && selected.id != "null"
            && current.id != "null")
            .then_some((selected, current))
    }

    fn confirm(&self, win: &mut Window, cx: &mut Context<Self>) {
        let Some((selected, current)) = self.restorable() else {
            return;
        };
        let text = format!(
            "{}\n{}\n\n{}\n{} · {}",
            label("versions_confirm"),
            self.file.source.display_path(&self.file.path),
            selected.id,
            label("versions_current"),
            current.id
        );
        let target = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let target = target.clone();
            dialog
                .confirm()
                .title(label("versions_restore"))
                .button_props(commands::buttons("versions_restore"))
                .child(text.clone())
                .on_ok(move |_, _, cx| {
                    let _ = target.update(cx, |this, cx| this.restore(cx));
                    true
                })
        });
    }

    fn restore(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some((selected, current)) = self.restorable() else {
            return;
        };
        let (selected, current) = (selected.clone(), current.clone());
        self.busy = true;
        self.detail.clear();
        let file = self.file.clone();
        let owner = self.owner.clone();
        let parent = file.path.parent().map(|p| file.at(p.to_owned()));
        let task = cx.background_spawn(async move {
            file.version_store()?
                .restore(&file.path, &selected, &current)
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = owner.update(cx, |w, cx| {
                if let Some(folder) = parent {
                    w.refresh_location(&folder, cx);
                }
                w.notice = Some(match &result {
                    Ok(()) => label("versions_done"),
                    Err(e) => e.to_string(),
                });
                cx.notify();
            });
            let _ = entity.update(cx, |this, cx| {
                this.busy = false;
                // The response may be indeterminate after a connection loss.
                // Require a fresh history before allowing another restore.
                this.latest = None;
                match result {
                    Ok(()) => {
                        this.load(vec![], cx);
                        this.detail = label("versions_done");
                    }
                    Err(e) => this.detail = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn inspect(
    file: &Location,
    selected: &Revision,
    what: Inspect,
    base: Option<&Revision>,
    cancel: &AtomicBool,
) -> io::Result<String> {
    let store = file.version_store()?;
    match what {
        Inspect::Preview => {
            let stream = store.read_revision(
                &file.path,
                selected,
                Some(itinavis_viewer::PREVIEW_LIMIT as u64 + 1),
            )?;
            let preview = Viewer::default().read(&file.path, stream)?;
            let mut body = preview.body;
            const MAX_TEXT: usize = 32768;
            if preview.truncated || body.len() > MAX_TEXT {
                body.truncate(body.floor_char_boundary(MAX_TEXT.min(body.len())));
                body = format!("{}\n\n{body}", label("versions_truncated"));
            }
            Ok(body)
        }
        Inspect::Properties | Inspect::Tags => {
            let rows = if matches!(what, Inspect::Tags) {
                store.tags(&file.path, selected)?
            } else {
                store.properties(&file.path, selected)?
            };
            if rows.is_empty() {
                return Ok(label("versions_no_props"));
            }
            Ok(rows
                .into_iter()
                .map(|(k, v)| format!("{k} = {v}"))
                .collect::<Vec<_>>()
                .join("\n"))
        }
        Inspect::Compare => {
            let other = base.ok_or(io::ErrorKind::InvalidInput)?;
            let a = store.read_revision(&file.path, selected, None)?;
            let b = store.read_revision(&file.path, other, None)?;
            let len = selected
                .size
                .zip(other.size)
                .ok_or(io::ErrorKind::InvalidInput)?;
            let diff = first_difference(a, b, len, cancel)?;
            Ok(match diff {
                Some(offset) => format!("{} {offset}", label("versions_offset")),
                None => label("versions_same"),
            })
        }
    }
}

fn first_difference(
    mut a: impl Read,
    mut b: impl Read,
    (left, right): (u64, u64),
    cancel: &AtomicBool,
) -> io::Result<Option<u64>> {
    let mut x = vec![0; 65536];
    let mut y = vec![0; 65536];
    let mut pos = 0;
    while pos < left.min(right) {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let len = (left.min(right) - pos).min(x.len() as u64) as usize;
        a.read_exact(&mut x[..len])?;
        b.read_exact(&mut y[..len])?;
        if let Some(i) = x[..len].iter().zip(&y[..len]).position(|(a, b)| a != b) {
            return Ok(Some(pos + i as u64));
        }
        pos += len as u64;
    }
    Ok((left != right).then_some(pos))
}

#[cfg(test)]
mod tests {
    use super::{AtomicBool, Ordering, first_difference};
    #[test]
    fn compares_exact_bytes_across_chunks_without_guessing_on_truncation() {
        let a = vec![0; 65539];
        let mut b = a.clone();
        let stop = AtomicBool::new(false);
        let diff = |b: &[u8], n| first_difference(&*a, b, (65539, n), &stop);
        assert_eq!(diff(&b, 65539).unwrap(), None);
        b[65536] = 1;
        assert_eq!(diff(&b, 65539).unwrap(), Some(65536));
        assert_eq!(diff(&b[..5], 5).unwrap(), Some(5));
        assert!(diff(&b[..5], 9).is_err());
        stop.store(true, Ordering::Relaxed);
        assert!(diff(&b, 65539).is_err());
    }
}
