use super::*;
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use itinavis_config::bookmarks::{Owner, load, save};

#[derive(Clone)]
pub(super) enum Scope {
    Saved(Owner),
    Session(Entity<Vec<String>>),
}

impl Scope {
    pub(super) fn paths(&self, cx: &App) -> Vec<PathBuf> {
        let paths = match self {
            Self::Session(paths) => paths.read(cx).clone(),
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
    pane: Entity<FilePane>,
    current: Option<String>,
    command: Entity<CommandState>,
    paths: Vec<String>,
    moved_to: Option<usize>,
    busy: bool,
    error: Option<String>,
}

impl BookmarkList {
    fn change(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        if self.busy || paths == self.paths {
            return;
        }
        self.error = None;
        match &self.scope {
            Scope::Session(items) => {
                items.update(cx, |items, _| items.clone_from(&paths));
                self.paths = paths;
            }
            Scope::Saved(owner) => {
                self.busy = true;
                let owner = owner.clone();
                let previous = self.paths.clone();
                let job = cx.background_spawn(async move {
                    let result = settings::config_file("bookmarks.json")
                        .and_then(|path| save(&path, owner, &previous, &paths));
                    (result, paths)
                });
                cx.spawn(async move |this, cx| {
                    let (result, paths) = job.await;
                    let _ = this.update(cx, |list, cx| {
                        list.busy = false;
                        match result {
                            Ok(()) => list.paths = paths,
                            Err(e) => {
                                list.error =
                                    Some(format!("{} · {e}", label("bookmarks_write_error")))
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }
}

impl Render for BookmarkList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut selected = self.command.read(cx).selected_index();
        if !self.busy
            && let Some(row) = self.moved_to.take()
            && self.error.is_none()
            && let Some(index) = &mut selected
        {
            // Command preserves a row number when its model changes. Keep the moved
            // folder selected, including when a search limits the visible rows.
            index.row = row;
            let command = self.command.clone();
            window.defer(cx, move |win, cx| {
                command.update(cx, |state, cx| state.set_selected_index(selected, win, cx));
            });
        }
        let selected = selected.map(|ix| ix.row).filter(|&i| i < self.paths.len());
        let add = self
            .current
            .as_ref()
            .is_some_and(|p| !self.paths.contains(p));
        let pane = self.pane.clone();
        let selection = cx.weak_entity();
        let owner = cx.weak_entity();
        let scope = match &self.scope {
            Scope::Session(_) => label("bookmarks_session"),
            Scope::Saved(Owner::Local) => label("bookmarks_local"),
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
            let key = if up { "bookmark_up" } else { "bookmark_down" };
            let pair = selected.and_then(|i| {
                let other = if up { i.checked_sub(1)? } else { i + 1 };
                (other < self.paths.len()).then_some((i, other))
            });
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
                        let mut paths = list.paths.clone();
                        paths.swap(i, other);
                        list.moved_to = Some(other);
                        list.change(paths, cx);
                    }
                }))
        };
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
                Command::new(&self.command)
                    .placeholder(label("bookmark_search"))
                    .max_h(rems(11.))
                    .items(self.paths.iter().map(|p| {
                        CommandItem::new()
                            .label(p.clone())
                            .checked(Some(p) == self.current.as_ref())
                    }))
                    .empty({
                        let key = if self.busy {
                            "loading"
                        } else if self.paths.is_empty() {
                            "bookmarks_empty"
                        } else {
                            "bookmark_no_match"
                        };
                        move |_, _, _| div().p_3().text_sm().child(label(key))
                    })
                    .on_select(move |_, _, cx| {
                        let _ = selection.update(cx, |_, cx| cx.notify());
                    })
                    .on_query(cx.listener(|_, _, _, cx| cx.notify()))
                    .on_confirm(move |ix, win, cx| {
                        if let Some(list) = owner.upgrade()
                            && let Some(path) = list.read(cx).paths.get(ix.row).map(PathBuf::from)
                        {
                            pane.update(cx, |p, cx| p.go_to(path, cx));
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
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("bookmark-add")
                            .small()
                            .label(label("bookmark_add"))
                            .disabled(self.busy || !add)
                            .when_some(self.current.clone(), |b, p| b.tooltip(p))
                            .on_click(cx.listener(|list, _, _, cx| {
                                if let Some(path) = &list.current
                                    && !list.paths.contains(path)
                                {
                                    let mut paths = list.paths.clone();
                                    paths.push(path.clone());
                                    list.change(paths, cx);
                                }
                            })),
                    )
                    .child(div().flex_1())
                    .child(reorder(true))
                    .child(reorder(false))
                    .child(
                        Button::new("bookmark-remove")
                            .small()
                            .ghost()
                            .label(label("bookmark_remove"))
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
    pub(super) fn bookmark_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        let slot = &self.files[&self.active];
        let pane = slot.pane.clone();
        let scope = slot.bookmarks.clone();
        let folder = pane.read(cx).folder();
        let current = pane
            .read(cx)
            .ready()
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
        let focus = command.clone();
        let list = cx.new(|cx: &mut Context<BookmarkList>| {
            let mut list = BookmarkList {
                scope,
                pane,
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
                        load(&settings::config_file("bookmarks.json")?, &owner)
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
                                        Some(format!("{} · {e}", label("bookmarks_read_error")));
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            list
        });
        window.open_dialog(cx, move |dialog, win, _| {
            dialog
                .title(label("bookmarks"))
                .width(win.rem_size() * 33.)
                .child(list.clone())
        });
        window.on_next_frame(move |win, cx| focus.update(cx, |state, cx| state.focus(win, cx)));
    }
}
