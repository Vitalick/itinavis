use super::*;
use gpui_kit::component::{
    breadcrumb::{Breadcrumb, BreadcrumbItem},
    menu::DropdownMenu,
    tooltip::Tooltip,
};

pub(super) fn drive_icon(kind: DriveKind) -> assets::IconName {
    match kind {
        DriveKind::Local => assets::IconName::HardDrive,
        DriveKind::Removable => assets::IconName::Usb,
        DriveKind::Network => assets::IconName::Network,
        DriveKind::Optical => assets::IconName::Disc,
    }
}

fn details(drive: &Drive) -> String {
    let mut parts = Vec::new();
    if !drive.label.is_empty() {
        parts.push(drive.label.clone());
    }
    if let Some(space) = drive.space {
        parts.push(format!(
            "{} {} / {}",
            label("drive_free"),
            format_size(space.available, false),
            format_size(space.total, false)
        ));
    }
    parts.join(" · ")
}

impl FilePane {
    pub(super) fn drive_title(&self, drive: &Drive) -> String {
        if let Some(server) = self.drives.server.as_ref() {
            return format!("{server} · {}", self.path_label(&drive.root));
        }
        let mut parts = vec![self.path_label(&drive.root).to_string()];
        match drive.kind {
            DriveKind::Removable => parts.push(label("drive_removable")),
            DriveKind::Network => parts.push(label("drive_network")),
            DriveKind::Optical => parts.push(label("drive_optical")),
            DriveKind::Local => {}
        }
        let info = details(drive);
        if !info.is_empty() {
            parts.push(info);
        }
        parts.join(" · ")
    }

    pub(super) fn short_root(&self, root: &Path) -> SharedString {
        if let Some(name) = root.file_name() {
            return name.to_string_lossy().into_owned().into();
        }
        let name = self.path_label(root);
        if name.ends_with(":\\") {
            return name.trim_end_matches('\\').to_owned().into();
        }
        name
    }

    pub(crate) fn drive_header(&self, options: PaneOptions, cx: &Context<Self>) -> Div {
        let current = self.drives.current(&self.folder.path);
        let root = current.map_or_else(|| self.drives.root(&self.folder.path), |d| &d.root);
        let title = current.map_or_else(
            || self.path_label(root).to_string(),
            |d| self.drive_title(d),
        );
        let info = self
            .drives
            .server
            .clone()
            .unwrap_or_else(|| current.map(details).unwrap_or_default());
        div()
            .relative()
            .flex_shrink_0()
            .min_w_0()
            .when(options.drive_selector || options.drive_bar, |d| {
                d.child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .pt_1()
                        .px_2()
                        .gap_2()
                        .h_8()
                        .when(options.drive_selector, |row| {
                            row.child(
                                Button::new("drive-selector")
                                    .small()
                                    .compact()
                                    .icon(assets::IconName::ChevronDown)
                                    .child(div().max_w_24().truncate().child(self.short_root(root)))
                                    .toggled(self.drives.popup.is_some())
                                    .accessibility_label(format!(
                                        "{} · {title}",
                                        label("drive_choose")
                                    ))
                                    .tooltip(format!("{} · {title}", label("drive_choose")))
                                    .on_click(
                                        cx.listener(|pane, _, win, cx| pane.drive_menu(win, cx)),
                                    ),
                            )
                        })
                        .when(options.drive_bar, |row| {
                            row.child(
                                div()
                                    .id("drive-bar")
                                    .test_support()
                                    .role(Role::Toolbar)
                                    .aria_label(label("drive_choose"))
                                    .flex()
                                    .min_w_0()
                                    .gap_1()
                                    .items_center()
                                    .overflow_hidden()
                                    .when(!info.is_empty(), |d| d.max_w(relative(0.5)))
                                    .children(
                                        self.drives
                                            .items
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, drive)| current == Some(*drive))
                                            .chain(
                                                self.drives
                                                    .items
                                                    .iter()
                                                    .enumerate()
                                                    .filter(|(_, drive)| current != Some(*drive)),
                                            )
                                            .map(|(i, drive)| {
                                                let path = drive.root.clone();
                                                let title = self.drive_title(drive);
                                                Button::new(("drive", i))
                                                    .small()
                                                    .compact()
                                                    .when(current == Some(drive), |b| b.primary())
                                                    .child(self.drive_image(drive, cx))
                                                    .child(
                                                        div()
                                                            .max_w_20()
                                                            .truncate()
                                                            .child(self.drive_caption(drive, cx)),
                                                    )
                                                    .toggled(current == Some(drive))
                                                    .accessibility_label(title.clone())
                                                    .tooltip(title)
                                                    .on_click(cx.listener(move |pane, _, _, cx| {
                                                        pane.switch_drive(&path, cx)
                                                    }))
                                            }),
                                    ),
                            )
                        })
                        .when(
                            options.drive_bar
                                && !options.drive_selector
                                && self.drives.items.len() > 1,
                            |row| {
                                row.child(
                                    Button::new("drive-overflow")
                                        .small()
                                        .compact()
                                        .icon(assets::IconName::ChevronDown)
                                        .accessibility_label(label("drive_choose"))
                                        .tooltip(label("drive_choose"))
                                        .on_click(
                                            cx.listener(|pane, _, win, cx| {
                                                pane.drive_menu(win, cx)
                                            }),
                                        ),
                                )
                            },
                        )
                        .when(!info.is_empty(), |row| {
                            row.child(
                                div()
                                    .id("drive-space")
                                    .test_support()
                                    .flex_1()
                                    .min_w_0()
                                    .text_right()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(info)
                                    .tooltip(move |win, cx| {
                                        Tooltip::new(title.clone()).build(win, cx)
                                    }),
                            )
                        }),
                )
            })
            // Keep the popup anchor for keyboard access even when both controls are hidden.
            .when_some(self.drives.popup.as_ref(), |d, popup| {
                d.child(deferred(
                    anchored()
                        .anchor(Anchor::TopLeft)
                        .snap_to_window_with_margin(px(8.))
                        .child(
                            div()
                                .size_full()
                                .occlude()
                                .top_1()
                                .child(popup.menu.clone()),
                        ),
                ))
            })
    }

    pub(crate) fn navigation_header(&self, cx: &Context<Self>) -> Div {
        div()
            .h_10()
            .flex_shrink_0()
            .min_w_0()
            .child(container_query(cx.processor(
                |pane, size: Size<Pixels>, win, cx| {
                    pane.folder_actions(size.width / win.rem_size(), cx)
                },
            )))
    }

    fn folder_actions(&self, width: f32, cx: &Context<Self>) -> Div {
        if let Some(editor) = self.address_bar(cx) {
            return editor;
        }
        let compact = width < 26.;
        let narrow = width < 16.;
        let path = if self.is_computer() {
            label("all_drives").into()
        } else {
            self.path_label(&self.folder.path)
        };
        let owner = cx.weak_entity();
        let hidden = move |action| match action {
            Action::Back | Action::Forward | Action::Edit | Action::Bookmarks => compact,
            Action::Filter | Action::Map | Action::Refresh => narrow,
        };
        let buttons = |actions: &'static [Action]| {
            actions
                .iter()
                .copied()
                .filter(|&a| !hidden(a))
                .map(|a| a.button(self, cx))
        };
        div()
            .flex()
            .items_center()
            .px_2()
            .gap_1()
            .size_full()
            .children(buttons(&[Action::Back, Action::Forward]))
            .when(!self.folder.source.is_remote(), |d| {
                d.child(
                    Button::new("this-computer")
                        .small()
                        .ghost()
                        .icon(assets::IconName::Monitor)
                        .accessibility_label(label("all_drives"))
                        .tooltip(label("all_drives"))
                        .toggled(self.is_computer())
                        .on_click(cx.listener(|pane, _, _, cx| {
                            cx.emit(PaneEvent::Activate);
                            pane.show_computer(cx);
                        })),
                )
            })
            .child(
                Button::new("root")
                    .ghost()
                    .small()
                    .label(if self.folder.source.is_remote() || !cfg!(windows) {
                        "/"
                    } else {
                        "\\"
                    })
                    .tooltip(label("root"))
                    .accessibility_label(label("root"))
                    .disabled(
                        !self.is_computer()
                            && self.drives.root(&self.folder.path) == self.folder.path,
                    )
                    .on_click(cx.listener(|p, _, _, cx| {
                        cx.emit(PaneEvent::Activate);
                        p.root(cx);
                    })),
            )
            .child(
                Button::new("parent")
                    .ghost()
                    .small()
                    .label("..")
                    .tooltip(format!("{}  Backspace", label("up")))
                    .accessibility_label(label("up"))
                    .disabled(!self.is_computer() && !self.can_parent())
                    .on_click(cx.listener(|p, _, _, cx| {
                        cx.emit(PaneEvent::Activate);
                        p.parent(cx);
                    })),
            )
            .child(
                div()
                    .id("current-path")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_7()
                    .overflow_hidden()
                    .cursor_text()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::OpenPath)))
                    .tooltip(move |win, cx| Tooltip::new(path.clone()).build(win, cx))
                    .child(container_query(cx.processor(
                        |pane, size: Size<Pixels>, win, cx| {
                            pane.breadcrumbs(size.width / win.rem_size(), cx)
                        },
                    ))),
            )
            .children(buttons(&[
                Action::Edit,
                Action::Bookmarks,
                Action::Filter,
                Action::Map,
                Action::Refresh,
            ]))
            .child(
                Button::new("pane-history")
                    .small()
                    .ghost()
                    .icon(if compact {
                        assets::IconName::Ellipsis
                    } else {
                        assets::IconName::FolderClock
                    })
                    .tooltip(label(if compact {
                        "drive_actions"
                    } else {
                        "drive_history"
                    }))
                    .accessibility_label(label(if compact {
                        "drive_actions"
                    } else {
                        "drive_history"
                    }))
                    .dropdown_menu(move |mut menu, _, cx| {
                        let Some(entity) = owner.upgrade() else {
                            return menu;
                        };
                        let pane = entity.read(cx);
                        if compact {
                            for action in [
                                Action::Back,
                                Action::Forward,
                                Action::Edit,
                                Action::Bookmarks,
                                Action::Filter,
                                Action::Map,
                                Action::Refresh,
                            ]
                            .into_iter()
                            .filter(|&a| hidden(a))
                            {
                                let owner = owner.clone();
                                let (_, key, icon) = action.info();
                                menu = menu.item(
                                    PopupMenuItem::new(label(key))
                                        .icon(icon)
                                        .disabled(action.disabled(pane))
                                        .on_click(move |_, win, cx| {
                                            let _ =
                                                owner.update(cx, |p, cx| action.run(p, win, cx));
                                        }),
                                );
                            }
                            menu = menu.separator();
                        }
                        menu = menu.scrollable(true).label(label("drive_history"));
                        for (ix, visit) in pane.history.iter().enumerate().rev() {
                            let owner = owner.clone();
                            let target = visit.clone();
                            menu = menu.item(
                                PopupMenuItem::new(if visit.computer {
                                    label("all_drives").into()
                                } else {
                                    pane.path_label(&visit.path)
                                })
                                .checked(ix == pane.history_ix)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |pane, cx| {
                                        cx.emit(PaneEvent::Activate);
                                        if let Some(visit) = pane.history.get(ix)
                                            && visit.path == target.path
                                            && ix != pane.history_ix
                                        {
                                            pane.load_directory(visit.clone(), Some(ix), cx);
                                        }
                                    });
                                }),
                            );
                        }
                        menu
                    }),
            )
    }

    fn breadcrumbs(&self, width: f32, cx: &Context<Self>) -> Div {
        if self.is_computer() {
            return div()
                .flex()
                .size_full()
                .items_center()
                .truncate()
                .child(label("all_drives"));
        }
        if !self.options.breadcrumbs {
            return div().flex().size_full().items_center().child(
                div()
                    .id("raw-path")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(self.path_label(&self.folder.path)),
            );
        }
        let mut path = self.folder.path.ancestors();
        let mut visible: Vec<_> = path.by_ref().take((width / 6.) as usize + 1).collect();
        visible.reverse();
        let ellipsis = path.next().is_some();
        let owner = cx.weak_entity();
        div()
            .flex()
            .items_center()
            .min_w_0()
            .size_full()
            .when(ellipsis, |d| {
                let more = visible[0].to_owned();
                d.child(
                    Button::new("earlier-folders")
                        .ghost()
                        .small()
                        .compact()
                        .label("…")
                        .accessibility_label(label("drive_ancestors"))
                        .dropdown_menu(move |mut menu, _, cx| {
                            for folder in more.ancestors().skip(1) {
                                let owner = owner.clone();
                                let path = folder.to_owned();
                                let Some(title) =
                                    owner.upgrade().map(|pane| pane.read(cx).path_label(folder))
                                else {
                                    break;
                                };
                                menu = menu.item(PopupMenuItem::new(title).on_click(
                                    move |_, _, cx| {
                                        let _ =
                                            owner.update(cx, |pane, cx| pane.jump_up(&path, cx));
                                    },
                                ));
                            }
                            menu.scrollable(true)
                        }),
                )
            })
            .child(
                Breadcrumb::new()
                    .flex_1()
                    .min_w_0()
                    .children(visible.into_iter().map(|folder| {
                        let folder = folder.to_owned();
                        BreadcrumbItem::new(self.short_root(&folder))
                            .min_w_0()
                            .truncate()
                            .on_click(cx.listener(move |pane, _, _, cx| pane.jump_up(&folder, cx)))
                    })),
            )
    }

    fn jump_up(&mut self, folder: &Path, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(PaneEvent::Activate);
        if folder == self.folder.path {
            cx.emit(PaneEvent::OpenPath);
        } else {
            let cursor = self
                .folder
                .path
                .ancestors()
                .find(|p| p.parent() == Some(folder));
            self.navigate(folder.to_owned(), cursor.map(Path::to_owned), cx);
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Back,
    Forward,
    Edit,
    Bookmarks,
    Filter,
    Map,
    Refresh,
}

impl Action {
    fn info(self) -> (&'static str, &'static str, assets::IconName) {
        use assets::IconName as Asset;
        match self {
            Self::Back => ("back", "back", Asset::ArrowLeft),
            Self::Forward => ("forward", "forward", Asset::ArrowRight),
            Self::Edit => ("edit-address", "open_path", Asset::PenLine),
            Self::Bookmarks => ("pane-bookmarks", "bookmarks", Asset::Bookmark),
            Self::Filter => ("filter", "filter", Asset::Funnel),
            Self::Map => ("size-map", "size_map", Asset::ChartPie),
            Self::Refresh => ("refresh", "refresh", Asset::RefreshCw),
        }
    }

    fn disabled(self, pane: &FilePane) -> bool {
        match self {
            Self::Back => pane.history_target(false).is_none(),
            Self::Forward => pane.history_target(true).is_none(),
            Self::Map => !pane.ready(),
            _ => false,
        }
    }

    fn button(self, pane: &FilePane, cx: &Context<FilePane>) -> Button {
        let (id, key, icon) = self.info();
        let title = label(key);
        let shortcut = match self {
            Self::Filter => "  Ctrl+F12",
            Self::Map => "  Ctrl+Shift+S",
            Self::Refresh => "  Ctrl+R",
            _ => "",
        };
        Button::new(id)
            .ghost()
            .small()
            .icon(icon)
            .tooltip(format!("{title}{shortcut}"))
            .accessibility_label(title)
            .disabled(self.disabled(pane))
            .when(matches!(self, Self::Map), |b| b.toggled(pane.map_open()))
            .when(matches!(self, Self::Filter), |b| {
                b.toggled(!pane.mask.is_empty())
            })
            .when(matches!(self, Self::Refresh), |b| {
                b.loading(pane.load.is_some())
            })
            .on_click(cx.listener(move |pane, _, win, cx| self.run(pane, win, cx)))
    }

    fn run(self, pane: &mut FilePane, window: &mut Window, cx: &mut Context<FilePane>) {
        cx.emit(PaneEvent::Activate);
        match self {
            Self::Back => pane.history(false, cx),
            Self::Forward => pane.history(true, cx),
            Self::Edit => cx.emit(PaneEvent::OpenPath),
            Self::Bookmarks => cx.emit(PaneEvent::Bookmarks),
            Self::Filter => pane.filter_dialog(window, cx),
            Self::Map => pane.toggle_map(cx),
            Self::Refresh => pane.reload(cx),
        }
    }
}
