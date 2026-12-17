use super::*;
use gpui_kit::component::{
    IndexPath,
    command::{CommandGroup, CommandItem, CommandState},
};
use itinavis_config::bookmarks::{Bookmark, Owner, load, load_bookmarks, save_bookmarks};

mod editor;
mod entries;
mod menu;
#[cfg(test)]
mod tests;
use entries::Entries;

#[derive(Clone)]
pub(super) enum Scope {
    Saved(Owner),
    Session(Entity<Vec<Bookmark>>),
}

impl Scope {
    pub(super) fn paths(&self, cx: &App) -> Vec<PathBuf> {
        let paths = match self {
            Self::Session(paths) => paths.read(cx).iter().map(|b| b.path.clone()).collect(),
            Self::Saved(owner) => settings::config_file("bookmarks.json")
                .and_then(|path| load(&path, owner))
                .unwrap_or_default(),
        };
        paths.into_iter().map(PathBuf::from).collect()
    }

    pub(super) fn new(remote: bool, cx: &mut App) -> Self {
        if remote {
            Self::Session(cx.new(|_| Vec::new()))
        } else {
            Self::Saved(Owner::Local)
        }
    }

    pub(super) fn remote(
        profile: Option<u64>,
        options: &itinavis_ssh::Options,
        cx: &mut App,
    ) -> Self {
        match profile {
            Some(id) => Self::Saved(Owner::Server {
                id,
                host: options.host.clone(),
                port: options.port,
                user: options.user.clone(),
            }),
            None => Self::new(true, cx),
        }
    }
}

struct BookmarkList {
    scope: Scope,
    pane: WeakEntity<FilePane>,
    current: Option<String>,
    command: Entity<CommandState>,
    paths: Vec<Bookmark>,
    moved_to: Option<usize>,
    busy: bool,
    error: Option<String>,
}

impl BookmarkList {
    fn save(&self, paths: Vec<Bookmark>, cx: &mut App) -> Task<Result<Vec<Bookmark>, String>> {
        let message = label("bookmarks.write_error");
        match &self.scope {
            Scope::Session(items) => {
                if *items.read(cx) != self.paths {
                    Task::ready(Err(message))
                } else {
                    items.update(cx, |items, _| items.clone_from(&paths));
                    Task::ready(Ok(paths))
                }
            }
            Scope::Saved(owner) => {
                let owner = owner.clone();
                let previous = self.paths.clone();
                cx.background_spawn(async move {
                    settings::config_file("bookmarks.json")
                        .and_then(|path| save_bookmarks(&path, owner, &previous, &paths))
                        .map(|()| paths)
                        .map_err(|e| format!("{message} · {e}"))
                })
            }
        }
    }

    fn change(&mut self, paths: Vec<Bookmark>, cx: &mut Context<Self>) {
        if self.busy || paths == self.paths {
            return;
        }
        self.error = None;
        self.busy = true;
        let job = self.save(paths, cx);
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |list, cx| {
                list.busy = false;
                match result {
                    Ok(paths) => list.paths = paths,
                    Err(e) => list.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for BookmarkList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = Entries::new(self, cx);
        let mut selected = self.command.read(cx).selected_index();
        if !self.busy
            && let Some(row) = self.moved_to.take()
            && self.error.is_none()
        {
            selected = entries.position(row);
            let command = self.command.clone();
            window.defer(cx, move |win, cx| {
                command.update(cx, |state, cx| state.set_selected_index(selected, win, cx));
            });
        }
        let selected = selected.and_then(|ix| entries.favorite(ix));
        let add = self
            .current
            .as_ref()
            .is_some_and(|p| !self.paths.iter().any(|b| &b.path == p));
        let pane = self.pane.clone();
        let selection = cx.weak_entity();
        let scope = match &self.scope {
            Scope::Session(_) => label("bookmarks.session"),
            Scope::Saved(Owner::Local) => label("bookmarks.local"),
            Scope::Saved(Owner::Storage { address, .. }) => address.clone(),
            Scope::Saved(Owner::Server {
                host, user, port, ..
            }) => format!("{user}@{host}:{port}"),
            Scope::Saved(Owner::Sftp {
                profile,
                host,
                user,
                port,
            }) => format!("{profile} · {user}@{host}:{port}"),
        };
        let reorder = |up| {
            let key = if up { "bookmarks.up" } else { "bookmarks.down" };
            let pair = selected.and_then(|i| entries.neighbor(i, up).map(|other| (i, other)));
            Button::new(key)
                .small()
                .ghost()
                .icon(if up {
                    IconName::ArrowUp
                } else {
                    IconName::ArrowDown
                })
                .accessibility_label(label(key))
                .tooltip(label(key))
                .disabled(self.busy || pair.is_none())
                .on_click(cx.listener(move |list, _, _, cx| {
                    if let Some((i, other)) = pair {
                        list.reorder(i, other, cx);
                    }
                }))
        };
        let earlier = reorder(true);
        let later = reorder(false);
        let mut command = crate::controls::filter_command(&self.command)
            .placeholder(label("bookmarks.search"))
            .max_h((window.rem_size() * 18.).min(window.viewport_size().height * 0.39));
        for section in &entries.sections {
            command = command.group(
                CommandGroup::new()
                    .label(section.name.clone())
                    .items(section.rows.iter().map(|row| row.item(self, cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(scope),
            )
            .child(
                command
                    .empty({
                        let key = if self.busy {
                            "status.loading"
                        } else if entries.sections.is_empty() {
                            "bookmarks.empty"
                        } else {
                            "bookmarks.no_match"
                        };
                        move |_, _, _| div().p_3().text_sm().child(label(key))
                    })
                    .on_select(move |_, _, cx| {
                        let _ = selection.update(cx, |_, cx| cx.notify());
                    })
                    .on_query(cx.listener(|_, _, _, cx| cx.notify()))
                    .on_confirm(move |ix, win, cx| {
                        if let Some(path) = entries.path(ix) {
                            let _ = pane.update(cx, |p, cx| p.go_to_host(path, cx));
                            win.close_dialog(cx);
                        }
                    }),
            )
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_color(cx.theme().danger).child(error))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("bookmark-add")
                            .small()
                            .label(label("bookmarks.add"))
                            .disabled(self.busy || !add)
                            .when_some(self.current.clone(), |b, p| b.tooltip(p))
                            .on_click(cx.listener(|list, _, _, cx| {
                                if let Some(path) = &list.current
                                    && !list.paths.iter().any(|b| &b.path == path)
                                {
                                    let mut paths = list.paths.clone();
                                    paths.push(Bookmark::new(path.clone()));
                                    list.change(paths, cx);
                                }
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("bookmark-edit")
                            .small()
                            .label(label("bookmarks.edit"))
                            .disabled(self.busy || selected.is_none())
                            .on_click(cx.listener(move |list, _, win, cx| {
                                if let Some(index) = selected {
                                    list.edit(index, win, cx);
                                }
                            })),
                    )
                    .child(earlier)
                    .child(later)
                    .child(
                        Button::new("bookmark-remove")
                            .small()
                            .ghost()
                            .tooltip(label("bookmarks.forget"))
                            .label(label("bookmarks.remove"))
                            .disabled(self.busy || selected.is_none())
                            .on_click(cx.listener(move |list, _, _, cx| {
                                if let Some(ix) = selected {
                                    let mut paths = list.paths.clone();
                                    paths.remove(ix);
                                    list.change(paths, cx);
                                }
                            })),
                    ),
            )
    }
}

impl Workspace {
    fn bookmark_list(&self, window: &mut Window, cx: &mut Context<Self>) -> Entity<BookmarkList> {
        let slot = &self.files[&self.active];
        let pane = slot.pane.clone();
        let scope = slot.bookmarks.clone();
        let folder = pane.read(cx).folder();
        let current = (pane.read(cx).ready() && folder.source.archive_file().is_none())
            .then(|| folder.path.to_str())
            .flatten()
            .map(|s| {
                if folder.source.is_remote() {
                    s.replace('\\', "/")
                } else {
                    s.to_owned()
                }
            });
        let command = cx.new(|cx| CommandState::new(window, cx));
        cx.new(|cx: &mut Context<BookmarkList>| {
            let mut list = BookmarkList {
                scope,
                pane: pane.downgrade(),
                current,
                command,
                paths: Vec::new(),
                moved_to: None,
                busy: false,
                error: None,
            };
            match &list.scope {
                Scope::Session(items) => list.paths = items.read(cx).clone(),
                Scope::Saved(owner) => {
                    let owner = owner.clone();
                    list.busy = true;
                    let job = cx.background_spawn(async move {
                        load_bookmarks(&settings::config_file("bookmarks.json")?, &owner)
                    });
                    cx.spawn(async move |this, cx| {
                        let result = job.await;
                        let _ = this.update(cx, |list, cx| {
                            list.busy = false;
                            match result {
                                Ok(paths) => list.paths = paths,
                                Err(e) => {
                                    list.current = None;
                                    list.error =
                                        Some(format!("{} · {e}", label("bookmarks.read_error")));
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            list
        })
    }
}

impl BookmarkList {
    fn manage(list: Entity<Self>, window: &mut Window, cx: &mut App) {
        let focus = list.read(cx).command.clone();
        window.open_dialog(cx, move |dialog, win, _| {
            dialog
                .title(label("bookmarks.title"))
                .width((win.rem_size() * 42.).min(win.viewport_size().width * 0.94))
                .child(list.clone())
        });
        window.on_next_frame(move |win, cx| focus.update(cx, |state, cx| state.focus(win, cx)));
    }
}
