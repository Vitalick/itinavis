use super::*;
use crate::controls::Checkbox;
use crate::menus::{Bar, Item, MENUS, Menu, MenuRow};
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_files_ui::ColumnSettings;
use itinavis_ui_components::DropdownMenu;
mod palette;

struct MenuEditor {
    menu: &'static Menu,
    rows: Vec<MenuRow>,
    defaults: Vec<MenuRow>,
    legacy: bool,
}

impl Render for MenuEditor {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows.iter().enumerate().map(|(i, entry)| {
            let group = self.menu.group(entry);
            let section = i == 0 || self.menu.group(&self.rows[i - 1]) != group;
            let shortcut = entry.shortcut(self.legacy);
            let row = div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .child(
                    div().min_w_0().flex_1().child(
                        Checkbox::new(("menu-toggle", i))
                            .label(entry.title())
                            .checked(!entry.hidden)
                            .disabled(entry.required())
                            .on_change(cx.listener(move |editor, visible: &bool, _, cx| {
                                editor.rows[i].hidden = !*visible;
                                cx.notify();
                            })),
                    ),
                )
                .when(!shortcut.is_empty(), |d| {
                    d.child(
                        div()
                            .rounded_sm()
                            .px_1()
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().sidebar)
                            .text_xs()
                            .child(itinavis::shortcut(shortcut)),
                    )
                })
                .children(
                    [
                        ("toolbar.earlier", IconName::ArrowUp, -1),
                        ("toolbar.later", IconName::ArrowDown, 1),
                    ]
                    .map(|(key, icon, by)| {
                        let other = i.checked_add_signed(by).filter(|n| *n < self.rows.len());
                        Button::new((key, i))
                            .small()
                            .ghost()
                            .icon(icon)
                            .accessibility_label(label(key))
                            .tooltip(label(key))
                            .disabled(other.is_none())
                            .on_click(cx.listener(move |editor, _, _, cx| {
                                if let Some(other) = other {
                                    editor.rows.swap(i, other);
                                    cx.notify();
                                }
                            }))
                    }),
                );
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .when(section && i > 0, |d| {
                    d.mt_1().pt_1().border_t_1().border_color(cx.theme().border)
                })
                .when_some(
                    self.menu.heading(group).filter(|_| section),
                    |d, heading| {
                        d.child(
                            div()
                                .py_1()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(label(heading)),
                        )
                    },
                )
                .child(row)
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(label("toolbar.menu_hint"))
            .when(self.rows.iter().any(MenuRow::required), |d| {
                d.child(label("toolbar.menu_required"))
            })
            .child(
                div()
                    .max_h(win.viewport_size().height * 0.5)
                    .overflow_y_scrollbar()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(rows),
            )
            .child(
                div().child(
                    Button::new("toolbar.menu_reset")
                        .small()
                        .label(label("toolbar.menu_reset"))
                        .disabled(self.rows == self.defaults)
                        .on_click(cx.listener(|editor, _, _, cx| {
                            editor.rows.clone_from(&editor.defaults);
                            cx.notify();
                        })),
                ),
            )
    }
}

impl Preferences {
    fn edit_menu(&self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let form = cx.new(|_| MenuEditor {
            menu: &MENUS[index],
            rows: self.draft.bars.menu(index),
            defaults: self.draft.bars.default_menu(index),
            legacy: self.draft.legacy_pane_keys,
        });
        win.open_alert_dialog(cx, move |dialog, win, _| {
            let owner = owner.clone();
            let form = form.clone();
            dialog
                .confirm()
                .title(format!(
                    "{} · {}",
                    label("toolbar.menus"),
                    label(MENUS[index].title)
                ))
                .width((win.viewport_size().width - px(64.)).min(px(620.)))
                .child(form.clone())
                .footer(commands::buttons("common.apply"))
                .on_ok(move |_, _, cx| {
                    let rows = form.read(cx).rows.clone();
                    let _ = owner.update(cx, |p, cx| {
                        p.draft.bars.set_menu(index, rows);
                        cx.notify();
                    });
                    true
                })
        });
    }

    pub(super) fn bar_page(&self, cx: &Context<Self>) -> Vec<Field> {
        let mut rows = vec![
            if self.draft.bars.entries(Bar::Top).is_empty() {
                Field::new(
                    "toolbar.top",
                    Checkbox::new("toolbar.top")
                        .label(label("toolbar.top"))
                        .disabled(true),
                )
                .hint("settings.toolbars.top_hint", cx)
            } else {
                self.check(
                    "toolbar.top",
                    self.draft.bars.top,
                    |p, v| p.draft.bars.top = v,
                    cx,
                )
            },
            self.check(
                "settings.toolbars.rail",
                self.draft.bars.rail,
                |p, v| p.draft.bars.rail = v,
                cx,
            ),
            self.check(
                "settings.toolbars.command",
                self.draft.command,
                |p, v| p.draft.command = v,
                cx,
            ),
            self.check(
                "toolbar.side",
                self.draft.bars.vertical,
                |p, v| p.draft.bars.vertical = v,
                cx,
            ),
            self.check(
                "toolbar.buttons",
                self.draft.buttons,
                |p, v| p.draft.buttons = v,
                cx,
            ),
            Field::new(
                "toolbar.menus",
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().flex().flex_wrap().gap_1().children(
                        MENUS.iter().enumerate().map(|(index, menu)| {
                            Button::new(("edit-menu", index))
                                .small()
                                .label(label(menu.title))
                                .on_click(
                                    cx.listener(move |p, _, win, cx| p.edit_menu(index, win, cx)),
                                )
                        }),
                    )),
            ),
            self.choice(
                "settings.toolbars.choose_bar",
                [
                    ("toolbar.side_short", Bar::Side),
                    ("toolbar.bottom_short", Bar::Bottom),
                ],
                self.selected_bar,
                |p, b| p.selected_bar = b,
                cx,
            ),
        ];
        let bar = self.selected_bar;
        let entries = self.draft.bars.entries(bar);
        let owner = cx.weak_entity();
        let candidates = Item::ALL
            .iter()
            .copied()
            .filter(|item| item.available() && !entries.contains(item))
            .collect::<Vec<_>>();
        let add = Button::new("tool-add")
            .small()
            .label(label("menu.commands.add_command"))
            .dropdown_caret(true)
            .disabled(candidates.is_empty())
            .dropdown_menu(move |mut menu, _, _| {
                for &item in &candidates {
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(label(item.label())).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |p, cx| {
                                if !p.draft.bars.entries(bar).contains(&item) {
                                    p.draft.bars.edit(bar, item, None);
                                    cx.notify();
                                }
                            });
                        },
                    ));
                }
                menu.scrollable(true)
            });
        rows.push(Field::new("menu.commands.add_command", div().child(add)));
        for (i, &item) in entries.iter().enumerate() {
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
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .w_6()
                        .child((i + 1).to_string()),
                )
                .child(div().min_w_0().flex_1().truncate().child(label(key)))
                .map(|d| {
                    d.child(
                        Button::new(("tool-up", i))
                            .xsmall()
                            .label("↑")
                            .tooltip(label("toolbar.earlier"))
                            .disabled(i == 0)
                            .on_click(change(-1)),
                    )
                    .child(
                        Button::new(("tool-down", i))
                            .xsmall()
                            .label("↓")
                            .tooltip(label("toolbar.later"))
                            .disabled(i + 1 == entries.len())
                            .on_click(change(1)),
                    )
                    .child(
                        Button::new(("tool-remove", i))
                            .ghost()
                            .xsmall()
                            .label("×")
                            .tooltip(label("common.delete"))
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.draft.bars.edit(bar, item, None);
                                cx.notify();
                            })),
                    )
                });
            rows.push(Field::new(key, row));
        }
        rows
    }

    pub(super) fn columns(&self) -> ColumnSettings {
        if self.current {
            self.draft.columns_for(self.pane)
        } else {
            self.draft.columns.clone()
        }
    }

    pub(super) fn column_page(&self, cx: &Context<Self>) -> Vec<Field> {
        let mut rows =
            vec![self.pane_check("settings.list.show_columns", |o| &mut o.column_header, cx)];
        for (remote, key) in [
            (false, "settings.list.cols_local"),
            (true, "settings.list.cols_remote"),
        ] {
            let settings = self.columns();
            let names = if remote {
                &settings.remote
            } else {
                &settings.local
            }
            .fields
            .iter()
            .filter(|c| c.visible)
            .map(|c| itinavis_files_ui::column_title(&c.id))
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
            "settings.style.title",
            Button::new("settings.style.title")
                .label(label("settings.style.title"))
                .on_click(cx.listener(|p, _, win, cx| p.style_dialog(win, cx))),
        ));
        rows
    }

    fn apply_then(&mut self, win: &mut Window, cx: &mut Context<Self>, action: Item) {
        self.apply_and_open(win, cx, move |w, win, cx| w.perform(action, win, cx));
    }

    fn apply_and_open(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
        open: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) {
        if !self.apply(win, cx) {
            return;
        }
        let owner = self.owner.clone();
        win.close_dialog(cx);
        win.defer(cx, move |win, cx| {
            let _ = owner.update(cx, |w, cx| open(w, win, cx));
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
                .hint("settings.apply_before_dialog", cx)
            })
            .collect()
    }
    pub(super) fn server_page(&self, cx: &Context<Self>) -> Vec<Field> {
        let mut fields = vec![
            Field::new(
                "ssh.defaults.user",
                Input::new(&self.default_ssh_user)
                    .id("ssh.defaults.user")
                    .aria_label(label("ssh.defaults.user"))
                    .cleanable(true),
            )
            .labelled(),
            Field::new(
                "ssh.defaults.key",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(&self.default_ssh_key)
                                .id("ssh.defaults.key")
                                .aria_label(label("ssh.defaults.key"))
                                .cleanable(true),
                        ),
                    )
                    .child(
                        Button::new("ssh-defaults-browse")
                            .label(label("ssh.credentials.pick_key"))
                            .on_click(cx.listener(|form, _, win, cx| {
                                remote::pick_ssh_key(&form.default_ssh_key, win, cx)
                            })),
                    ),
            )
            .labelled()
            .hint("ssh.defaults.hint", cx),
        ];
        fields.extend(self.destinations(&[Item::Servers, Item::Sidebar], cx));
        fields
    }
    pub(super) fn import_page(&self, cx: &Context<Self>) -> Vec<Field> {
        use crate::assets::IconName;
        let button = |item: Item, title: &'static str| {
            Button::new(("pref-action", item as usize))
                .small()
                .icon(if item == Item::Undo {
                    IconName::Undo2
                } else {
                    IconName::FileInput
                })
                .label(label(title))
                .disabled(!item.available())
                .on_click(cx.listener(move |form, _, win, cx| form.apply_then(win, cx, item)))
        };
        vec![
            Field::new(
                "settings.import.panels",
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("import-ini")
                            .small()
                            .icon(IconName::FileInput)
                            .label(label("settings.import.read_ini"))
                            .on_click(cx.listener(|form, _, win, cx| {
                                form.apply_and_open(win, cx, Workspace::import_dialog)
                            })),
                    )
                    .child(button(Item::Undo, "import.undo")),
            )
            .labelled(),
            Field::new(
                "settings.import.connections",
                div()
                    .flex()
                    .child(button(Item::ImportXml, "legacy.xml.title")),
            )
            .labelled(),
            Field::new(
                "settings.import.saved_sessions",
                div().flex().child(
                    Button::new("import-sessions-toml")
                        .small()
                        .icon(IconName::FileInput)
                        .label(label("legacy.pick"))
                        .on_click(cx.listener(|form, _, win, cx| {
                            form.apply_and_open(win, cx, Workspace::import_server_toml)
                        })),
                ),
            )
            .labelled()
            .hint("settings.apply_before_dialog", cx),
        ]
    }
}
