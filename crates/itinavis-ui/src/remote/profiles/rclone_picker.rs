//! List local remote names only after the user explicitly opens the picker.
use super::*;
use gpui_kit::component::{
    command::{CommandItem, CommandState},
    menu::PopupMenuItem,
};
use itinavis_rclone::Remote;
use itinavis_ui_components::DropdownMenu;

struct RclonePicker {
    owner: WeakEntity<Manager>,
    generation: u64,
    command: Entity<CommandState>,
    current: String,
    entries: Vec<Remote>,
    backend: Option<String>,
    loading: bool,
    error: Option<String>,
}

impl Manager {
    pub(super) fn pick_remote(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !enabled(Plugin::Rclone) {
            self.error = Some("plugins.unavailable");
            cx.notify();
            return;
        }
        let owner = cx.weak_entity();
        let generation = self.storage.generation;
        let current = text(&self.storage.bucket, cx);
        let command = cx.new(|cx| CommandState::new(win, cx));
        let focus = command.clone();
        let list = cx.new(|cx: &mut Context<RclonePicker>| {
            let query = cx.background_spawn(async { itinavis_rclone::remotes() });
            cx.spawn(async move |entity, cx| {
                let result = query.await;
                let _ = entity.update(cx, |this, cx| {
                    this.loading = false;
                    match result {
                        Ok(items) => this.entries = items,
                        Err(e) => this.error = Some(e.to_string()),
                    }
                    cx.notify();
                });
            })
            .detach();
            RclonePicker {
                owner,
                generation,
                command,
                current,
                entries: vec![],
                backend: None,
                loading: true,
                error: None,
            }
        });
        win.open_dialog(cx, move |dialog, win, _| {
            dialog
                .title(label("rclone.remotes"))
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 34.))
                .child(list.clone())
        });
        win.on_next_frame(move |win, cx| focus.update(cx, |s, cx| s.focus(win, cx)));
    }

    fn use_remote(
        &mut self,
        remote: Remote,
        generation: u64,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.storage.generation != generation
            || value(&self.storage.kind, cx) != "storage.rclone"
        {
            return;
        }
        self.storage.reset_test();
        self.storage
            .bucket
            .update(cx, |f, cx| f.set_value(remote.name, win, cx));
        self.error = None;
        cx.notify();
    }
}

fn filtered<'a>(
    entries: &'a [Remote],
    backend: Option<&'a str>,
) -> impl Iterator<Item = &'a Remote> {
    entries
        .iter()
        .filter(move |entry| backend.is_none_or(|b| entry.backend == b))
}

impl Render for RclonePicker {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let list = owner.clone();
        let manager = self.owner.clone();
        let generation = self.generation;
        let types = self
            .entries
            .iter()
            .map(|r| r.backend.clone())
            .collect::<BTreeSet<_>>();
        let empty = if self.loading {
            "status.loading"
        } else if self.entries.is_empty() {
            "rclone.empty"
        } else {
            "s3.buckets_list.no_matches"
        };
        let filter = Button::new("remote-backend")
            .small()
            .dropdown_caret(true)
            .label(self.backend.clone().unwrap_or_else(|| label("rclone.all")))
            .disabled(types.len() < 2)
            .dropdown_menu(move |mut menu, _, _| {
                for backend in std::iter::once(None).chain(types.iter().cloned().map(Some)) {
                    let owner = owner.clone();
                    let title = backend.clone().unwrap_or_else(|| label("rclone.all"));
                    menu = menu.item(PopupMenuItem::new(title).on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |list, cx| {
                            list.backend = backend.clone();
                            list.command.update(cx, |s, cx| {
                                s.set_selected_index(None, win, cx);
                                s.focus(win, cx);
                            });
                            cx.notify();
                        });
                    }));
                }
                menu
            });
        let mut view = div().flex().flex_col().gap_2().text_sm().child(filter);
        if let Some(error) = &self.error {
            return view.child(div().text_color(cx.theme().danger).child(error.clone()));
        }
        let entries = filtered(&self.entries, self.backend.as_deref());
        view = view.child(
            crate::controls::filter_command(&self.command)
                .placeholder(label("rclone.find"))
                .max_h(win.viewport_size().height * 0.4)
                .items(entries.map(|r| {
                    CommandItem::new()
                        .label(format!("{} · {}", r.name, r.backend))
                        .checked(r.name == self.current)
                }))
                .empty(move |_, _, _| div().p_3().text_sm().child(label(empty)))
                .on_confirm(move |index, win, cx| {
                    let Some(list) = list.upgrade() else { return };
                    let view = list.read(cx);
                    let Some(remote) = filtered(&view.entries, view.backend.as_deref())
                        .nth(index.row)
                        .cloned()
                    else {
                        return;
                    };
                    let _ = manager.update(cx, |m, cx| m.use_remote(remote, generation, win, cx));
                    win.close_dialog(cx);
                }),
        );
        view
    }
}

#[cfg(test)]
mod tests {
    use super::{RclonePicker, Remote, filtered};

    #[gpui_kit::test]
    async fn clear_remote_filter_restores_named_remotes(cx: &mut gpui_kit::TestAppContext) {
        super::super::tests::check_storage_filter(
            cx,
            |command| RclonePicker {
                owner: gpui_kit::WeakEntity::new_invalid(),
                generation: 0,
                command,
                current: String::new(),
                entries: ["alpha", "beta"]
                    .map(|name| Remote {
                        name: name.into(),
                        backend: "s3".into(),
                    })
                    .into(),
                backend: None,
                loading: false,
                error: None,
            },
            |list| &list.command,
        )
        .await;
    }

    #[test]
    fn exact_backend_filter_returns_the_selected_named_remote() {
        let rows = [
            ("aa", "azureblob"),
            ("bb", "s3"),
            ("cc", "azureblob"),
            ("dd", "sftp"),
        ]
        .map(|(name, backend)| Remote {
            name: name.into(),
            backend: backend.into(),
        });
        assert_eq!(filtered(&rows, None).count(), 4);
        assert_eq!(
            filtered(&rows, Some("azureblob")).nth(1).unwrap().name,
            "cc"
        );
        assert_eq!(filtered(&rows, Some("azure")).count(), 0);
    }
}
