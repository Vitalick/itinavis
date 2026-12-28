use super::*;
use gpui_kit::component::menu::PopupMenu;

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;

#[cfg(windows)]
pub(crate) mod windows;

pub(super) trait FileContextMenu: Sized + 'static {
    const DEFAULT_SYSTEM_MENU: bool = false;
    const COPY_LOCAL_FILES: bool = false;

    fn preload_menu() {}
    fn app_bundle(&self, _entry: &Entry) -> bool {
        false
    }

    fn show_system_menu(
        &self,
        _path: Option<&Path>,
        _win: &mut Window,
        _cx: &mut Context<Self>,
    ) -> bool {
        false
    }

    fn desktop_actions(
        &self,
        menu: PopupMenu,
        _path: Option<&Path>,
        _cx: &Context<Self>,
    ) -> PopupMenu {
        menu
    }

    fn extra_file_actions(
        &self,
        menu: PopupMenu,
        _path: &Arc<Path>,
        _marks: &Arc<HashSet<PathBuf>>,
        _cx: &Context<Self>,
    ) -> PopupMenu {
        menu
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
impl FileContextMenu for FilePane {}

impl FilePane {
    pub(super) fn row_context(
        &self,
        element: impl ContextMenuExt + IntoElement + 'static,
        row: Row,
        path: Arc<Path>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let owner = cx.weak_entity();
        let pressed = path.clone();
        element
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |pane, e: &MouseDownEvent, win, cx| {
                    if !pane.ready() || pane.row_path(row) != Some(&pressed) {
                        cx.stop_propagation();
                        return;
                    }
                    if pane.options.right_button_marks {
                        cx.stop_propagation();
                        pane.start_right(row, e.position, win, cx);
                    } else {
                        pane.focus_context(row, &pressed, cx);
                        if pane.system_menu(Some(&pressed), win, cx) {
                            cx.stop_propagation();
                        }
                    }
                }),
            )
            .context_menu(move |menu, _, cx| {
                let Some(owner) = owner.upgrade() else {
                    return menu;
                };
                owner.update(cx, |pane, cx| pane.render_file_menu(menu, row, &path, cx))
            })
            .into_any_element()
    }

    fn focus_context(&mut self, row: Row, path: &Path, cx: &mut Context<Self>) {
        self.gestures = Default::default();
        if !self.marked.is_empty() && !self.marked.contains(path) {
            self.marked.clear();
            self.marked_size = Default::default();
            cx.emit(PaneEvent::Selection);
            cx.notify();
        }
        self.choose(row, cx);
        cx.emit(PaneEvent::FocusList);
    }

    pub(super) fn use_system_menu(&self) -> bool {
        self.options.system_context_menu
            && self.ready()
            && self.folder.source.local_staging()
            && !self.folder.source.is_remote()
            && !self.nested_map_selection()
    }

    fn menu_paths<'a>(&'a self, path: Option<&'a Path>) -> Vec<&'a Path> {
        match path {
            None => Vec::new(),
            Some(p) if p == self.folder.path => vec![p],
            Some(p) if self.marked.contains(p) => self
                .entries
                .iter()
                .filter(|e| self.marked.contains(&e.path))
                .map(|e| e.path.as_path())
                .collect(),
            Some(p) => vec![p],
        }
    }

    fn copy_menu_files(&self, path: &Path, cx: &mut Context<Self>) {
        if !self.ready()
            || !self.folder.source.local_staging()
            || self.folder.source.is_remote()
            || !PaneCommand::Copy.available()
            || self.cursor_path() != Some(path)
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
        &self,
        path: Option<&Path>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.use_system_menu() && self.show_system_menu(path, win, cx)
    }

    fn render_file_menu(
        &mut self,
        mut menu: PopupMenu,
        row: Row,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        if !self.ready() || self.row_path(row) != Some(path) {
            return menu;
        }
        cx.emit(PaneEvent::Activate);
        self.choose(row, cx);
        let is_folder = row == Row::Parent || self.on_folder();
        let path = Arc::<Path>::from(path);
        let marks = Arc::new(self.marked.clone());
        menu = self.desktop_actions(menu, Some(&path), cx);
        // The context menu requests the system association even for archives.
        if self
            .current()
            .is_some_and(|e| e.kind == Kind::File || self.app_bundle(e))
        {
            let target = path.clone();
            let owner = cx.weak_entity();
            menu = menu.item(
                crate::shortcut::file_menu_item("common.open", "Ctrl+Enter").on_click(
                    move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            if p.current().is_some_and(|e| e.path == *target) {
                                p.open_external(cx);
                            }
                        });
                    },
                ),
            );
        }
        for (key, shortcut, action) in [
            ("files.rename", "F2", None),
            ("common.preview", "F3", Some(PaneCommand::View)),
            ("common.edit", "F4", Some(PaneCommand::Edit)),
            ("transfer.actions.copy_to", "", Some(PaneCommand::Copy)),
            ("transfer.actions.move_to", "", Some(PaneCommand::Move)),
            ("files.mkdir", "F7", Some(PaneCommand::Create)),
            ("common.delete", "F8", Some(PaneCommand::Delete)),
        ] {
            if action.is_some_and(|command| !command.available()) {
                continue;
            }
            let path = path.clone();
            let marks = marks.clone();
            let owner = cx.weak_entity();
            menu = menu.item(
                crate::shortcut::file_menu_item(key, shortcut)
                    .disabled(!self.command_enabled(action, &path))
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            if p.cursor_path() == Some(&path)
                                && p.marked == *marks
                                && p.command_enabled(action, &path)
                            {
                                if row == Row::Parent && action == Some(PaneCommand::Create) {
                                    // Creating a child does not select the whole folder.
                                    p.selected = None;
                                } else if row == Row::Parent && !p.current_folder_marked() {
                                    p.mark_current_folder(cx);
                                } else if row != Row::Parent && p.current_folder_marked() {
                                    p.clear_folder_mark();
                                    cx.emit(PaneEvent::Selection);
                                    cx.notify();
                                }
                                cx.emit(action.map_or(PaneEvent::Rename, PaneEvent::Command));
                            }
                        });
                    }),
            );
        }
        if Self::COPY_LOCAL_FILES
            && self.folder.source.local_staging()
            && !self.folder.source.is_remote()
        {
            let owner = cx.weak_entity();
            let target = path.clone();
            let selection = marks.clone();
            if PaneCommand::Copy.available() {
                menu = menu.item(
                    crate::shortcut::file_menu_item("common.copy", "Ctrl+C").on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |p, cx| {
                                if p.marked == *selection {
                                    p.copy_menu_files(&target, cx);
                                }
                            });
                        },
                    ),
                );
            }
            let target = path.clone();
            menu = menu.item(
                crate::shortcut::file_menu_item("properties.copy_path", "").on_click(
                    move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            target.to_string_lossy().into_owned(),
                        ))
                    },
                ),
            );
        }
        menu = self.extra_file_actions(menu, &path, &marks, cx);
        if row != Row::Parent
            && self.activities.in_tabs()
            && itinavis_plugins::enabled(itinavis_plugins::Plugin::Files)
        {
            let owner = cx.weak_entity();
            let target = path.clone();
            menu = menu.item(
                crate::shortcut::file_menu_item("batch.title", "Ctrl+M")
                    .disabled(!self.can_batch_rename())
                    .on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            if p.current().is_some_and(|e| e.path == *target) && p.marked == *marks
                            {
                                p.batch_rename(win, cx);
                            }
                        });
                    }),
            );
        }
        if is_folder && ActivityKind::Space.enabled() {
            let owner = cx.weak_entity();
            let target = path.clone();
            let caption = if self.activities.in_tabs() {
                "usage.analysis.open_tab"
            } else {
                "usage.map.title"
            };
            menu = menu.item(crate::shortcut::file_menu_item(caption, "").on_click(
                move |_, win, cx| {
                    let _ = owner.update(cx, |p, cx| {
                        if p.cursor_path() == Some(&target) {
                            p.open_analysis(row != Row::Parent, win, cx);
                        }
                    });
                },
            ));
        }
        if !self.folder.source.is_remote()
            && is_folder
            && itinavis_plugins::enabled(itinavis_plugins::Plugin::LocalTerminal)
        {
            let owner = cx.weak_entity();
            menu = menu.item(
                crate::shortcut::file_menu_item("terminal.directory.here", "").on_click(
                    move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            if !p.folder.source.is_remote()
                                && p.cursor_path() == Some(&path)
                                && (p.on_parent() || p.on_folder())
                            {
                                cx.emit(PaneEvent::LocalTerminal(path.to_path_buf()));
                            }
                        });
                    },
                ),
            );
        }
        let owner = cx.weak_entity();
        menu.separator().item(
            crate::shortcut::file_menu_item("common.refresh", "Ctrl+R").on_click(
                move |_, _, cx| {
                    let _ = owner.update(cx, FilePane::reload);
                },
            ),
        )
    }

    pub(super) fn command_enabled(&self, action: Option<PaneCommand>, path: &Path) -> bool {
        if action.is_some_and(|command| !command.available()) {
            return false;
        }
        if self.on_parent() && path == self.folder.path {
            return match action {
                Some(PaneCommand::Copy) => true,
                None | Some(PaneCommand::Move | PaneCommand::Delete | PaneCommand::Create) => {
                    self.writable()
                }
                _ => false,
            };
        }
        match action {
            None => {
                self.writable()
                    && self.has_single_selection()
                    && (self.marked.is_empty() || self.marked.contains(path))
            }
            Some(PaneCommand::View | PaneCommand::Quick) => {
                self.selected_file_path().is_some() || self.on_folder()
            }
            Some(PaneCommand::Edit) => self.selected_file_path().is_some(),
            Some(PaneCommand::Create) => self.can_create(),
            Some(PaneCommand::Copy) => self.has_selection(),
            Some(PaneCommand::Move | PaneCommand::Delete) => self.can_move(),
        }
    }

    // Route ShowContextMenu through the trigger without giving it mouse focus.
    // The current row is the list's active descendant and must not focus itself.
    pub(super) fn cursor_menu_target(&self) -> Div {
        div().absolute().track_focus(&self.cursor_menu)
    }

    pub(super) fn folder_context(&self, body: impl IntoElement, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let folder = self.folder.path.clone();
        let layer = div()
            .id("files-background")
            .when(self.cursor_path().is_none(), |d| {
                d.child(self.cursor_menu_target())
            })
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .relative()
            .child(body)
            .child(self.selection_overlay(cx))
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
                    let menu = p.desktop_actions(menu, None, cx);
                    p.folder_context_items(menu, cx)
                })
            });
        div().flex_1().min_h_0().min_w_0().child(layer)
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
            menu = menu.item(crate::shortcut::file_menu_item(caption, key).on_click(
                move |_, _, cx| {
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
                },
            ));
        }
        menu
    }
}
