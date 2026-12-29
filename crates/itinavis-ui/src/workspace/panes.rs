use super::*;

impl Workspace {
    pub(crate) fn setup_file_content(&self, pane: &mut FilePane) {
        pane.set_icon_rules(&self.settings.icon_rules);
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Viewer) {
            return;
        }
        let viewer = self.viewer.clone();
        let rules = self.settings.viewers.clone();
        pane.set_gallery_factory(move || {
            let mut view = PreviewPane::new(viewer.clone());
            view.configure(rules.clone());
            view
        });
    }

    pub(crate) fn add_files(
        &mut self,
        id: PaneId,
        folder: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = self.settings.pane_options(self.group(id));
        // A restored server tab replaces its disconnected placeholder in
        // place. Keep the tab's explicit design across that replacement.
        let design = self
            .files
            .get(&id)
            .and_then(|slot| slot.pane.read(cx).design_override());
        let pane = cx.new(|cx| FilePane::new(folder, options, cx));
        let mode = self
            .files
            .get(&self.active)
            .map_or(self.settings.startup.navigation, |slot| {
                slot.pane.read(cx).navigation()
            });
        pane.update(cx, |p, cx| {
            self.setup_file_content(p);
            p.set_activities(self.activities.clone());
            p.set_active(self.active == id, cx);
            p.set_design(design, cx);
            p.set_columns(self.settings.columns_for(self.group(id)), cx);
            p.set_navigation(options.navigation.unwrap_or(mode), cx);
        });
        self.attach_pane(id, pane, window, cx);
    }

    pub(crate) fn attach_pane(
        &mut self,
        id: PaneId,
        pane: Entity<FilePane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = FileSlot::new(id, pane, window, cx);
        self.files.insert(id, slot);
    }

    pub(crate) fn activate(&mut self, id: PaneId, cx: &mut Context<Self>) {
        let group = self.group(id);
        self.clear_tab_marks_except(Some(group), cx);
        if self.groups[&group].active != id {
            self.dismiss_preview();
            self.groups.get_mut(&group).unwrap().active = id;
        }
        if self.active != id {
            self.recent
                .retain(|&t| t != id && self.files.contains_key(&t));
            self.recent.push(id);
            if let Some(old) = self.files.get(&self.active) {
                old.pane.update(cx, |p, cx| p.set_active(false, cx));
            }
            self.active = id;
            self.update_pane(cx, |p, cx| p.set_active(true, cx));
            cx.notify();
        }
    }

    pub(crate) fn split_leaf(&mut self, id: PaneId, axis: SplitAxis) -> PaneId {
        let new_id = self.next_id;
        self.next_id += 1;
        self.divider = None;
        self.layout.split(self.group(id), new_id, axis);
        self.groups.insert(new_id, tabs::Group::new(new_id));
        new_id
    }

    pub(crate) fn split(&mut self, axis: SplitAxis, window: &mut Window, cx: &mut Context<Self>) {
        if self.files[&self.active].terminal_tab {
            self.open_channel(self.active, true, Some(axis), window, cx);
            return;
        }
        self.dismiss_preview();
        self.solo = false;
        let source = self.active_pane(cx);
        let folder = source.folder().clone();
        let view = tabs::FileTabView::capture(source);
        let id = self.split_leaf(self.active, axis);
        self.add_files(id, folder, window, cx);
        self.copy_session(self.active, id, cx);
        self.files[&id].pane.update(cx, |p, cx| view.apply(p, cx));
        self.activate(id, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn active_pane<'a>(&self, cx: &'a App) -> &'a FilePane {
        self.files[&self.active].pane.read(cx)
    }

    pub(crate) fn update_pane(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut FilePane, &mut Context<FilePane>),
    ) {
        self.files[&self.active].pane.update(cx, f);
    }

    pub(crate) fn shell(&self) -> Option<Entity<Shell>> {
        let slot = self.files.get(&self.active)?;
        if slot.attempt.is_some() {
            return None;
        }
        slot.shell.clone()
    }

    pub(crate) fn describe(&self, folder: &Location, cx: &App) -> String {
        if let Some(name) = itinavis_files_ui::archive::name(folder) {
            return format!("{name} · {}", folder.display_path());
        }
        if folder.source.virtual_directories() {
            return folder.source.display_path(&folder.path);
        }
        if !folder.source.is_remote() {
            return folder.path.display().to_string();
        }
        let host = self
            .files
            .values()
            .find(|f| Arc::ptr_eq(&f.pane.read(cx).folder().source, &folder.source))
            .and_then(|f| f.session.as_ref())
            .map(|s| s.title.as_str())
            .unwrap_or("SFTP");
        format!(
            "{}{} · {}",
            if folder.source.is_elevated() {
                "SUDO · "
            } else {
                ""
            },
            host,
            folder.path.to_string_lossy().replace('\\', "/")
        )
    }

    pub(crate) fn interrupt_listing(&self, cx: &mut Context<Self>) -> bool {
        let Some(slot) = self.files.get(&self.active) else {
            return false;
        };
        if self.expanded
            || slot.terminal_tab
            || slot.attempt.is_some()
            || slot.resume.is_some()
            || !slot.pane.read(cx).can_interrupt_navigation()
        {
            return false;
        }
        slot.pane.update(cx, FilePane::interrupt_navigation);
        true
    }
}
