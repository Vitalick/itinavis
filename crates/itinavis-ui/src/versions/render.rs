use super::*;
use gpui_kit::component::scroll::ScrollableElement;
use itinavis_files_ui::format_size;

fn caption(version: &Revision) -> String {
    let mut parts = Vec::new();
    if version.current {
        parts.push(label("versions.current"));
    }
    if let Some(time) = version.modified {
        let stamp = chrono::DateTime::<chrono::Utc>::from(time);
        parts.push(stamp.format("%Y-%m-%d %H:%M:%S UTC").to_string());
    }
    parts.push(
        version
            .size
            .map(|s| format_size(s, true))
            .unwrap_or_else(|| label("versions.marker")),
    );
    if let Some(class) = &version.storage_class {
        parts.push(class.clone());
    }
    parts.push(version.id.clone());
    parts.join(" · ")
}

fn button(key: &'static str, disabled: bool) -> Button {
    Button::new(key)
        .small()
        .label(label(key))
        .disabled(disabled)
}

impl Render for Inspector {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let h = win.viewport_size().height;
        let mut rows = div()
            .flex()
            .flex_col()
            .gap_1()
            .max_h(h * 0.23)
            .overflow_y_scrollbar();
        for r in &self.page.entries {
            let item = r.clone();
            let text = caption(r);
            rows = rows.child(
                Button::new(SharedString::from(format!("version-{}", r.id)))
                    .small()
                    .ghost()
                    .flex_shrink_0()
                    .justify_start()
                    .child(div().truncate().child(text.clone()))
                    .tooltip(text)
                    .selected(self.selected.as_ref() == Some(r))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = Some(item.clone());
                        this.detail.clear();
                        cx.notify();
                    })),
            );
        }
        if self.page.entries.is_empty() && !self.busy && self.detail.is_empty() {
            rows = rows.child(label("versions.empty"));
        }

        let disabled = self.busy || self.selected.as_ref().and_then(|v| v.size).is_none();
        let same = self.base == self.selected;
        let sections = [
            ("common.preview", Inspect::Preview),
            ("versions.properties", Inspect::Properties),
            ("versions.tags", Inspect::Tags),
            ("versions.compare", Inspect::Compare),
        ];
        let nav = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .child(
                button("common.refresh", self.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.load(vec![], cx))),
            )
            .child(
                button("versions.prev", self.busy || self.cursors.is_empty()).on_click(
                    cx.listener(|this, _, _, cx| {
                        let mut cursors = this.cursors.clone();
                        cursors.pop();
                        this.load(cursors, cx);
                    }),
                ),
            )
            .child((self.cursors.len() + 1).to_string())
            .child(
                button("versions.next", self.busy || self.page.next.is_none()).on_click(
                    cx.listener(|this, _, _, cx| {
                        if let Some(next) = &this.page.next {
                            let mut cursors = this.cursors.clone();
                            cursors.push(next.clone());
                            this.load(cursors, cx);
                        }
                    }),
                ),
            )
            .when(self.busy, |line| line.child(label("status.loading")));
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(sections.into_iter().map(|(key, action)| {
                let compare = matches!(action, Inspect::Compare);
                button(key, disabled || compare && (self.base.is_none() || same))
                    .on_click(cx.listener(move |this, _, _, cx| this.inspect(action, cx)))
            }))
            .child(
                button("versions.pin", disabled || same).on_click(cx.listener(|this, _, _, cx| {
                    this.base = this.selected.clone();
                    this.detail.clear();
                    cx.notify();
                })),
            )
            .child(
                button("versions.download", disabled)
                    .on_click(cx.listener(|this, _, win, cx| this.export(win, cx))),
            )
            .child(
                button("versions.restore", self.busy || self.restorable().is_none())
                    .on_click(cx.listener(|this, _, win, cx| this.confirm(win, cx))),
            );

        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .max_h(h * 0.68)
            .overflow_y_scrollbar()
            .child(self.file.source.display_path(&self.file.path))
            .child(nav)
            .child(rows)
            .when_some(self.selected.as_ref(), |view, v| {
                view.child(caption(v))
                    .when(!v.etag.is_empty(), |view| {
                        view.child(format!("ETag · {}", v.etag))
                    })
                    .when(
                        matches!(v.storage_class.as_deref(), Some("GLACIER" | "DEEP_ARCHIVE")),
                        |view| view.child(label("versions.archived")),
                    )
            })
            .when_some(self.base.as_ref(), |view, b| {
                view.child(div().text_color(cx.theme().muted_foreground).child(format!(
                    "{} · {}",
                    label("versions.compared"),
                    b.id
                )))
            })
            .child(actions)
            .when(!self.detail.is_empty(), |view| {
                view.child(
                    div()
                        .max_h(h * 0.23)
                        .overflow_y_scrollbar()
                        .child(self.detail.clone()),
                )
            })
    }
}
