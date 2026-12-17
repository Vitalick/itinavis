use super::*;
use gpui_kit::component::{
    WindowExt,
    checkbox::Checkbox,
    input::{Input, InputState},
    scroll::ScrollableElement,
};
use itinavis_ui_components::DropdownMenu;

/// Edit a draft. The callback runs only after an explicit confirmation.
pub fn edit_column_settings(
    mut settings: ColumnSettings,
    remote: bool,
    window: &mut Window,
    cx: &mut App,
    apply: impl Fn(ColumnSettings, &mut App) + 'static,
) {
    settings.local.normalize();
    settings.remote.normalize();
    let name = cx.new(|cx| InputState::new(window, cx));
    let form = cx.new(|_| Editor {
        settings,
        remote,
        name,
        catalog: Catalog::Idle,
    });
    let apply = std::rc::Rc::new(apply);
    window.open_alert_dialog(cx, move |dialog, win, _| {
        let apply = apply.clone();
        let form = form.clone();
        dialog
            .confirm()
            .width((win.viewport_size().width - win.rem_size() * 2.).min(win.rem_size() * 42.))
            .footer(itinavis_ui_components::DialogButtons::new(
                label("common.apply"),
                label("common.cancel"),
            ))
            .title(label("columns.editor.title"))
            .child(form.clone())
            .on_ok(move |_, _, cx| {
                let settings = form.read(cx).settings.clone();
                apply(settings, cx);
                true
            })
    });
}

impl FilePane {
    pub fn edit_columns(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        edit_column_settings(
            self.columns.clone(),
            self.folder.source.is_remote(),
            win,
            cx,
            move |settings, cx| {
                let _ = owner.update(cx, |pane, cx| {
                    pane.set_columns(settings, cx);
                    pane.commit_columns(cx);
                });
            },
        );
    }
}

struct Editor {
    settings: ColumnSettings,
    remote: bool,
    name: Entity<InputState>,
    catalog: Catalog,
}

enum Catalog {
    Idle,
    Loading,
    Fields(String, Arc<Vec<String>>),
    Error(String),
}

impl Editor {
    fn set(&self) -> &ColumnSet {
        if self.remote {
            &self.settings.remote
        } else {
            &self.settings.local
        }
    }
    fn set_mut(&mut self) -> &mut ColumnSet {
        if self.remote {
            &mut self.settings.remote
        } else {
            &mut self.settings.local
        }
    }

    fn width(&self, ix: Option<usize>, value: u16, cx: &Context<Self>) -> Div {
        let button = |increase: bool| {
            let key = if increase {
                "columns.editor.wider"
            } else {
                "columns.editor.narrower"
            };
            Button::new((key, ix.unwrap_or(usize::MAX)))
                .small()
                .ghost()
                .accessibility_label(label(key))
                .tooltip(label(key))
                .icon(if increase {
                    assets::IconName::Plus
                } else {
                    assets::IconName::Minus
                })
                .on_click(cx.listener(move |editor, _, _, cx| {
                    let set = editor.set_mut();
                    let change = if increase { 8 } else { -8 };
                    if let Some(ix) = ix {
                        if let Some(field) = set.fields.get_mut(ix) {
                            field.width = field
                                .width
                                .saturating_add_signed(change)
                                .clamp(field.minimum(), 1600);
                        }
                    } else {
                        set.brief_width = set
                            .brief_width
                            .saturating_add_signed(change)
                            .clamp(80, 1200);
                    }
                    cx.notify();
                }))
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(button(false))
            .child(div().w_10().text_center().child(value.to_string()))
            .child(button(true))
    }

    fn field(&self, ix: usize, f: &Column, cx: &Context<Self>) -> Div {
        let set = self.set();
        let min = usize::from(set.pin_name);
        let order = |up: bool| {
            let key = if up {
                "columns.editor.earlier"
            } else {
                "columns.editor.later"
            };
            let target = if up { ix.saturating_sub(1) } else { ix + 1 };
            Button::new((key, ix))
                .small()
                .ghost()
                .disabled(ix < min || target < min || target == ix || target >= set.fields.len())
                .icon(if up {
                    assets::IconName::ArrowUp
                } else {
                    assets::IconName::ArrowDown
                })
                .accessibility_label(label(key))
                .tooltip(label(key))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.set_mut().move_field(ix, target);
                    cx.notify();
                }))
        };
        let direction = set
            .sort
            .iter()
            .enumerate()
            .find(|(_, s)| s.id == f.id)
            .map(|(i, key)| format!("{} {}", i + 1, if key.descending { "↓" } else { "↑" }))
            .unwrap_or_else(|| "↕".into());
        let id = f.id.clone();
        div()
            .flex()
            .items_center()
            .gap_1()
            .h_8()
            .flex_shrink_0()
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Checkbox::new(("field-visible", ix))
                        .label(f.title())
                        .checked(f.visible)
                        .disabled(f.id == "name" || (!f.visible && !set.can_show(&f.id)))
                        .on_click(cx.listener(move |editor, value: &bool, _, cx| {
                            if let Some(f) = editor.set_mut().fields.get_mut(ix) {
                                f.visible = *value;
                            }
                            cx.notify();
                        })),
                ),
            )
            .child(
                Button::new(("field-sort", ix))
                    .small()
                    .ghost()
                    .disabled(content::split(&f.id).is_some())
                    .w_12()
                    .label(direction)
                    .tooltip(label("columns.editor.sort_hint"))
                    .on_click(cx.listener(move |editor, e: &ClickEvent, _, cx| {
                        editor.set_mut().change_sort(&id, e.modifiers().shift);
                        cx.notify();
                    })),
            )
            .child(order(true))
            .child(order(false))
            .child(self.width(Some(ix), f.width, cx))
    }

    fn preview(&self, cx: &App) -> Div {
        let set = self.set();
        let mut sample = Entry::posix("Report.txt".into(), Kind::File, Some(14060));
        sample.metadata.modified = Some(std::time::UNIX_EPOCH + Duration::from_secs(1700000000));
        sample.metadata.attributes = Some(0x20);
        sample.metadata.permissions = Some(0o644);
        sample.metadata.uid = Some(1000);
        sample.metadata.gid = Some(100);
        let row = div()
            .flex()
            .items_center()
            .h_12()
            .w_full()
            .overflow_x_scrollbar();
        let preview = if set.brief {
            row.children(["Report.txt", "Отчёт.csv", "Summer.jpg"].map(|v| {
                div()
                    .w(px(f32::from(set.brief_width)))
                    .flex_none()
                    .px_2()
                    .truncate()
                    .child(v)
            }))
        } else {
            row.children(set.fields.iter().filter(|f| f.visible).map(|field| {
                div()
                    .flex_none()
                    .px_1()
                    .w(px(f32::from(field.width)))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(field.title()),
                    )
                    .child(
                        div().truncate().child(
                            values::value(&sample, &field.id, false)
                                .unwrap_or_else(|| label("columns.none")),
                        ),
                    )
            }))
        };
        div().bg(cx.theme().muted).rounded_md().child(preview)
    }

    fn presets(&self, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let names = self.settings.named.keys().cloned().collect::<Vec<_>>();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().text_xs().child(label("columns.editor.set_name")))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.name)
                        .id("preset-name")
                        .aria_label(label("columns.editor.set_name")),
                ),
            )
            .child(
                Button::new("preset-load")
                    .small()
                    .dropdown_caret(true)
                    .label(label("columns.editor.sets"))
                    .disabled(names.is_empty())
                    .dropdown_menu(move |mut menu, _, _| {
                        for name in &names {
                            let name = name.clone();
                            let owner = owner.clone();
                            menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                                move |_, win, cx| {
                                    let _ = owner.update(cx, |editor, cx| {
                                        if let Some(mut set) =
                                            editor.settings.named.get(&name).cloned()
                                        {
                                            set.normalize();
                                            *editor.set_mut() = set;
                                            editor.name.update(cx, |input, cx| {
                                                input.set_value(name.clone(), win, cx)
                                            });
                                            cx.notify();
                                        }
                                    });
                                },
                            ));
                        }
                        menu.scrollable(true)
                    }),
            )
            .child(
                Button::new("preset-save")
                    .small()
                    .label(label("columns.editor.save"))
                    .on_click(cx.listener(|editor, _, _, cx| {
                        let name = editor.name.read(cx).value().trim().to_owned();
                        if !name.is_empty() {
                            editor.settings.named.insert(name, editor.set().clone());
                            cx.notify();
                        }
                    })),
            )
            .child(
                Button::new("preset-remove")
                    .small()
                    .ghost()
                    .icon(assets::IconName::Trash)
                    .tooltip(label("columns.editor.remove"))
                    .accessibility_label(label("columns.editor.remove"))
                    .on_click(cx.listener(|editor, _, win, cx| {
                        let name = editor.name.read(cx).value();
                        if editor.settings.named.remove(name.trim()).is_some() {
                            editor
                                .name
                                .update(cx, |input, cx| input.set_value("", win, cx));
                            cx.notify();
                        }
                    })),
            )
    }

    fn choose_provider(&mut self, addon: &'static itinavis_plugins::Addon, cx: &mut Context<Self>) {
        self.catalog = Catalog::Loading;
        cx.notify();
        let job = cx.background_spawn(async move { content::discover(addon) });
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |editor, cx| {
                editor.catalog = match result {
                    Ok(fields) if !fields.is_empty() => {
                        Catalog::Fields(addon.title.clone(), Arc::new(fields))
                    }
                    Ok(_) => Catalog::Error(label("columns.none")),
                    Err(_) => Catalog::Error(label("plugins.addon_error")),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn provider_buttons(&self, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let row = div().flex().min_w_0().items_center().gap_1().child(
            Button::new("wdx-provider")
                .small()
                .label("WDX")
                .dropdown_caret(true)
                .disabled(matches!(self.catalog, Catalog::Loading))
                .loading(matches!(self.catalog, Catalog::Loading))
                .dropdown_menu(move |mut menu, _, _| {
                    for addon in content::providers() {
                        let owner = owner.clone();
                        menu = menu.item(PopupMenuItem::new(addon.title.clone()).on_click(
                            move |_, _, cx| {
                                let _ = owner
                                    .update(cx, |editor, cx| editor.choose_provider(addon, cx));
                            },
                        ));
                    }
                    menu.scrollable(true)
                }),
        );
        match &self.catalog {
            Catalog::Idle | Catalog::Loading => row,
            Catalog::Error(message) => row.child(div().truncate().child(message.clone())),
            Catalog::Fields(title, fields) => {
                let owner = cx.weak_entity();
                let fields = fields.clone();
                row.child(
                    Button::new("wdx-field")
                        .small()
                        .icon(assets::IconName::Plus)
                        .label(title.trim_start_matches("WDX · ").to_owned())
                        .dropdown_menu(move |mut menu, _, cx| {
                            let Some(editor) = owner.upgrade() else {
                                return menu;
                            };
                            let set = &editor.read(cx).settings.local;
                            for id in fields.iter() {
                                let Some((_, name)) = content::split(id) else {
                                    continue;
                                };
                                let checked = set.fields.iter().any(|f| f.id == *id && f.visible);
                                let owner = owner.clone();
                                let id = id.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(name.replace('.', " · "))
                                        .checked(checked)
                                        .disabled(!checked && !set.can_show(&id))
                                        .on_click(move |_, _, cx| {
                                            let _ = owner.update(cx, |editor, cx| {
                                                editor.settings.local.toggle_provider_field(&id);
                                                cx.notify();
                                            });
                                        }),
                                );
                            }
                            menu.scrollable(true)
                        }),
                )
            }
        }
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let set = self.set();
        let height = (window.viewport_size().height - window.rem_size() * 22.)
            .clamp(window.rem_size() * 4., window.rem_size() * 16.);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(
                        [
                            ("columns.editor.local", false),
                            ("columns.editor.remote", true),
                        ]
                        .map(|(key, remote)| {
                            Button::new(key)
                                .small()
                                .ghost()
                                .label(label(key))
                                .toggled(self.remote == remote)
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.remote = remote;
                                    cx.notify();
                                }))
                        }),
                    )
                    .child(div().flex_1())
                    .when(!self.remote && content::providers().next().is_some(), |d| {
                        d.child(self.provider_buttons(cx))
                    })
                    .child(
                        Button::new("reset-columns")
                            .small()
                            .ghost()
                            .label(label("columns.editor.reset"))
                            .on_click(cx.listener(|editor, _, _, cx| {
                                *editor.set_mut() = ColumnSet::new(editor.remote);
                                cx.notify();
                            })),
                    ),
            )
            .child(self.presets(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Checkbox::new("pin-name")
                            .label(label("columns.editor.pin"))
                            .checked(set.pin_name)
                            .on_click(cx.listener(|editor, value: &bool, _, cx| {
                                let set = editor.set_mut();
                                set.pin_name = *value;
                                set.normalize();
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Checkbox::new("brief")
                            .label(label("columns.editor.brief"))
                            .checked(set.brief)
                            .on_click(cx.listener(|editor, value: &bool, _, cx| {
                                editor.set_mut().layout = FileLayout::List;
                                editor.set_mut().brief = *value;
                                cx.notify();
                            })),
                    )
                    .child(self.width(None, set.brief_width, cx)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("columns.editor.sort_hint")),
            )
            .child(
                div()
                    .h(height)
                    .flex()
                    .flex_col()
                    .pr_4()
                    .overflow_y_scrollbar()
                    .children(
                        set.fields
                            .iter()
                            .enumerate()
                            .map(|(ix, f)| self.field(ix, f, cx)),
                    ),
            )
            .child(self.preview(cx))
    }
}
