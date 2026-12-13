use super::*;
use crate::menus::{Bar, Item};
use gpui_kit::component::checkbox::Checkbox;
use itinavis_files_ui::ColumnSettings;
mod palette;

impl Preferences {
    pub(super) fn bar_page(&self, cx: &Context<Self>) -> Vec<Field> {
        let mut rows = vec![
            self.check(
                "top_bar",
                self.draft.bars.top,
                |p, v| p.draft.bars.top = v,
                cx,
            ),
            self.check(
                "side_bar",
                self.draft.bars.vertical,
                |p, v| p.draft.bars.vertical = v,
                cx,
            ),
            self.check(
                "buttons",
                self.draft.buttons,
                |p, v| p.draft.buttons = v,
                cx,
            ),
            self.choice(
                "bar_order",
                [
                    ("top_short", Bar::Top),
                    ("side_short", Bar::Side),
                    ("bottom_short", Bar::Bottom),
                ],
                self.selected_bar,
                |p, b| p.selected_bar = b,
                cx,
            ),
        ];
        let bar = self.selected_bar;
        let entries = self.draft.bars.entries(bar);
        let all = entries
            .iter()
            .chain(Item::ALL.iter().filter(|item| !entries.contains(item)));
        for (i, &item) in all.enumerate() {
            let enabled = i < entries.len();
            let change = move |step| {
                cx.listener(move |p, _, _, cx| {
                    p.draft.bars.edit(bar, item, Some(step));
                    cx.notify();
                })
            };
            let key = item.label();
            let row = div()
                .flex()
                .gap_1()
                .items_center()
                .child(
                    div().min_w_0().flex_1().child(
                        Checkbox::new(("tool-toggle", i))
                            .label(label(key))
                            .checked(enabled)
                            .on_change(cx.listener(move |p, _, _, cx| {
                                p.draft.bars.edit(bar, item, None);
                                cx.notify();
                            })),
                    ),
                )
                .when(enabled, |d| {
                    d.child(
                        Button::new(("tool-up", i))
                            .xsmall()
                            .label("↑")
                            .tooltip(label("bar_earlier"))
                            .disabled(i == 0)
                            .on_click(change(-1)),
                    )
                    .child(
                        Button::new(("tool-down", i))
                            .xsmall()
                            .label("↓")
                            .tooltip(label("bar_later"))
                            .disabled(i + 1 == entries.len())
                            .on_click(change(1)),
                    )
                });
            rows.push(Field::new(key, row));
        }
        rows
    }

    fn columns(&self) -> ColumnSettings {
        if self.current {
            self.draft.columns_for(self.pane)
        } else {
            self.draft.columns.clone()
        }
    }

    pub(super) fn column_page(&self, cx: &Context<Self>) -> Vec<Field> {
        let mut rows = vec![self.pane_check("show_columns", |o| &mut o.column_header, cx)];
        for (remote, key) in [(false, "cols_local"), (true, "cols_remote")] {
            let settings = self.columns();
            let names = if remote {
                &settings.remote
            } else {
                &settings.local
            }
            .fields
            .iter()
            .filter(|c| c.visible)
            .map(|c| match c.id.as_str() {
                "name" | "size" => label(&c.id),
                _ => label(&format!("field_{}", c.id)),
            })
            .collect::<Vec<_>>()
            .join(" · ");
            rows.push(Field::new(
                key,
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Button::new(key).label(label(key)).on_click(cx.listener(
                        move |p, _, win, cx| {
                            let owner = cx.weak_entity();
                            itinavis_files_ui::edit_column_settings(
                                p.columns(),
                                remote,
                                win,
                                cx,
                                move |columns, cx| {
                                    let _ = owner.update(cx, |p, cx| {
                                        let old = p.columns();
                                        p.draft.edit_columns(p.current.then_some(p.pane), |o| {
                                            if old.local != columns.local {
                                                o.local = columns.local.clone();
                                            }
                                            if old.remote != columns.remote {
                                                o.remote = columns.remote.clone();
                                            }
                                            if old.named != columns.named {
                                                o.named = columns.named.clone();
                                            }
                                        });
                                        cx.notify();
                                    });
                                },
                            );
                        },
                    )))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(names),
                    ),
            ));
        }
        rows.push(Field::new(
            "base_style",
            Button::new("base_style")
                .label(label("base_style"))
                .on_click(cx.listener(|p, _, win, cx| p.style_dialog(win, cx))),
        ));
        rows
    }

    fn apply_then(&mut self, win: &mut Window, cx: &mut Context<Self>, action: Item) {
        if !self.apply(win, cx) {
            return;
        }
        let owner = self.owner.clone();
        win.close_dialog(cx);
        win.defer(cx, move |win, cx| {
            let _ = owner.update(cx, |w, cx| w.perform(action, win, cx));
        });
    }

    fn destinations(&self, items: &[Item], cx: &Context<Self>) -> Vec<Field> {
        items
            .iter()
            .map(|&item| {
                let key = item.label();
                Field::new(
                    key,
                    Button::new(("pref-action", item as usize))
                        .label(label(key))
                        .on_click(cx.listener(move |p, _, win, cx| p.apply_then(win, cx, item))),
                )
                .hint("apply_before_dialog", cx)
            })
            .collect()
    }
    pub(super) fn server_page(&self, cx: &Context<Self>) -> Vec<Field> {
        self.destinations(&[Item::Servers, Item::Sidebar], cx)
    }
    pub(super) fn import_page(&self, cx: &Context<Self>) -> Vec<Field> {
        self.destinations(&[Item::Import, Item::Undo], cx)
    }
}
