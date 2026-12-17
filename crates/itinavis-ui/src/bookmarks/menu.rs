use super::*;
use gpui_kit::component::{
    menu::{PopupMenu, PopupMenuItem},
    notification::Notification,
    tooltip::Tooltip,
};

impl Workspace {
    pub(crate) fn bookmark_menu(&self, win: &mut Window, cx: &mut Context<Self>) {
        let menu = self.bookmark_choices(win.focused(cx), win, cx);
        self.update_pane(cx, |p, cx| p.show_favorites(menu, win, cx));
    }

    pub(crate) fn bookmark_choices(
        &self,
        previous: Option<FocusHandle>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PopupMenu> {
        let list = self.bookmark_list(win, cx);
        PopupMenu::build(win, cx, |menu, win, cx| {
            let menu = menu
                .accessibility_label(label("bookmarks.title"))
                .scrollable(true)
                .min_w((win.rem_size() * 19.).min(win.viewport_size().width - px(16.)))
                .max_w((win.rem_size() * 30.).min(win.viewport_size().width - px(16.)))
                .max_h(win.viewport_size().height * 0.75)
                .when_some(previous, |m, f| m.action_context(f));
            if list.read(cx).busy {
                // Keep the list alive only for the lifetime of this popup.
                let pending = list.clone();
                cx.observe_in(&list, win, move |menu, _, win, cx| {
                    menu.rebuild(win, cx, |m, _, cx| BookmarkList::items(m, &pending, cx));
                })
                .detach();
                menu.item(PopupMenuItem::new(label("status.loading")).disabled(true))
            } else {
                BookmarkList::items(menu, &list, cx)
            }
        })
    }
}

impl BookmarkList {
    fn items(mut menu: PopupMenu, list: &Entity<Self>, cx: &App) -> PopupMenu {
        let state = list.read(cx);
        let manage = list.clone();
        let add = list.clone();
        let available = state
            .current
            .as_ref()
            .is_some_and(|path| !state.paths.iter().any(|b| &b.path == path));
        let action = |id: &'static str, key: &'static str| {
            PopupMenuItem::element(move |_, _| {
                div()
                    .id(id)
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(label(key))
            })
            .accessibility_label(label(key))
        };
        menu = menu
            .item(
                action("bookmark-quick-add", "bookmarks.add")
                    .icon(assets::IconName::Plus)
                    .disabled(!available)
                    .on_click(move |_, win, cx| {
                        let state = add.read(cx);
                        let Some(path) = state.current.clone() else {
                            return;
                        };
                        if state.paths.iter().any(|b| b.path == path) {
                            return;
                        }
                        let mut paths = state.paths.clone();
                        paths.push(Bookmark::new(path));
                        let task = add.update(cx, |s, cx| s.save(paths, cx));
                        win.spawn(cx, async move |cx| {
                            let result = task.await;
                            let _ = cx.update(|win, cx| {
                                win.push_notification(
                                    match result {
                                        Ok(_) => Notification::success(label("bookmarks.added")),
                                        Err(e) => Notification::error(e),
                                    },
                                    cx,
                                );
                            });
                        })
                        .detach();
                    }),
            )
            .item(
                action("bookmark-manage", "bookmarks.manage")
                    .icon(assets::IconName::Settings)
                    .on_click(move |_, win, cx| {
                        let list = manage.clone();
                        win.defer(cx, move |win, cx| Self::manage(list, win, cx));
                    }),
            );
        if state.error.is_some() {
            menu = menu
                .separator()
                .item(PopupMenuItem::new(label("bookmarks.read_error")).disabled(true));
        }
        for (i, section) in Entries::new(state, cx).sections.into_iter().enumerate() {
            menu = menu.separator().label(section.name);
            for (j, row) in section.rows.into_iter().enumerate() {
                let path = row.path;
                let pane = state.pane.clone();
                let text = path.display().to_string();
                let title = if row.title.is_empty() {
                    text.clone()
                } else {
                    format!("{} · {text}", row.title)
                };
                let checked = state.current.as_ref() == Some(&text);
                let id = row
                    .id
                    .map(|ix| ("bookmark-go", ix).into())
                    .unwrap_or_else(|| {
                        ElementId::from(SharedString::from(format!("place-{i}-{j}")))
                    });
                menu = menu.item(
                    PopupMenuItem::element({
                        let title = title.clone();
                        move |_, _| {
                            let tip = title.clone();
                            div()
                                .id(id.clone())
                                .test_support()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_middle()
                                .child(title.clone())
                                .tooltip(move |win, cx| Tooltip::new(tip.clone()).build(win, cx))
                        }
                    })
                    .accessibility_label(title)
                    .checked(checked)
                    .on_click(move |_, _, cx| {
                        let _ = pane.update(cx, |p, cx| p.go_to(path.clone(), cx));
                    }),
                );
            }
        }
        menu
    }
}
