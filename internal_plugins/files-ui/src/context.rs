use super::*;
use gpui_kit::component::menu::PopupMenu;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

impl FilePane {
    pub(super) fn focus_context(&mut self, i: usize, cx: &mut Context<Self>) {
        self.gestures = Default::default();
        if !self.marked.is_empty() && !self.marked.contains(&self.entries[i].path) {
            self.marked.clear();
            cx.emit(PaneEvent::Selection);
            cx.notify();
        }
        self.select(i, cx);
        cx.emit(PaneEvent::FocusList);
    }

    fn use_system_menu(&self) -> bool {
        self.options.system_context_menu
            && self.ready()
            && self.folder.source.local_staging()
            && !self.folder.source.is_remote()
            && !self.nested_map_selection()
    }

    fn menu_paths<'a>(&'a self, path: Option<&'a Path>) -> Vec<&'a Path> {
        match path {
            None => Vec::new(),
            Some(p) if self.marked.contains(p) => self
                .entries
                .iter()
                .filter(|e| self.marked.contains(&e.path))
                .map(|e| e.path.as_path())
                .collect(),
            Some(p) => vec![p],
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn copy_menu_files(&self, path: &Path, cx: &mut Context<Self>) {
        if !self.ready()
            || !self.folder.source.local_staging()
            || self.folder.source.is_remote()
            || !PaneCommand::Copy.available()
            || self.current().is_none_or(|entry| entry.path != path)
        {
            return;
        }
        // A long right click can target an unmarked row without changing marks.
        let paths = self
            .menu_paths(Some(path))
            .into_iter()
            .map(Path::to_owned)
            .collect();
        cx.emit(PaneEvent::CopyLocalFiles(ExternalPaths(paths)));
    }

    pub(super) fn system_menu(
        &mut self,
        path: Option<&Path>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = (path, win, cx);
            false
        }
        #[cfg(target_os = "macos")]
        {
            self.use_system_menu() && self.finder_menu(path, win, cx)
        }
        #[cfg(windows)]
        {
            if !self.use_system_menu() {
                return false;
            }
            let paths = self.menu_paths(path);
            let folder = self.folder.path.clone();
            let Some(show) = shell_menu::prepare(&folder, &paths, win) else {
                return false;
            };
            // TrackPopupMenu spins a native message loop. Release all GPUI window
            // and entity borrows before entering it.
            cx.spawn(async move |owner, cx| {
                if show.await {
                    let _ = owner.update(cx, |p, cx| {
                        if p.folder.path == folder
                            && p.ready()
                            && p.folder.source.local_staging()
                            && !p.folder.source.is_remote()
                        {
                            p.reload(cx);
                        }
                    });
                }
            })
            .detach();
            true
        }
    }

    pub(super) fn folder_context(&self, body: impl IntoElement, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let folder = self.folder.path.clone();
        let layer = div()
            .id("files-background")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .child(body)
            .context_menu(move |menu, win, cx| {
                let Some(owner) = owner.upgrade() else {
                    return menu;
                };
                owner.update(cx, |p, cx| {
                    if !p.ready() || p.folder.path != folder {
                        return menu;
                    }
                    p.gestures = Default::default();
                    cx.emit(PaneEvent::FocusList);
                    if p.system_menu(None, win, cx) {
                        return menu;
                    }
                    #[cfg(target_os = "linux")]
                    let menu = p.desktop_actions(menu, None, cx);
                    p.folder_context_items(menu, cx)
                })
            });
        let layer = div().flex_1().min_h_0().min_w_0().child(layer);
        #[cfg(windows)]
        let layer = {
            let id = cx.entity_id();
            layer.on_drag_move(move |event: &DragMoveEvent<FileDrag>, win, cx| {
                if event.event.pressed_button == Some(MouseButton::Left)
                    && let Some(drag) = event.dragged_item().downcast_ref::<FileDrag>()
                    && drag
                        .files()
                        .is_some_and(|files| files.pane.entity_id() == id)
                {
                    drag.offer_to_shell(win, cx);
                }
            })
        };
        layer
    }

    fn folder_context_items(&self, mut menu: PopupMenu, cx: &Context<Self>) -> PopupMenu {
        let dir = self.folder.clone();
        let owner = cx.weak_entity();
        let local = !dir.source.is_remote() && dir.source.local_staging();
        for (caption, key, enabled) in [
            (
                "files.mkdir",
                "F7",
                self.writable() && PaneCommand::Create.available(),
            ),
            (
                "files.paste",
                "Ctrl+V",
                self.writable() && itinavis_plugins::enabled(itinavis_plugins::Plugin::Transfers),
            ),
            (
                "terminal.directory.here",
                "",
                local && itinavis_plugins::enabled(itinavis_plugins::Plugin::LocalTerminal),
            ),
            ("common.refresh", "Ctrl+R", true),
        ] {
            if !enabled {
                continue;
            }
            let owner = owner.clone();
            let dir = dir.clone();
            menu = menu.item(
                menu_item(label(caption), key, None).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |p, cx| {
                        if !p.ready()
                            || p.folder.path != dir.path
                            || !Arc::ptr_eq(&p.folder.source, &dir.source)
                        {
                            return;
                        }
                        match caption {
                            "files.mkdir" if p.writable() => {
                                // Creating in the background is independent of the '..' row.
                                if p.on_parent() {
                                    p.selected = None;
                                }
                                cx.emit(PaneEvent::Command(PaneCommand::Create));
                            }
                            "files.paste" if p.writable() => cx.emit(PaneEvent::PasteFiles),
                            "terminal.directory.here" => {
                                cx.emit(PaneEvent::LocalTerminal(dir.path.clone()))
                            }
                            "common.refresh" => p.reload(cx),
                            _ => (),
                        }
                    });
                }),
            );
        }
        menu
    }
}
