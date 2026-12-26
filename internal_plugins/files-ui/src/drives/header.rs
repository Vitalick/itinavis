use super::*;
use itinavis_ui_components::{
    DropdownMenu,
    strip::{strip_scrollbar, strip_shadows},
};
mod browser;
use gpui_kit::component::{Selectable, tooltip::Tooltip};

fn drive_button(id: impl Into<ElementId>, active: bool, cx: &App) -> Button {
    let theme = cx.theme();
    Button::new(id)
        .small()
        .compact()
        .selected(active)
        .toggled(active)
        .when(active, |button| {
            button
                .bg(theme.list_active.opacity(0.92))
                .border_color(theme.list_active_border.opacity(0.52))
                .text_color(theme.foreground)
        })
}

pub(super) fn drive_icon(kind: DriveKind) -> assets::IconName {
    match kind {
        DriveKind::Local => assets::IconName::HardDrive,
        DriveKind::Removable => assets::IconName::Usb,
        DriveKind::Network => assets::IconName::Network,
        DriveKind::Optical => assets::IconName::Disc,
    }
}

// The closed picker stays compact even when a volume has a custom name.
pub(super) fn selector_id(root: &Path, device: Option<&Path>) -> SharedString {
    use std::path::{Component, Prefix};

    if let Some(id) = FilePane::disk_id(device) {
        return id.to_owned().into();
    }
    if let Some(Component::Prefix(prefix)) = root.components().next() {
        match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                return char::from(letter.to_ascii_uppercase()).to_string().into();
            }
            Prefix::UNC(_, share) | Prefix::VerbatimUNC(_, share) => {
                return share.to_string_lossy().into_owned().into();
            }
            _ => {}
        }
    }
    match device.unwrap_or(root).file_name() {
        Some(name) => format!("/{}", name.to_string_lossy()).into(),
        None => "/".into(),
    }
}

fn free_space(drive: &Drive) -> Option<String> {
    drive.space.map(|space| {
        format!(
            "{} {} / {}",
            label("drives.free"),
            format_size(space.available, false),
            format_size(space.total, false)
        )
    })
}

impl FilePane {
    // Both the toolbar and the classic drive strip expose the same live menu.
    // The toolkit owns trigger hit testing, toggling, positioning and focus.
    fn drive_dropdown(&self, trigger: Button, anchor: Anchor, cx: &Context<Self>) -> AnyElement {
        let menu = self.drives.popup.as_ref().map(|p| p.menu.clone());
        let open = menu.is_some();
        gpui_kit::component::popover::Popover::new("drive-dropdown")
            .trigger(trigger.aria_expanded(open))
            .trigger_style(StyleRefinement::default().flex_shrink_0())
            .anchor(anchor)
            .offset(px(4.))
            .appearance(false)
            .overlay_closable(false)
            .open(open)
            .when_some(menu.as_ref(), |p, menu| {
                p.track_focus(&menu.focus_handle(cx))
            })
            .on_open_change(cx.listener(|pane, open, win, cx| {
                if *open {
                    pane.drive_menu(win, cx);
                } else {
                    pane.drives.popup = None;
                    cx.notify();
                }
            }))
            .content(move |_, _, _| {
                div().children(menu.as_ref().map(|menu| menu_panel(menu, anchor, true)))
            })
            .into_any_element()
    }

    pub(super) fn drive_title(&self, drive: &Drive, cx: &App) -> String {
        if let Some(server) = self.drives.server.as_ref() {
            return format!("{server} · {}", self.path_label(&drive.root));
        }
        let mut parts = Vec::new();
        let name = if FilePane::disk_id(drive.device.as_deref()).is_some() {
            parts.push(
                self.drive_caption_for(drive, DriveLabels::LetterName, cx)
                    .to_string(),
            );
            ""
        } else {
            self.drive_name(drive, cx)
        };
        parts.push(self.path_label(&drive.root).to_string());
        match drive.kind {
            DriveKind::Removable => parts.push(label("drives.removable")),
            DriveKind::Network => parts.push(label("drives.network")),
            DriveKind::Optical => parts.push(label("drives.optical")),
            DriveKind::Local => {}
        }
        if !name.is_empty() {
            parts.push(name.to_owned());
        }
        parts.extend(free_space(drive));
        parts.join(" · ")
    }

    pub(super) fn short_root(&self, root: &Path) -> SharedString {
        Self::crumb_name(&self.folder.host_entry().at(root.to_owned()))
    }

    pub(crate) fn drive_header(&self, options: PaneOptions, cx: &Context<Self>) -> Div {
        let session = (!options.show_path && self.design() == FileDesign::Classic)
            .then(|| self.header_tools(cx))
            .flatten();
        let show_row = options.drive_selector || options.drive_bar || session.is_some();
        let overflow = options.drive_bar && !options.drive_selector && self.drives.items.len() > 1;
        let host = self.displayed_folder().host_entry();
        let current = self.drives.current(&host.path);
        let root = current.map_or_else(|| self.drives.root(&host.path), |d| &d.root);
        let title = current.map_or_else(
            || self.path_label(root).to_string(),
            |d| self.drive_title(d, cx),
        );
        let info = self
            .drives
            .server
            .clone()
            .or_else(|| current.and_then(free_space));
        div()
            .relative()
            .flex_shrink_0()
            .min_w_0()
            .when(show_row, |d| {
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
                            // A remote starting folder is a shortcut, not a mount.
                            let remote = self.drives.server.is_some();
                            let device = current.and_then(|drive| drive.device.as_deref());
                            let caption = if remote {
                                SharedString::from("/")
                            } else {
                                selector_id(root, device)
                            };
                            let choose = label("drives.choose");
                            let hint = match device {
                                Some(path) if FilePane::disk_id(device).is_none() => {
                                    format!("{choose} · {} · {title}", path.display())
                                }
                                _ => format!("{choose} · {title}"),
                            };
                            let image = current.map_or_else(
                                || {
                                    Icon::new(assets::IconName::HardDrive)
                                        .small()
                                        .into_any_element()
                                },
                                |drive| self.drive_image(drive, cx).render(),
                            );
                            row.child(
                                self.drive_dropdown(
                                    drive_button("drive-selector", self.drives.popup.is_some(), cx)
                                        .when(!remote && current.is_some(), |b| {
                                            Self::drive_context(
                                                b,
                                                cx.weak_entity(),
                                                DriveTarget::Volume(root.to_owned()),
                                            )
                                        })
                                        .w(rems(if remote { 5. } else { FilePane::SELECTOR_WIDTH }))
                                        .dropdown_caret(true)
                                        .child(
                                            div()
                                                .id("drive-selector-icon")
                                                .test_support()
                                                .size_4()
                                                .flex_none()
                                                .child(image),
                                        )
                                        .child(
                                            div()
                                                .id("drive-selector-root")
                                                .test_support()
                                                .aria_label(caption.clone())
                                                .min_w_0()
                                                .truncate()
                                                .child(caption),
                                        )
                                        .accessibility_label(hint.clone())
                                        .tooltip(hint),
                                    Anchor::TopLeft,
                                    cx,
                                ),
                            )
                        })
                        .when(options.drive_bar, |row| {
                            row.child(
                                div()
                                    .id("drive-viewport")
                                    .relative()
                                    .min_w_0()
                                    .flex()
                                    .when(info.is_some(), |d| d.max_w(relative(0.5)))
                                    .on_hover(cx.listener(|pane, over: &bool, _, cx| {
                                        pane.drives.bar_hovered = *over;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .id("drive-bar")
                                            .test_support()
                                            .role(Role::Toolbar)
                                            .aria_label(label("drives.choose"))
                                            .flex()
                                            .min_w_0()
                                            .gap_1()
                                            .py_0p5()
                                            .items_center()
                                            .overflow_x_scroll()
                                            .track_scroll(&self.drives.bar_scroll)
                                            .children(self.drives.items.iter().enumerate().map(
                                                |(i, drive)| {
                                                    let path = drive.root.clone();
                                                    let title = self.drive_title(drive, cx);
                                                    let width = if FilePane::disk_id(
                                                        drive.device.as_deref(),
                                                    )
                                                    .is_some()
                                                    {
                                                        rems(12.)
                                                    } else {
                                                        rems(5.)
                                                    };
                                                    drive_button(
                                                        ("drive", i),
                                                        current == Some(drive),
                                                        cx,
                                                    )
                                                    .when(self.drives.server.is_none(), |b| {
                                                        Self::drive_context(
                                                            b,
                                                            cx.weak_entity(),
                                                            DriveTarget::Volume(path.clone()),
                                                        )
                                                    })
                                                    .child(self.drive_image(drive, cx).render())
                                                    .child(
                                                        div()
                                                            .max_w(width)
                                                            .truncate()
                                                            .child(self.drive_caption(drive, cx)),
                                                    )
                                                    .accessibility_label(title.clone())
                                                    .tooltip(title)
                                                    .on_click(cx.listener(move |pane, _, _, cx| {
                                                        pane.switch_drive(&path, cx)
                                                    }))
                                                },
                                            )),
                                    )
                                    .child(strip_shadows(self.drives.bar_scroll.clone()))
                                    .child(strip_scrollbar(
                                        "drive-scroll",
                                        &self.drives.bar_scroll,
                                        true,
                                        self.drives.bar_hovered,
                                    )),
                            )
                        })
                        .when(overflow, |row| {
                            row.child(
                                self.drive_dropdown(
                                    drive_button("drive-overflow", self.drives.popup.is_some(), cx)
                                        .icon(assets::IconName::ChevronDown)
                                        .accessibility_label(label("drives.choose"))
                                        .tooltip(label("drives.choose")),
                                    Anchor::TopLeft,
                                    cx,
                                ),
                            )
                        })
                        .when_some(info, |row, info| {
                            row.child(
                                div()
                                    .id("drive-space")
                                    .aria_label(info.clone())
                                    .test_support()
                                    .flex_1()
                                    .min_w_0()
                                    .text_right()
                                    .text_xs()
                                    .text_color(if self.folder.source.is_elevated() {
                                        cx.theme().danger
                                    } else {
                                        cx.theme().muted_foreground
                                    })
                                    .truncate()
                                    .child(info)
                                    .tooltip(move |win, cx| {
                                        Tooltip::new(title.clone()).build(win, cx)
                                    }),
                            )
                        })
                        .children(session),
                )
            })
            // Keep the popup anchor for keyboard access even when both controls are hidden.
            .when_some(
                self.drives
                    .popup
                    .as_ref()
                    .filter(|_| !options.drive_selector && !overflow),
                |d, popup| {
                    d.child(deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .snap_to_window_with_margin(px(8.))
                            .child(div().size_full().top_1().child(menu_panel(
                                &popup.menu,
                                Anchor::TopLeft,
                                true,
                            ))),
                    ))
                },
            )
    }

    pub(crate) fn navigation_header(&self, cx: &Context<Self>) -> Div {
        div()
            .h_10()
            .flex_shrink_0()
            .min_w_0()
            .bg(cx.theme().secondary.opacity(0.48))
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
        let session = (self.design() == FileDesign::Classic)
            .then(|| self.header_tools(cx))
            .flatten();
        let room = if session.is_some() { width - 6. } else { width };
        let compact = room < 26.;
        let narrow = room < 18.;

        let owner = cx.weak_entity();
        let hidden = move |action| match action {
            Action::Back | Action::Forward | Action::Bookmarks => compact,
            Action::Edit => false,
            Action::Filter | Action::Map | Action::Refresh => narrow,
        };
        let buttons = |actions: &'static [Action]| {
            actions
                .iter()
                .copied()
                .filter(|&a| a.available() && !hidden(a))
                .map(|a| a.button(self, cx))
        };
        div()
            .flex()
            .items_center()
            .px_2()
            .gap_1()
            .size_full()
            .children(buttons(&[Action::Back, Action::Forward]))
            .when(!self.folder.host_entry().source.is_remote(), |d| {
                d.child(
                    Button::new("this-computer")
                        .map(|b| Self::drive_context(b, cx.weak_entity(), DriveTarget::Computer))
                        .small()
                        .ghost()
                        .icon(assets::IconName::Monitor)
                        .accessibility_label(label("drives.all"))
                        .tooltip(label("drives.all"))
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
                    .icon(assets::IconName::FolderRoot)
                    .tooltip(label("navigation.root"))
                    .accessibility_label(label("navigation.root"))
                    .disabled(
                        !self.is_computer()
                            && self.drives.root(self.displayed_path()) == self.displayed_path(),
                    )
                    .on_click(cx.listener(|p, _, _, cx| {
                        cx.emit(PaneEvent::Activate);
                        p.root(cx);
                    })),
            )
            .child(self.parent_button(cx))
            .when(!narrow, |d| {
                d.child(
                    div()
                        .mx_1()
                        .h_4()
                        .w(px(1.))
                        .bg(cx.theme().border.opacity(0.65)),
                )
            })
            .child(Action::Edit.button(self, cx))
            .child(self.path_crumbs(cx))
            .children(session)
            .children(buttons(&[
                Action::Bookmarks, // quick access
                Action::Filter,
                Action::Map,
                Action::Refresh,
            ]))
            .when(compact, |d| {
                d.child(
                    Button::new("pane-actions")
                        .small()
                        .ghost()
                        .icon(assets::IconName::Ellipsis)
                        .tooltip(label("drives.actions"))
                        .accessibility_label(label("drives.actions"))
                        .dropdown_menu(move |mut menu, _, cx| {
                            let Some(entity) = owner.upgrade() else {
                                return menu;
                            };
                            let pane = entity.read(cx);
                            for action in [
                                Action::Back,
                                Action::Forward,
                                Action::Bookmarks,
                                Action::Filter,
                                Action::Map,
                                Action::Refresh,
                            ]
                            .into_iter()
                            .filter(|&a| a.available() && hidden(a))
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
                            pane.full_history(menu.label(label("drives.history")), &owner)
                        })
                        .map(|trigger| {
                            if self.drives.actions.as_ref().is_some_and(|(kind, _, _)| {
                                hidden(match kind {
                                    HeaderMenu::Favorites => Action::Bookmarks,
                                    HeaderMenu::Space => Action::Map,
                                })
                            }) {
                                self.menu_host(trigger)
                            } else {
                                trigger.into_any_element()
                            }
                        }),
                )
            })
    }

    fn parent_button(&self, cx: &Context<Self>) -> Button {
        Button::new("parent")
            .ghost()
            .small()
            .icon(assets::IconName::ArrowUp)
            .tooltip(format!(
                "{}  {}",
                label("navigation.up"),
                itinavis::shortcut("Backspace")
            ))
            .accessibility_label(label("navigation.up"))
            .disabled(!self.is_computer() && !self.can_parent())
            .on_click(cx.listener(|p, _, _, cx| {
                cx.emit(PaneEvent::Activate);
                p.parent(cx);
            }))
    }

    fn path_crumbs(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let path: SharedString = if self.is_computer() {
            label("drives.all").into()
        } else {
            self.displayed_folder().navigation_label().into()
        };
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
            )))
    }

    fn menu_host(&self, button: impl IntoElement) -> AnyElement {
        let Some((_, menu, _)) = &self.drives.actions else {
            return button.into_any_element();
        };
        gpui_kit::base::Popup::new("folder-popup", button)
            .anchor(Anchor::TopRight)
            .offset(px(4.))
            .flex_shrink_0()
            .content(menu_panel(menu, Anchor::TopRight, true))
            .into_any_element()
    }

    fn full_history(&self, menu: PopupMenu, owner: &WeakEntity<Self>) -> PopupMenu {
        self.history_menu(
            menu,
            owner,
            "history-all-visit",
            (0..self.history.len()).rev(),
        )
    }

    fn history_menu(
        &self,
        mut menu: PopupMenu,
        owner: &WeakEntity<Self>,
        row_id: &'static str,
        indices: impl Iterator<Item = usize>,
    ) -> PopupMenu {
        for ix in indices {
            let visit = &self.history[ix];
            let folder = visit.folder.clone();
            let computer = visit.computer;
            let title: SharedString = if computer {
                label("drives.all").into()
            } else {
                folder.navigation_label().into()
            };
            let owner = owner.clone();
            menu = menu.item(
                PopupMenuItem::element({
                    let title = title.clone();
                    move |_, _| {
                        let full = title.clone();
                        div()
                            .id((row_id, ix))
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(title.clone())
                            .tooltip(move |win, cx| Tooltip::new(full.clone()).build(win, cx))
                    }
                })
                .accessibility_label(title)
                .checked(ix == self.history_ix)
                .on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |pane, cx| {
                        // A pending navigation may have replaced this entry.
                        if let Some(target) = pane.history.get(ix)
                            && target.computer == computer
                            && target.folder.same_location(&folder)
                        {
                            cx.emit(PaneEvent::Activate);
                            pane.visit_history(ix, cx);
                        }
                    });
                }),
            );
        }
        menu.scrollable(true)
    }

    fn breadcrumbs(&self, width: f32, cx: &Context<Self>) -> Div {
        if self.is_computer() {
            return div()
                .flex()
                .size_full()
                .items_center()
                .truncate()
                .child(label("drives.all"));
        }
        if !self.options.breadcrumbs {
            return div().flex().size_full().items_center().child(
                div()
                    .id("raw-path")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(self.displayed_folder().navigation_label()),
            );
        }
        let mut path = std::iter::successors(
            Some(Visit::new(self.displayed_folder().clone(), None)),
            |v| Visit::parent(&v.folder),
        );
        let mut visible: Vec<_> = path.by_ref().take((width / 6.) as usize + 1).collect();
        visible.reverse();
        let earlier = path.next();
        // Keep named roots (including archives) as clickable crumbs.
        if visible.len() > 1 && matches!(Self::crumb_name(&visible[0].folder).as_ref(), "/" | "\\")
        {
            visible.remove(0);
        }
        let owner = cx.weak_entity();
        div()
            .flex()
            .items_center()
            .min_w_0()
            .size_full()
            .when_some(earlier, |d, more| {
                d.child(
                    Button::new("earlier-folders")
                        .ghost()
                        .small()
                        .compact()
                        .icon(assets::IconName::Ellipsis)
                        .tooltip(label("drives.ancestors"))
                        .accessibility_label(label("drives.ancestors"))
                        .dropdown_menu(move |mut menu, _, _| {
                            for visit in std::iter::successors(Some(more.clone()), |v| {
                                Visit::parent(&v.folder)
                            }) {
                                let owner = owner.clone();
                                let title = visit.folder.navigation_label();
                                menu = menu.item(PopupMenuItem::new(title).on_click(
                                    move |_, _, cx| {
                                        let _ =
                                            owner.update(cx, |pane, cx| pane.jump_up(&visit, cx));
                                    },
                                ));
                            }
                            menu.scrollable(true)
                        }),
                )
            })
            .children(visible.into_iter().enumerate().map(|(i, visit)| {
                let current = visit.folder.same_location(self.displayed_folder());
                let mut title = Self::crumb_name(&visit.folder);
                if matches!(title.as_ref(), "/" | "\\") {
                    title = label("drives.root_name").into();
                }
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .h_full()
                    .when(i != 0, |d| {
                        d.child(
                            div()
                                .id(("path-separator", i))
                                .test_support()
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .size_4()
                                .relative()
                                .top(px(1.))
                                .text_color(cx.theme().muted_foreground.opacity(0.80))
                                .child(Icon::new(IconName::ChevronRight).size_3()),
                        )
                    })
                    .child(
                        div()
                            .id(("path-folder", i))
                            .test_support()
                            .role(Role::Link)
                            .aria_label(title.clone())
                            .cursor_pointer()
                            .min_w_0()
                            .px_1()
                            .py_0p5()
                            .rounded_sm()
                            .truncate()
                            .text_ellipsis_middle()
                            .text_color(if current {
                                cx.theme().foreground
                            } else {
                                cx.theme().muted_foreground
                            })
                            .map(|d| {
                                itinavis_ui_components::motion::hover_fill(
                                    d,
                                    Some(cx.theme().list_hover.opacity(0.85)),
                                )
                            })
                            .child(title)
                            .on_click(cx.listener(move |pane, _, _, cx| pane.jump_up(&visit, cx))),
                    )
            }))
    }

    fn crumb_name(folder: &Location) -> SharedString {
        if let Some(name) = folder
            .path
            .file_name()
            .or_else(|| folder.source.archive_file()?.path.file_name())
        {
            return name.to_string_lossy().into_owned().into();
        }
        let name = folder.display_path();
        if name.ends_with(":\\") {
            return name.trim_end_matches('\\').to_owned().into();
        }
        name.into()
    }

    fn jump_up(&mut self, visit: &Visit, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(PaneEvent::Activate);
        if visit.folder.same_location(self.displayed_folder()) {
            cx.emit(PaneEvent::OpenPath);
        } else if visit.folder.same_location(&self.folder)
            && self.can_interrupt_navigation()
            && !self.history.is_empty()
        {
            self.interrupt_navigation(cx);
        } else {
            self.navigate_to(visit.clone(), cx);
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
    fn available(self) -> bool {
        !matches!(self, Self::Map) || ActivityKind::Space.enabled()
    }

    fn info(self) -> (&'static str, &'static str, assets::IconName) {
        use assets::IconName as Asset;
        match self {
            Self::Back => ("back", "navigation.back", Asset::ArrowLeft),
            Self::Forward => ("forward", "navigation.forward", Asset::ArrowRight),
            Self::Edit => ("edit-address", "files.open.path", Asset::PenLine),
            Self::Bookmarks => ("pane-bookmarks", "bookmarks.title", Asset::Bookmark),
            Self::Filter => ("filter", "filter.title", Asset::Funnel),
            Self::Map => ("size-map", "usage.map.title", Asset::ChartPie),
            Self::Refresh => ("refresh", "common.refresh", Asset::RefreshCw),
        }
    }

    fn disabled(self, pane: &FilePane) -> bool {
        match self {
            Self::Back => pane.history_target(false).is_none(),
            Self::Forward => pane.history_target(true).is_none(),
            Self::Map => {
                !ActivityKind::Space.enabled()
                    || (!pane.ready() && !pane.activities.has(ActivityKind::Space))
            }
            Self::Filter => pane.is_computer(),
            _ => false,
        }
    }

    fn button(self, pane: &FilePane, cx: &Context<FilePane>) -> AnyElement {
        let (id, key, icon) = self.info();
        let icon = match (self, pane.design()) {
            (Self::Back, FileDesign::Finder) => assets::IconName::ChevronLeft,
            (Self::Forward, FileDesign::Finder) => assets::IconName::ChevronRight,
            _ => icon,
        };
        let title = label(key);
        let shortcut = match self {
            Self::Back => "  Alt+←",
            Self::Forward => "  Alt+→",
            Self::Filter => "  Ctrl+F12",
            Self::Map => "  Ctrl+Shift+S",
            Self::Refresh => "  Ctrl+R",
            _ => "",
        };
        let button = Button::new(id)
            .ghost()
            .small()
            .icon(icon)
            .tooltip(format!("{title}  {}", itinavis::shortcut(shortcut.trim())))
            .accessibility_label(title)
            .disabled(self.disabled(pane))
            .when(matches!(self, Self::Map), |b| b.toggled(pane.map_open()))
            .when(matches!(self, Self::Filter), |b| {
                b.toggled(pane.filter_bar.is_some() || !pane.mask.is_empty())
            })
            .when(matches!(self, Self::Refresh), |b| {
                b.loading(pane.load.is_some())
            })
            .on_click(cx.listener(move |pane, _, win, cx| self.run(pane, win, cx)));
        if let Some((kind, _, _)) = &pane.drives.actions
            && matches!(
                (self, kind),
                (Self::Bookmarks, HeaderMenu::Favorites) | (Self::Map, HeaderMenu::Space)
            )
        {
            return pane.menu_host(button);
        }
        let forward = match self {
            Self::Back => false,
            Self::Forward => true,
            _ => return button.into_any_element(),
        };
        let owner = cx.weak_entity();
        // ContextMenu adds an overlay child while open. Keep it outside the
        // icon-only Button so its content and padding do not change on press.
        div()
            .id(if forward { "forward-menu" } else { "back-menu" })
            .flex()
            .flex_shrink_0()
            .child(button)
            .context_menu(move |menu, win, cx| {
                let Some(entity) = owner.upgrade() else {
                    return menu;
                };
                let pane = entity.read(cx);
                let menu = pane.history_menu(
                    menu.accessibility_label(label(key)),
                    &owner,
                    "history-visit",
                    pane.history_indices(forward),
                );
                let owner = owner.clone();
                menu.separator().submenu_with_icon(
                    Some(assets::IconName::FolderClock.into()),
                    label("drives.history"),
                    win,
                    cx,
                    move |menu, _, cx| entity.read(cx).full_history(menu, &owner),
                )
            })
            .into_any_element()
    }

    fn run(self, pane: &mut FilePane, window: &mut Window, cx: &mut Context<FilePane>) {
        cx.emit(PaneEvent::Activate);
        match self {
            Self::Back => pane.history(false, cx),
            Self::Forward => pane.history(true, cx),
            Self::Edit => cx.emit(PaneEvent::OpenPath),
            Self::Bookmarks => cx.emit(PaneEvent::Bookmarks),
            Self::Filter => pane.edit_filter(window, cx),
            Self::Map => pane.analysis_menu(window, cx),
            Self::Refresh => pane.reload(cx),
        }
    }
}
