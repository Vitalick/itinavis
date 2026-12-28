//! A file tab keeps its pane and reconnects its events when it moves between windows.
use super::*;

pub(crate) struct FileSlot {
    pub(crate) attempt: Option<Entity<remote::Attempt>>,
    pub(crate) resume: Option<tabs::Resume>,
    pub(crate) resume_view: Option<Box<tabs::ResumeView>>,
    // Transient startup and credential work before a shell or connection attempt exists.
    pub(crate) resume_state: std::cell::Cell<Option<tabs::TabState>>,
    pub(crate) pane: Entity<FilePane>,
    events: Subscription,
    pub(crate) temporary_options: menus::TabOptions,
    pub(crate) shell: Option<Entity<Shell>>,
    pub(crate) session: Option<Arc<remote::Live>>,
    pub(crate) terminal_tab: bool,
    pub(crate) command: Option<commands::CommandLine>,
    pub(crate) bookmarks: bookmarks::Scope,
    pub(crate) title: Option<String>,
    pub(crate) connection_number: usize,
    pub(crate) pinned: bool,
}

impl FileSlot {
    pub(crate) fn new(
        id: PaneId,
        pane: Entity<FilePane>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let remote = pane.read(cx).folder().host_entry().source.is_remote();
        let events = Self::subscribe_pane(id, &pane, window, cx);
        let command = (!remote && !pane.read(cx).is_activity())
            .then(|| commands::CommandLine::new(id, &pane, window, cx));
        Self {
            resume: None,
            resume_view: None,
            resume_state: Default::default(),
            attempt: None,
            pane,
            events,
            temporary_options: Default::default(),
            title: None,
            connection_number: 1,
            pinned: false,
            shell: None,
            session: None,
            terminal_tab: false,
            command,
            bookmarks: bookmarks::Scope::new(remote, cx),
        }
    }

    pub(crate) fn rebind(&mut self, id: PaneId, win: &mut Window, cx: &mut Context<Workspace>) {
        // An in-flight launch remains bound to its original window.
        self.resume_state.set(None);
        self.events = Self::subscribe_pane(id, &self.pane, win, cx);
        self.command = self
            .command
            .take()
            .map(|command| command.rebind(id, &self.pane, win, cx));
        if let Some(shell) = &self.shell {
            let owner = cx.weak_entity();
            shell.update(cx, |s, cx| s.rebind(owner, win, cx));
        }
    }

    fn subscribe_pane(
        id: PaneId,
        pane: &Entity<FilePane>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Subscription {
        if pane.read(cx).folder().host_entry().source.is_remote() {
            let owner = cx.weak_entity();
            pane.update(cx, |p, _| {
                p.set_header_tools(move |pane, show_labels, cx| {
                    owner
                        .upgrade()?
                        .read(cx)
                        .session_tools(id, pane, show_labels, &owner, cx)
                });
            });
        }
        cx.subscribe_in(
            pane,
            window,
            move |workspace, pane, event, win, cx| match event {
                PaneEvent::AccessDenied(path) => {
                    if workspace.active == id {
                        workspace.offer_admin(administrator::Target::Folder(path.clone()), win, cx);
                    }
                }
                PaneEvent::Renamed(folder, path) => {
                    workspace.refresh_panes(folder, path.as_deref().map(|p| (pane, p)), cx);
                    for other in Workspace::other_workspaces(cx) {
                        other.update(cx, |w, cx| w.refresh_panes(folder, None, cx));
                    }
                }
                PaneEvent::OpenActivity(host) => {
                    workspace.dismiss_preview();
                    let group = workspace.group(id);
                    let tabs = &mut workspace.groups.get_mut(&group).unwrap().tabs;
                    let index = tabs.iter().position(|&t| t == id).unwrap();
                    let next = workspace.next_id;
                    workspace.next_id += 1;
                    tabs.insert(index + 1, next);
                    workspace.attach_pane(next, host.clone(), win, cx);
                    workspace.select_tab(next, win, cx);
                }
                PaneEvent::CloseActivity => workspace.close_tab(id, win, cx),
                PaneEvent::ExpandActivity => workspace.select_tab(id, win, cx),
                PaneEvent::DropFiles(drop) => workspace.drop_on_folder(id, drop, win, cx),
                PaneEvent::DragLocalFiles(files) => workspace.drag_files_out(files, win, cx),
                PaneEvent::Reveal => {
                    if !win.is_window_active() {
                        win.activate_window();
                    }
                    workspace.select_tab(id, win, cx);
                }
                PaneEvent::Activate | PaneEvent::FocusList => {
                    workspace.activate(id, cx);
                    if matches!(event, PaneEvent::FocusList) {
                        win.focus(&workspace.focus, cx);
                    }
                    cx.notify();
                }
                PaneEvent::OpenPath => {
                    workspace.activate(id, cx);
                    pane.update(cx, |p, cx| p.edit_path(win, cx));
                }
                PaneEvent::OpenServer(address) => {
                    workspace.activate(id, cx);
                    workspace.open_server_address(address, win, cx);
                }
                PaneEvent::LocalTerminal(path) => {
                    workspace.activate(id, cx);
                    workspace.choose_local_terminal(id, Some(true), Some(path.clone()), win, cx);
                }
                PaneEvent::Bookmarks => {
                    workspace.activate(id, cx);
                    workspace.bookmark_menu(win, cx);
                }
                PaneEvent::CopyLocalFiles(paths) => {
                    workspace.activate(id, cx);
                    win.focus(&workspace.focus, cx);
                    workspace.copy_local_paths(paths, cx);
                }
                PaneEvent::CopyToClipboard | PaneEvent::PasteFiles => {
                    workspace.activate(id, cx);
                    win.focus(&workspace.focus, cx);
                    if matches!(event, PaneEvent::CopyToClipboard) {
                        workspace.copy_files_to_clipboard(win, cx);
                    } else {
                        workspace.paste_files(win, cx);
                    }
                }
                PaneEvent::Rename => {
                    workspace.activate(id, cx);
                    workspace.perform(menus::Item::Rename, win, cx);
                }
                PaneEvent::Command(command) => {
                    workspace.activate(id, cx);
                    workspace.perform(menus::Item::from(*command), win, cx);
                }
                PaneEvent::ColumnsChanged => {
                    let group = workspace.group(id);
                    let old = workspace.settings.columns_for(group);
                    let mut saved = pane.read(cx).columns().clone();
                    // Headers and named layouts belong to the pane. Sort order and
                    // listing mode live in the tab and are included in its snapshot.
                    for (dst, base) in [
                        (&mut saved.local, &old.local),
                        (&mut saved.remote, &old.remote),
                    ] {
                        dst.sort.clone_from(&base.sort);
                        dst.brief = base.brief;
                        dst.layout = base.layout;
                    }
                    if saved != old {
                        workspace.settings.pane_columns.insert(group, saved);
                        workspace.save_settings(cx);
                        for &tab in &workspace.groups[&group].tabs {
                            if tab != id {
                                workspace.refresh_tab_columns(tab, cx);
                            }
                        }
                    }
                    cx.notify();
                }
                PaneEvent::Selection => {
                    if workspace.active == id && workspace.resume_admin_open(win, cx) {
                        return;
                    }
                    cx.notify();
                    workspace.follow_folder(id, cx);
                    workspace.refresh_preview_selection(id, pane, cx);
                }
                PaneEvent::Launch { file, external } => {
                    workspace.activate(id, cx);
                    workspace.launch_file(file.clone(), *external, win, cx);
                }
                PaneEvent::OpenTrash => workspace.open_trash(cx),
                PaneEvent::OpenLocalTab(root) => {
                    workspace.create_tab(id, Some(workspace.local.at(root.clone())), win, cx);
                }
                PaneEvent::Properties => {
                    workspace.activate(id, cx);
                    workspace.perform(menus::Item::Properties, win, cx);
                }
                PaneEvent::OpenFile => {
                    workspace.activate(id, cx);
                    if workspace
                        .preview
                        .as_ref()
                        .is_none_or(|link| link.source != id)
                    {
                        workspace.toggle_preview(cx);
                    }
                }
            },
        )
    }
}
