//! Explorer uses an address row and a command bar. Finder keeps the path
//! below the files. Places uses a single location and action row beside its sidebar.
use super::*;
use gpui_kit::assets::IconName as Asset;
mod commands;
use commands::Command;

fn divider(cx: &App) -> Div {
    div()
        .h_4()
        .mx_1()
        .border_l_1()
        .border_color(cx.theme().border)
}

impl FilePane {
    pub(crate) fn browser_header(
        &self,
        width: f32,
        places: bool,
        compact: bool,
        path: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let explorer = self.design() == FileDesign::Explorer;
        let locations = self.design() == FileDesign::Places;
        let split = explorer && !compact && path;
        let session = self.header_tools(cx);
        let width = if session.is_some() { width - 6. } else { width };
        let theme = cx.theme();
        let sidebar = || {
            Button::new("places-toggle")
                .ghost()
                .small()
                .icon(Asset::PanelLeft)
                .accessibility_label(label("drives.toggle_places"))
                .tooltip(label("drives.toggle_places"))
                .toggled(!self.places_hidden)
                .on_click(cx.listener(|pane, _, _, cx| {
                    pane.places_hidden = !pane.places_hidden;
                    cx.emit(PaneEvent::Activate);
                    cx.notify();
                }))
        };
        let elevated = self.folder.source.is_elevated();
        let nav = div()
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .when(elevated, |d| {
                d.child(
                    div()
                        .rounded_sm()
                        .px_1()
                        .text_xs()
                        .bg(theme.danger)
                        .text_color(theme.danger_foreground)
                        .child("SUDO"),
                )
            })
            .when(places, |d| d.child(sidebar()).child(divider(cx)))
            .when(width >= 14., |d| {
                d.child(Action::Back.button(self, cx))
                    .child(Action::Forward.button(self, cx))
            })
            .when(explorer && width >= 19., |d| {
                d.child(self.parent_button(cx))
            })
            .children(session)
            .when(explorer && width >= 27., |d| {
                d.child(Action::Refresh.button(self, cx))
            });
        let commands = self.browser_commands(width, split, cx);
        let line = || {
            div()
                .flex()
                .w_full()
                .items_center()
                .gap_1()
                .px_2()
                .min_w_0()
                .flex_shrink_0()
        };
        div()
            .id(if explorer {
                "explorer-toolbar"
            } else if locations {
                "places-toolbar"
            } else {
                "finder-toolbar"
            })
            .role(Role::Toolbar)
            .aria_label(label(self.design().label_key()))
            .test_support()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden()
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme.border.opacity(0.65))
            .bg(theme.secondary.opacity(if explorer { 0.62 } else { 0.36 }))
            .map(|header| {
                if split {
                    let address = self.address_bar(cx).unwrap_or_else(|| {
                        div()
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .gap_1()
                            .items_center()
                            .child(nav)
                            .child(self.drive_picker(cx))
                            .child(
                                div()
                                    .id("browser-address")
                                    .test_support()
                                    .h_8()
                                    .min_w_0()
                                    .flex_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border.opacity(0.68))
                                    .bg(theme.background.opacity(0.94))
                                    .flex()
                                    .items_center()
                                    .px_1()
                                    .child(self.path_crumbs(cx)),
                            )
                            .when(width >= 34. && Command::Search.available(), |d| {
                                d.child(self.search_button(width >= 42., cx))
                            })
                    });
                    header.child(line().h_11().child(address)).child(
                        line()
                            .h_10()
                            .border_t_1()
                            .border_color(theme.border.opacity(0.55))
                            .bg(theme.background.opacity(0.78))
                            .child(commands),
                    )
                } else if (explorer || locations)
                    && let Some(editor) = self.address_bar(cx)
                {
                    header.child(line().h_9().child(editor))
                } else if locations && path && !compact {
                    header.child(
                        line()
                            .h_11()
                            .child(nav)
                            .child(self.drive_picker(cx))
                            .child(
                                div()
                                    .id("browser-address")
                                    .test_support()
                                    .min_w_0()
                                    .flex_1()
                                    .h_8()
                                    .rounded_lg()
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .px_1()
                                    .bg(theme.background.opacity(0.88))
                                    .child(self.path_crumbs(cx)),
                            )
                            .child(commands),
                    )
                } else {
                    header.child(
                        line()
                            .when(compact, |d| d.h_9())
                            .when(!compact, |d| d.h_11())
                            .child(nav)
                            .child(self.folder_title(cx))
                            .child(commands),
                    )
                }
            })
    }

    fn folder_title(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let name = if self.is_computer() {
            label("drives.all").into()
        } else {
            Self::crumb_name(self.displayed_folder())
        };
        let path = if self.is_computer() {
            label("drives.all")
        } else {
            self.displayed_folder().navigation_label()
        };
        Button::new("browser-folder")
            .ghost()
            .small()
            .compact()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .accessibility_label(format!("{} · {path}", label("files.open.path")))
            .tooltip(format!("{path}  {}", itinavis::shortcut("Ctrl+L")))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::OpenPath)))
    }

    fn drive_picker(&self, cx: &Context<Self>) -> AnyElement {
        let remote = self.folder.host_entry().source.is_remote();
        let title = self.drives.server.as_ref().map_or_else(
            || label("drives.choose"),
            |name| format!("{name} · {}", label("drives.choose")),
        );
        let button = Button::new("browser-drive")
            .when(!remote, |button| {
                let target = if self.is_computer() {
                    DriveTarget::Computer
                } else if let Some(drive) = self
                    .drives
                    .current(&self.displayed_folder().host_entry().path)
                {
                    DriveTarget::Volume(drive.root.clone())
                } else {
                    return button;
                };
                Self::drive_context(button, cx.weak_entity(), target)
            })
            .small()
            .ghost()
            .compact()
            .w_10()
            .px_1()
            .icon(if remote {
                Asset::Server
            } else {
                Asset::Monitor
            })
            .child(Icon::new(Asset::ChevronDown).size_3())
            .accessibility_label(title.clone())
            .tooltip(format!("{title}  {}", itinavis::shortcut("Alt+D")));
        let anchor = if self.design() == FileDesign::Finder {
            Anchor::BottomLeft
        } else {
            Anchor::TopLeft
        };
        self.drive_dropdown(button, anchor, cx)
    }

    pub(crate) fn finder_path(&self, cx: &Context<Self>) -> Div {
        div()
            .h_9()
            .flex()
            .flex_shrink_0()
            .items_center()
            .border_t_1()
            .border_color(cx.theme().border.opacity(0.66))
            .bg(cx.theme().sidebar.opacity(0.42))
            .child(self.address_bar(cx).unwrap_or_else(|| {
                div()
                    .px_2()
                    .gap_1()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .child(self.drive_picker(cx))
                    .child(self.path_crumbs(cx))
                    .child(self.parent_button(cx))
            }))
    }

    fn search_button(&self, named: bool, cx: &Context<Self>) -> Button {
        Command::Search.button(self, named, cx).when(named, |b| {
            b.h_8()
                .mx_1()
                .bg(cx.theme().background.opacity(0.7))
                .text_color(cx.theme().muted_foreground)
                .border_1()
                .border_color(cx.theme().border.opacity(0.6))
        })
    }

    fn browser_commands(&self, width: f32, split: bool, cx: &Context<Self>) -> Div {
        let finder = self.design() == FileDesign::Finder;
        let explorer = self.design() == FileDesign::Explorer;
        let show_files = split && width >= 26.;
        let show_sort = !self.is_computer() && if split { width >= 17. } else { width >= 34. };
        let show_view = !self.is_computer() && (split || width >= 18.);
        let segmented = finder && width >= 42.;
        let show_quick =
            Command::Preview.available() && ((split && width >= 25.) || (!split && width >= 42.));
        let show_search = Command::Search.available() && !split && width >= 25.;
        let show_bookmarks = width >= if split { 14. } else { 30. };
        let show_filter = split && width >= 20.;
        let show_map = Action::Map.available() && split && width >= 39.;
        let named = split && width >= 45.;
        let mut row = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .when(split, |d| d.flex_1())
            .when(!split, |d| d.flex_shrink_0());
        if show_files {
            for command in Command::files() {
                row = row.child(command.button(self, command == Command::NewFolder && named, cx));
                if command == Command::NewFolder {
                    row = row.child(divider(cx));
                }
            }
            row = row.child(divider(cx));
        }
        let visible = move |action| match action {
            Action::Back | Action::Forward => width >= 14.,
            Action::Edit => false,
            Action::Bookmarks => show_bookmarks,
            Action::Filter => show_filter,
            Action::Map => show_map,
            Action::Refresh => explorer && width >= 27.,
        };
        let owner = cx.weak_entity();
        let overflow = Button::new("browser-more")
            .small()
            .ghost()
            .icon(Asset::Ellipsis)
            .accessibility_label(label("files.more_actions"))
            .tooltip(label("files.more_actions"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, win, cx| {
                let Some(entity) = owner.upgrade() else {
                    return menu;
                };
                let pane = entity.read(cx);
                if !show_files {
                    for command in Command::files() {
                        menu = menu.item(command.item(pane, owner.clone()));
                    }
                    menu = menu.separator();
                }
                if !show_quick && Command::Preview.available() {
                    menu = menu.item(Command::Preview.item(pane, owner.clone()));
                }
                if !(show_search || split && width >= 34.) && Command::Search.available() {
                    menu = menu.item(Command::Search.item(pane, owner.clone()));
                }
                let listing = !pane.is_computer();
                if listing && !show_view {
                    let views = PopupMenu::build(win, cx, |m, _, cx| {
                        entity.read(cx).view_menu(m, owner.clone())
                    });
                    menu = menu.item(PopupMenuItem::submenu(label("menu.view"), views));
                }
                if listing && !show_sort {
                    let sorts = PopupMenu::build(win, cx, |m, _, cx| {
                        entity.read(cx).sort_menu(m, owner.clone())
                    });
                    menu = menu.item(PopupMenuItem::submenu(label("files.sort_by"), sorts));
                }
                let pane = entity.read(cx);
                if !explorer || width < 19. {
                    let parent = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label("navigation.up"))
                            .icon(Asset::ArrowUp)
                            .disabled(!pane.is_computer() && !pane.can_parent())
                            .on_click(move |_, _, cx| {
                                let _ = parent.update(cx, |p, cx| {
                                    cx.emit(PaneEvent::Activate);
                                    p.parent(cx);
                                });
                            }),
                    );
                }
                for action in [
                    Action::Back,
                    Action::Forward,
                    Action::Edit,
                    Action::Refresh,
                    Action::Bookmarks,
                    Action::Filter,
                    Action::Map,
                ] {
                    if visible(action) || !action.available() {
                        continue;
                    }
                    let owner = owner.clone();
                    let (_, key, icon) = action.info();
                    menu = menu.item(
                        PopupMenuItem::new(label(key))
                            .icon(icon)
                            .disabled(action.disabled(pane))
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |p, cx| action.run(p, win, cx));
                            }),
                    );
                }
                let drives = owner.clone();
                let root = owner.clone();
                menu = menu
                    .separator()
                    .item(
                        PopupMenuItem::new(label("drives.choose"))
                            .icon(Asset::HardDrive)
                            .on_click(move |_, win, cx| {
                                let _ = drives.update(cx, |p, cx| p.drive_menu(win, cx));
                            }),
                    )
                    .item(
                        PopupMenuItem::new(label("navigation.root"))
                            .icon(Asset::FolderRoot)
                            .on_click(move |_, _, cx| {
                                let _ = root.update(cx, |p, cx| {
                                    cx.emit(PaneEvent::Activate);
                                    p.root(cx);
                                });
                            }),
                    );
                pane.full_history(menu.separator().label(label("drives.history")), &owner)
            });
        let host = matches!(self.drives.actions.as_ref(),
            Some((HeaderMenu::Favorites, _, _)) if !show_bookmarks)
            || matches!(self.drives.actions.as_ref(), Some((HeaderMenu::Space, _, _)) if !show_map);
        row.when(show_sort && !finder, |d| {
            d.child(self.sort_picker(named, cx))
        })
        .when(show_view, |d| {
            if segmented {
                d.child(self.view_switch(cx))
            } else {
                d.child(self.view_picker(named, cx))
            }
        })
        .when(show_sort && finder, |d| {
            d.child(self.sort_picker(false, cx))
        })
        .when(split, |d| d.child(div().flex_1()))
        .when(show_bookmarks, |d| {
            d.child(Action::Bookmarks.button(self, cx))
        })
        .when(show_filter, |d| d.child(Action::Filter.button(self, cx)))
        .when(show_map, |d| d.child(Action::Map.button(self, cx)))
        .when(show_quick, |d| {
            d.child(Command::Preview.button(self, width >= 58. && split, cx))
        })
        .child(if host {
            self.menu_host(overflow)
        } else {
            overflow.into_any_element()
        })
        .when(show_search, |d| d.child(self.search_button(false, cx)))
    }
}
