use super::*;
use gpui_kit::component::{menu::PopupMenu, tooltip::Tooltip};

#[derive(Clone, Copy)]
struct Resize(EntityId, usize);
struct Move(EntityId, usize);
struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .when(!self.0.is_empty(), |d| {
                d.px_2()
                    .py_1()
                    .border_1()
                    .border_color(cx.theme().list_active_border)
            })
            .text_sm()
            .child(self.0.clone())
    }
}

impl FilePane {
    pub(super) fn header_cell(
        &self,
        ix: usize,
        field: &Column,
        width: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let title = field.title();
        let name = title.clone();
        let key = field.id.clone();
        let classic = self.design() == FileDesign::Classic;
        let sortable = content::split(&key).is_none();
        let sort = self
            .set()
            .sort
            .iter()
            .enumerate()
            .find(|(_, s)| s.id == field.id);
        let arrow = sort.map(|(i, s)| {
            if !classic && self.set().sort.len() == 1 {
                let icon = if s.descending {
                    assets::IconName::ChevronDown
                } else {
                    assets::IconName::ChevronUp
                };
                return Icon::new(icon).small().into_any_element();
            }
            let arrow = if s.descending { "↓" } else { "↑" };
            if self.set().sort.len() > 1 {
                format!("{arrow}{}", i + 1)
            } else {
                arrow.to_owned()
            }
            .into_any_element()
        });
        let owner = cx.weak_entity();
        let id = cx.entity_id();
        let pinned = self.set().pin_name && ix == 0;
        let hover = cx.theme().list_hover;
        div()
            .id(("column", ix))
            .test_support()
            .role(Role::ColumnHeader)
            .aria_label(title.clone())
            .w(width)
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .child(
                div()
                    .id(SharedString::from(key.clone()))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .pl_1()
                    .truncate()
                    .when(classic && sortable, |d| d.cursor_pointer())
                    .when(!classic && sort.is_some(), |d| {
                        d.font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                    })
                    .when(!classic && field.id == "name", |d| d.pl_2())
                    .map(|d| itinavis_ui_components::motion::hover_fill(d, Some(hover)))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .when(!classic && field.id == "size", |d| d.text_right())
                            .child(title.clone()),
                    )
                    .when_some(arrow, |d, s| d.child(s))
                    .tooltip(move |win, cx| {
                        let text = if sortable {
                            format!("{title} · {}", label("columns.editor.sort_hint"))
                        } else {
                            title.clone()
                        };
                        Tooltip::new(text).build(win, cx)
                    })
                    .when(sortable, |d| {
                        d.on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                            cx.emit(PaneEvent::Activate);
                            pane.sort_column(&key, event.modifiers().shift, cx);
                        }))
                    })
                    .when(!pinned, |d| {
                        d.on_drag(Move(id, ix), move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.new(|_| DragLabel(name.clone()))
                        })
                        .drag_over::<Move>(|d, _, _, cx| d.bg(cx.theme().list_active))
                        .on_drop(cx.listener(
                            move |pane, from: &Move, _, cx| {
                                if from.0 == cx.entity_id() {
                                    pane.set_mut().move_field(from.1, ix);
                                    pane.commit_columns(cx);
                                }
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .id(("resize-field", ix))
                    .test_support()
                    .w_2()
                    .flex_none()
                    .h_full()
                    .cursor_col_resize()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(
                        div()
                            .w(px(1.))
                            .bg(cx.theme().border)
                            .map(|line| if classic { line.h_full() } else { line.h_4() }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |pane, e: &MouseDownEvent, win, cx| {
                            cx.stop_propagation();
                            if e.click_count == 2 {
                                pane.fit_column(Some(ix), win, cx);
                                pane.table.resize = None;
                            } else {
                                pane.table.resize = Some((ix, e.position.x, width));
                            }
                        }),
                    )
                    .on_drag(Resize(id, ix), |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| DragLabel(String::new()))
                    })
                    .on_drag_move(cx.listener(move |pane, e: &DragMoveEvent<Resize>, _, cx| {
                        if let Some((col, x, w)) = pane.table.resize
                            && col == ix
                            && e.drag(cx).0 == cx.entity_id()
                            && e.drag(cx).1 == ix
                        {
                            // Keep earlier dividers stationary while the mouse
                            // moves. Fields to the right can still grow or shrink.
                            let widths = pane.table.widths.borrow().clone();
                            let fields = &mut pane.set_mut().fields;
                            for (field, width) in fields.iter_mut().zip(widths).take(ix) {
                                if width > px(0.)
                                    && field.weight() > 0.
                                    && width != px(f32::from(field.width))
                                {
                                    field.width = (f32::from(width).round() as u16).min(1600);
                                }
                            }
                            if let Some(field) = fields.get_mut(ix) {
                                field.width = (f32::from(w + e.event.position.x - x).round()
                                    as u16)
                                    .clamp(field.minimum(), 1600);
                            }
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|pane, _, _, cx| pane.finish_resize(cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|pane, _, _, cx| pane.finish_resize(cx)),
                    ),
            )
            .context_menu(move |menu, _, cx| {
                let Some(entity) = owner.upgrade() else {
                    return menu;
                };
                let fit = owner.clone();
                let menu = menu
                    .item(
                        PopupMenuItem::new(label("columns.editor.fit_one")).on_click(
                            move |_, win, cx| {
                                let _ = fit.update(cx, |p, cx| p.fit_column(Some(ix), win, cx));
                            },
                        ),
                    )
                    .separator();
                entity.read(cx).column_menu(menu, owner.clone())
            })
            .into_any_element()
    }

    fn finish_resize(&mut self, cx: &mut Context<Self>) {
        if self.table.resize.take().is_some() {
            self.commit_columns(cx);
        }
    }

    pub(super) fn column_menu(
        &self,
        mut menu: PopupMenu,
        owner: WeakEntity<FilePane>,
    ) -> PopupMenu {
        let editor = owner.clone();
        let brief = owner.clone();
        let fit = owner.clone();
        let pin = owner.clone();
        menu = menu
            .scrollable(true)
            .item(
                PopupMenuItem::new(label("columns.editor.title")).on_click(move |_, win, cx| {
                    let _ = editor.update(cx, |p, cx| p.edit_columns(win, cx));
                }),
            )
            .item(
                PopupMenuItem::new(label("columns.editor.brief"))
                    .checked(self.brief())
                    .on_click(move |_, _, cx| {
                        let _ = brief.update(cx, FilePane::toggle_brief);
                    }),
            )
            .item(
                PopupMenuItem::new(label("columns.editor.fit")).on_click(move |_, win, cx| {
                    let _ = fit.update(cx, |p, cx| p.fit_column(None, win, cx));
                }),
            )
            .item(
                PopupMenuItem::new(label("columns.editor.pin"))
                    .checked(self.set().pin_name)
                    .on_click(move |_, _, cx| {
                        let _ = pin.update(cx, |p, cx| {
                            let set = p.set_mut();
                            set.pin_name = !set.pin_name;
                            set.normalize();
                            p.commit_columns(cx);
                        });
                    }),
            )
            .separator();
        for field in &self.set().fields {
            let key = field.id.clone();
            let owner = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(field.title())
                    .checked(field.visible)
                    .disabled(key == "name" || (!field.visible && !self.set().can_show(&key)))
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            if let Some(field) = p.set_mut().fields.iter_mut().find(|f| f.id == key)
                            {
                                field.visible = !field.visible;
                                p.commit_columns(cx);
                            }
                        });
                    }),
            );
        }
        if !self.columns.named.is_empty() {
            menu = menu.separator().label(label("columns.editor.sets"));
        }
        for key in self.columns.named.keys() {
            let owner = owner.clone();
            let name = key.clone();
            menu = menu.item(PopupMenuItem::new(key.clone()).on_click(move |_, _, cx| {
                let _ = owner.update(cx, |p, cx| {
                    if let Some(mut set) = p.columns.named.get(&name).cloned() {
                        set.normalize();
                        *p.set_mut() = set;
                        p.reorder(cx);
                        p.commit_columns(cx);
                    }
                });
            }));
        }
        menu
    }

    fn fit_column(&mut self, field: Option<usize>, window: &Window, cx: &mut Context<Self>) {
        let mut set = self.set().clone();
        let mut text = window.text_style();
        if let Some(f) = &self.columns.font_family {
            text.font_family = f.clone().into();
        }
        if let Some(w) = self.columns.font_weight {
            text.font_weight = FontWeight(f32::from(w.clamp(100, 900)));
        }
        let size = self
            .columns
            .font_size
            .map_or(window.rem_size() * 0.875, |v| px(f32::from(v.clamp(8, 48))));
        let measure = |value: &str| {
            let value: SharedString = value.replace(['\r', '\n'], " ").into();
            let run = text.to_run(value.len());
            f32::from(
                window
                    .text_system()
                    .shape_line(value, size, &[run], None)
                    .width,
            )
        };
        for (ix, column) in set.fields.iter_mut().enumerate() {
            if field.is_some_and(|f| f != ix) || !column.visible {
                continue;
            }
            let mut max = measure(&column.title()) + 32.;
            // Bound synchronous text shaping. Also include the longest encoded
            // path in this directory so an isolated long name is not skipped.
            let step = self.entries.len().div_ceil(512).max(1);
            let longest = if step > 1 && column.id == "name" {
                self.entries.iter().max_by_key(|e| e.path.as_os_str().len())
            } else {
                None
            };
            for item in self
                .entries
                .iter()
                .step_by(step)
                .chain(self.current())
                .chain(longest)
            {
                let value = if column.id == "name" {
                    self.entry_name(&item.path, item.kind == Kind::Folder)
                        .to_string()
                } else {
                    self.column_value(item, &column.id)
                        .unwrap_or_else(|| label("columns.none"))
                };
                let gutter = if column.id == "name" { 48. } else { 14. };
                max = max.max(measure(&value) + gutter);
            }
            column.width = (max.ceil() as u16).clamp(column.minimum(), 800);
            if column.id == "name" && set.brief {
                set.brief_width = column.width;
            }
        }
        *self.set_mut() = set;
        self.commit_columns(cx);
    }
}
