//! Quick view follows the selection in its source pane unless it is being edited.
use super::*;

pub(crate) struct QuickView {
    pub(crate) source: PaneId,
    pub(crate) target: PaneId,
    pub(crate) projection: Option<tabs::PreviewLayout>,
    pub(crate) pane: Entity<PreviewPane>,
    pub(crate) editing: bool,
}

impl QuickView {
    pub(crate) fn covers(&self, group: PaneId) -> bool {
        self.projection
            .as_ref()
            .is_some_and(|p| !p.layout.panes().contains(&group))
    }
}

impl Workspace {
    pub(crate) fn dismiss_preview(&mut self) -> Option<PaneId> {
        let link = self.preview.take()?;
        self.divider = None;
        Some(link.source)
    }

    pub(crate) fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.show_preview(None, cx);
    }

    pub(crate) fn show_preview(&mut self, plugin: Option<ViewerPlugin>, cx: &mut Context<Self>) {
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Viewer) {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        if self.dismiss_preview() == Some(self.active) && plugin.is_none() {
            cx.notify();
            return;
        }
        self.attach_preview(plugin, false, cx);
    }

    pub(crate) fn attach_preview(
        &mut self,
        plugin: Option<ViewerPlugin>,
        editing: bool,
        cx: &mut Context<Self>,
    ) {
        let source = self.active;
        self.divider = None;
        let target = self.next_id;
        self.next_id += 1;
        let selected = self.files[&source].pane.read(cx).selected_file();
        let pane = cx.new(|cx| {
            let mut pane = PreviewPane::new(self.viewer.clone());
            pane.configure(self.settings.viewers.clone());
            let size = self.files[&source]
                .pane
                .read(cx)
                .current()
                .and_then(|e| e.size);
            if !editing {
                pane.open_selected(selected, plugin, size, cx);
            }
            pane
        });
        cx.subscribe(
            &pane,
            |_, _, _: &itinavis_viewer_ui::EditabilityChanged, cx| cx.notify(),
        )
        .detach();
        cx.subscribe(
            &pane,
            |w, sender, denied: &itinavis_viewer_ui::AccessDenied, cx| {
                if w.preview
                    .as_ref()
                    .is_some_and(|p| p.pane == sender && p.source == w.active)
                {
                    w.preview_denied(denied.0.clone(), cx);
                }
            },
        )
        .detach();
        self.preview = Some(QuickView {
            source,
            target,
            projection: None,
            pane,
            editing,
        });
        cx.notify();
    }

    pub(crate) fn refresh_preview_selection(
        &mut self,
        id: PaneId,
        pane: &Entity<FilePane>,
        cx: &mut Context<Self>,
    ) {
        if let Some(link) = &self.preview
            && link.source == id
            && !link.editing
        {
            if pane.read(cx).is_computer() {
                self.dismiss_preview();
                return;
            }
            let selected = pane.read(cx).selected_file();
            let size = pane.read(cx).current().and_then(|e| e.size);
            link.pane
                .update(cx, |p, cx| p.show_sized(selected, None, size, cx));
        }
    }
}
