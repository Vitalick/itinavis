use super::*;

#[derive(Default)]
pub(super) enum Transfer {
    #[default]
    Idle,
    Copying,
    Copied(String),
    Failed(String),
}

impl Transfer {
    pub(super) fn message(&self) -> Option<String> {
        match self {
            Self::Idle => None,
            Self::Copying => Some(label("copying")),
            Self::Copied(path) => Some(format!("{} · {path}", label("copied"))),
            Self::Failed(error) => Some(format!("{} · {error}", label("copy_error"))),
        }
    }
}

impl Workspace {
    pub(super) fn destination(&self, cx: &App) -> Option<(PaneId, Location)> {
        if matches!(self.transfer, Transfer::Copying) {
            return None;
        }
        let source = self.files[&self.active].pane.read(cx);
        source.selected_file()?;
        let id = self.layout.neighbor(self.active)?;
        if self.preview.as_ref().is_some_and(|v| v.target == id) {
            return None;
        }
        let folder = self.files.get(&id)?.pane.read(cx).folder();
        if Arc::ptr_eq(&folder.source, &source.folder().source)
            && folder.path == source.folder().path
        {
            return None;
        }
        Some((id, folder.clone()))
    }

    pub(super) fn copy_file(&mut self, cx: &mut Context<Self>) {
        let Some((id, folder)) = self.destination(cx) else {
            return;
        };
        let Some(file) = self.files[&self.active].pane.read(cx).selected_file() else {
            return;
        };
        let target = folder.path.clone();
        let job = cx.background_spawn(async move { file.copy_into(&folder) });
        self.transfer = Transfer::Copying;
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = job.await;
            let _ = workspace.update(cx, |w, cx| {
                w.transfer = match result {
                    Ok(()) => {
                        if let Some(slot) = w.files.get(&id)
                            && slot.pane.read(cx).folder().path == target
                        {
                            slot.pane.update(cx, |p, cx| p.reload(cx));
                        }
                        Transfer::Copied(target.display().to_string())
                    }
                    Err(error) => Transfer::Failed(format!("{} · {error}", target.display())),
                };
                cx.notify();
            });
        })
        .detach();
    }
}
