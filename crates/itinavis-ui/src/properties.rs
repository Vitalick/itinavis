use super::*;
use crate::controls::Checkbox;
use address::Address;
use gpui_kit::component::{dialog::DialogId, scroll::ScrollableElement};
use itinavis_files::{Entry, Kind};
use itinavis_files_ui::format_size;
use metadata::{Access, Snapshot, parse_mode};

mod address;
mod metadata;
#[cfg(test)]
mod tests;

pub(super) fn available(pane: &FilePane) -> bool {
    pane.has_single_selection()
        || (pane.ready()
            && !pane.has_selection()
            && !pane.map_open()
            && pane.current().is_some_and(|e| e.kind == Kind::Other))
}

impl Workspace {
    pub(super) fn property_dialog(&self, win: &mut Window, cx: &mut Context<Self>) {
        let pane = &self.files[&self.active].pane;
        let view = pane.read(cx);
        if !available(view) {
            return;
        }
        let Some(entry) = view
            .selected_items()
            .pop()
            .or_else(|| view.current().cloned())
        else {
            return;
        };
        let folder = view.selection_source();
        let address = Address::for_item(&folder, &entry);
        let owner = cx.weak_entity();
        let content = cx.new(|cx| {
            let card = Card {
                owner,
                pane: pane.clone(),
                folder,
                address,
                dialog: None,
                snapshot: None,
                mode: cx.new(|cx| InputState::new(win, cx)),
                readonly: false,
                busy: true,
                error: None,
            };
            card.load(entry, win, cx);
            card
        });
        win.focus(&self.focus, cx);
        let form = content.clone();
        let id = win.open_dialog(cx, move |dialog, win, _| {
            dialog
                .title(label("properties.title"))
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 40.))
                .overlay_closable(false)
                .child(form.clone())
        });
        content.update(cx, |card, _| card.dialog = Some(id));
    }
}

struct Card {
    owner: WeakEntity<Workspace>,
    pane: Entity<FilePane>,
    folder: Location,
    address: Address,
    dialog: Option<DialogId>,
    snapshot: Option<Snapshot>,
    mode: Entity<InputState>,
    readonly: bool,
    busy: bool,
    error: Option<&'static str>,
}

impl Card {
    fn load(&self, entry: Entry, win: &mut Window, cx: &mut Context<Self>) {
        let folder = self.folder.clone();
        let job = cx.background_spawn(async move { Snapshot::read(&folder, &entry) });
        cx.spawn_in(win, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |card, win, cx| {
                card.busy = false;
                match result {
                    Ok(snapshot) => {
                        match snapshot.access {
                            Some(Access::Mode(bits)) => card
                                .mode
                                .update(cx, |f, cx| f.set_value(format!("{bits:03o}"), win, cx)),
                            Some(Access::Readonly(value)) => card.readonly = value,
                            None => {}
                        }
                        card.snapshot = Some(snapshot);
                    }
                    Err(reason) => card.error = Some(reason),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.clone().filter(|_| !self.busy) else {
            return;
        };
        let Some(current) = snapshot.access else {
            return;
        };
        let requested = match current {
            Access::Mode(_) => parse_mode(&self.mode.read(cx).value()),
            Access::Readonly(_) => Some(Access::Readonly(self.readonly)),
        };
        let Some(requested) = requested else {
            self.error = Some("properties.invalid");
            cx.notify();
            return;
        };
        if requested == current {
            self.close(win, cx);
            return;
        }
        let pane = self.pane.read(cx);
        if !pane.ready()
            || !pane.writable()
            || !Arc::ptr_eq(&pane.folder().source, &self.folder.source)
            || pane.selection_source().path != self.folder.path
            || !self.owner.upgrade().is_some_and(|owner| {
                owner
                    .read(cx)
                    .files
                    .values()
                    .any(|slot| slot.pane == self.pane)
            })
        {
            self.error = Some("properties.changed");
            cx.notify();
            return;
        }
        self.error = None;
        self.busy = true;
        cx.notify();
        let folder = self.folder.clone();
        let job = cx.background_spawn(async move { snapshot.apply(&folder, requested) });
        let owner = self.owner.clone();
        let target = self.folder.clone();
        cx.spawn_in(win, async move |this, cx| {
            let result = job.await;
            let _ = owner.update(cx, |w, cx| w.refresh_panes(&target, None, cx));
            let _ = this.update_in(cx, |card, win, cx| {
                card.busy = false;
                match result {
                    Ok(()) => card.close(win, cx),
                    Err(reason) => {
                        card.error = Some(reason);
                        if let Some(snapshot) = &mut card.snapshot {
                            snapshot.access = None;
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn close(&self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.dialog {
            win.close_dialog_by_id(id, cx);
        }
    }
}

fn row(key: &str, value: impl IntoElement) -> Div {
    div()
        .flex()
        .gap_2()
        .items_center()
        .child(div().w(rems(10.)).flex_shrink_0().child(label(key)))
        .child(div().min_w_0().flex_1().child(value))
}

fn copy_button(key: &'static str, text: &str) -> Button {
    let text = text.to_owned();
    Button::new(key)
        .small()
        .label(label(key))
        .tooltip(text.clone())
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())))
}

impl Render for Card {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .max_h(win.viewport_size().height * 0.6)
            .overflow_y_scrollbar()
            .child(row(
                "properties.path",
                div().truncate().child(self.address.path.clone()),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(copy_button("properties.copy_path", &self.address.path))
                    .when_some(self.address.uri.as_ref(), |d, uri| {
                        d.child(copy_button("properties.copy_uri", uri))
                    }),
            );
        if let Some(snapshot) = &self.snapshot {
            let entry = &snapshot.entry;
            let kind = match entry.kind {
                Kind::Other if snapshot.link => "properties.link",
                Kind::Other => "properties.other",
                Kind::Folder if self.folder.source.virtual_directories() => "properties.prefix",
                Kind::File if self.folder.source.virtual_directories() => "properties.object",
                Kind::Folder => "columns.folder",
                Kind::File => "files.count.one",
            };
            let info = &entry.metadata;
            body = body
                .child(row("properties.type", label(kind)))
                .when_some(entry.size, |d, n| {
                    d.child(row("columns.size", format_size(n, true)))
                })
                .when_some(info.modified, |d, t| {
                    let stamp = chrono::DateTime::<chrono::Utc>::from(t);
                    d.child(row(
                        "columns.modified",
                        stamp.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
                    ))
                })
                .when_some(info.attributes, |d, a| {
                    d.child(row("columns.attributes", format!("0x{a:08X}")))
                });
            for (key, id) in [("columns.owner", info.uid), ("columns.group", info.gid)] {
                body = body.child(row(
                    key,
                    id.map_or_else(|| label("columns.none"), |id| id.to_string()),
                ));
            }
            body = match snapshot.access {
                Some(Access::Mode(_)) => body.child(row(
                    "properties.mode",
                    Input::new(&self.mode)
                        .id("prop-mode")
                        .aria_label(label("properties.mode"))
                        .disabled(self.busy),
                )),
                Some(Access::Readonly(_)) => body.child(
                    Checkbox::new("prop-readonly")
                        .checked(self.readonly)
                        .disabled(self.busy)
                        .label(label("properties.readonly"))
                        .on_change(cx.listener(|this, value, _, cx| {
                            this.readonly = *value;
                            cx.notify();
                        })),
                ),
                None => body.when_some(info.permissions, |d, bits| {
                    d.child(row("columns.permissions", format!("{bits:04o}")))
                }),
            };
        }
        let editable = self.snapshot.as_ref().is_some_and(|s| s.access.is_some());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(body)
            .when(self.busy, |d| d.child(label("status.working")))
            .when_some(self.error, |d, reason| {
                d.child(div().text_color(cx.theme().danger).child(label(reason)))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("prop-close")
                            .label(label("common.dismiss"))
                            .on_click(cx.listener(|this, _, win, cx| this.close(win, cx))),
                    )
                    .when(editable, |d| {
                        d.child(
                            Button::new("prop-apply")
                                .primary()
                                .label(label("common.apply"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, win, cx| this.apply(win, cx))),
                        )
                    }),
            )
    }
}
