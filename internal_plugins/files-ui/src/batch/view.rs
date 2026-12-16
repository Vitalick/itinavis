use super::*;
use gpui_kit::component::{Selectable, scroll::ScrollableElement, tooltip::Tooltip};

fn row() -> Div {
    div().flex().min_w_0().items_center().gap_1()
}
fn stack() -> Div {
    div().flex().flex_col().min_w_0().gap_1()
}
fn caption(key: &str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(label(key))
}

const TOKENS: &[(&str, &str)] = &[
    ("[P]", "batch_parent"),
    ("[G]", "batch_grand"),
    ("[A]", "batch_full"),
    ("[E]", "batch_ext"),
    ("[d]", "batch_date"),
    ("[t]", "batch_time"),
    ("[S]", "size"),
    ("[U]", "batch_upper"),
    ("[L]", "batch_lower"),
    ("[F]", "batch_title_case"),
    ("[f]", "batch_title_short"),
    ("[n]", "batch_original"),
    ("[%USERNAME%]", "batch_user"),
    ("[[]", "batch_open_bracket"),
    ("[]]", "batch_close_bracket"),
    ("[!]", "batch_folders"),
];
const RANGES: &[(&str, &str)] = &[
    ("[N1-3]", "batch_name"),
    ("[E1-3]", "batch_ext"),
    ("[P1-3]", "batch_parent"),
    ("[G1-3]", "batch_grand"),
    ("[A1-3]", "batch_full"),
    ("[1-3]", "prop_path"),
    ("[N-3-]", "batch_last"),
];
const CASES: [&str; 6] = [
    "batch_original",
    "batch_lower",
    "batch_upper",
    "batch_sentence",
    "batch_title_case",
    "batch_title_short",
];

impl Batch {
    pub(super) fn input(&self, index: usize) -> impl IntoElement + use<> {
        Input::new(&self.inputs[index])
            .small()
            .id(INPUTS[index])
            .aria_label(label(INPUTS[index]))
            .cleanable(index < 4)
            .disabled(self.busy)
    }

    fn field(&self, index: usize) -> Div {
        let field = self.inputs[index].clone();
        let mut line = row()
            .flex_shrink_0()
            .w_full()
            .child(div().min_w_0().flex_1().child(self.input(index)));
        if index < 4 && !self.history[index].is_empty() {
            let history = self.history[index].clone();
            line = line.child(
                Button::new(("batch-history", index))
                    .small()
                    .compact()
                    .ghost()
                    .icon(assets::IconName::ChevronDown)
                    .tooltip(label("batch_recent"))
                    .disabled(self.busy)
                    .dropdown_menu(move |mut menu, _, _| {
                        for value in &history {
                            let field = field.clone();
                            let value = value.clone();
                            menu = menu.item(PopupMenuItem::new(value.clone()).on_click(
                                move |_, win, cx| {
                                    field.update(cx, |field, cx| {
                                        field.set_value(value.clone(), win, cx);
                                        field.focus(win, cx);
                                    });
                                },
                            ));
                        }
                        menu.scrollable(true)
                    }),
            );
        }
        line
    }

    fn insert(field: &Entity<InputState>, token: &str, win: &mut Window, cx: &mut App) {
        field.update(cx, |state, cx| {
            let pos = state.selected_range().start;
            state.replace(token, win, cx);
            state.focus(win, cx);
            if let Some(offset) = token.find("1-3") {
                let start = pos + offset;
                state.set_selected_range(start..start + 3, cx);
            }
        });
    }

    fn token(&self, index: usize, text: &'static str, tip: &'static str) -> Button {
        let field = self.inputs[index].clone();
        Button::new((text, index))
            .small()
            .compact()
            .disabled(self.busy)
            .label(text)
            .tooltip(label(tip))
            .on_click(move |_, win, cx| Self::insert(&field, text, win, cx))
    }

    fn token_menu(
        &self,
        key: &'static str,
        items: &'static [(&'static str, &'static str)],
        target: usize,
    ) -> impl IntoElement + use<> {
        let field = self.inputs[target].clone();
        Button::new(key)
            .small()
            .compact()
            .label(label(key))
            .icon(assets::IconName::ChevronDown)
            .disabled(self.busy)
            .dropdown_menu(move |mut menu, _, _| {
                for &(token, tip) in items {
                    let field = field.clone();
                    menu = menu.item(
                        PopupMenuItem::new(format!("{token}   {}", label(tip)))
                            .on_click(move |_, win, cx| Self::insert(&field, token, win, cx)),
                    );
                }
                menu.scrollable(true)
            })
    }

    fn properties(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        Button::new("batch-properties")
            .small()
            .compact()
            .label(label("batch_plugin"))
            .disabled(self.busy || self.properties.is_empty())
            .icon(assets::IconName::ChevronDown)
            .dropdown_menu(move |mut menu, _, cx| {
                if let Some(view) = owner.upgrade() {
                    let state = view.read(cx);
                    for (field, title) in &state.properties {
                        let token = format!("[={field}]");
                        let input = state.inputs[0].clone();
                        menu = menu.item(
                            PopupMenuItem::new(format!("{title}   {token}"))
                                .on_click(move |_, win, cx| Self::insert(&input, &token, win, cx)),
                        );
                    }
                }
                menu.scrollable(true)
            })
    }

    fn case_picker(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let case = self.pattern.masks.case;
        let owner = cx.weak_entity();
        Button::new("batch-case")
            .small()
            .compact()
            .disabled(self.busy)
            .label(label(CASES.get(case).unwrap_or(&CASES[0])))
            .icon(assets::IconName::ChevronDown)
            .tooltip(label("batch_casing"))
            .dropdown_menu(move |mut menu, _, _| {
                for (i, key) in CASES.iter().enumerate() {
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(label(key)).checked(i == case).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                s.pattern.masks.case = i;
                                s.manual = None;
                                s.recalculate(cx);
                            });
                        },
                    ));
                }
                menu
            })
    }

    fn toggle(
        &self,
        id: &'static str,
        checked: bool,
        update: fn(&mut Pattern),
        cx: &Context<Self>,
    ) -> Checkbox {
        Checkbox::new(id)
            .small()
            .label(label(id))
            .checked(checked)
            .disabled(self.busy || id == "batch_substitute" && !self.pattern.search.regex)
            .on_click(cx.listener(move |s, _: &bool, _, cx| {
                update(&mut s.pattern);
                s.manual = None;
                s.recalculate(cx);
            }))
    }

    fn controls(&self, cx: &Context<Self>) -> Div {
        let mask = stack()
            .flex_grow(1.)
            .flex_basis(px(435.))
            .child(
                row()
                    .child(
                        stack()
                            .flex_1()
                            .child(caption("batch_name", cx))
                            .child(self.field(0)),
                    )
                    .child(
                        stack()
                            .w(px(144.))
                            .child(caption("batch_ext", cx))
                            .child(self.field(1)),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(self.token(0, "[N]", "batch_name"))
                    .child(self.token(0, "[C]", "batch_counter"))
                    .child(self.token(0, "[YMD]", "batch_date"))
                    .child(self.token(0, "[hms]", "batch_time"))
                    .child(self.token_menu("batch_tokens", TOKENS, 0))
                    .child(self.token_menu("batch_range", RANGES, 0))
                    .child(self.properties(cx)),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(caption("batch_ext", cx))
                    .child(self.token(1, "[E]", "batch_ext"))
                    .child(self.token(1, "[E1-3]", "batch_range"))
                    .child(self.token(1, "[C]", "batch_counter"))
                    .child(div().flex_1())
                    .child(self.case_picker(cx)),
            );
        let query = &self.pattern.search;
        let search = stack()
            .flex_grow(1.)
            .flex_basis(px(400.))
            .child(
                row()
                    .child(
                        stack()
                            .flex_1()
                            .child(caption("batch_find", cx))
                            .child(self.field(2)),
                    )
                    .child(
                        stack()
                            .flex_1()
                            .child(caption("batch_replace", cx))
                            .child(self.field(3)),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(self.toggle(
                        "search_case",
                        query.case_sensitive,
                        |p| p.search.case_sensitive ^= true,
                        cx,
                    ))
                    .child(self.toggle("batch_first", query.first, |p| p.search.first ^= true, cx))
                    .child(self.toggle(
                        "batch_with_ext",
                        self.pattern.masks.include_extension,
                        |p| p.masks.include_extension ^= true,
                        cx,
                    )),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(self.toggle(
                        "search_name_regex",
                        query.regex,
                        |p| {
                            p.search.regex ^= true;
                            p.search.substitute = false;
                        },
                        cx,
                    ))
                    .child(self.toggle(
                        "batch_substitute",
                        query.substitute,
                        |p| p.search.substitute ^= true,
                        cx,
                    )),
            );
        let counter = stack()
            .flex_basis(px(220.))
            .flex_grow(1.)
            .child(row().children((4..7).map(|i| {
                stack()
                    .flex_1()
                    .child(caption(INPUTS[i], cx))
                    .child(self.field(i))
            })))
            .child(
                row().flex_wrap().child(self.list_button(cx)).child(
                    Button::new("batch-presets")
                        .small()
                        .compact()
                        .selected(self.show_presets)
                        .label(format!("F2  {}", label("batch_templates")))
                        .on_click(cx.listener(|s, _, _, cx| s.presets_toggle(cx))),
                ),
            );
        row()
            .items_start()
            .flex_wrap()
            .gap_3()
            .child(mask)
            .child(search)
            .child(counter)
    }

    fn presets_toggle(&mut self, cx: &mut Context<Self>) {
        self.show_presets ^= true;
        if self.show_presets {
            self.sync_presets(None, cx)
        }
        cx.notify();
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let origin = self.pane.clone();
        let (icon, tip) = if self.expanded {
            (IconName::WindowRestore, "job_restore")
        } else {
            (IconName::WindowMaximize, "job_expand")
        };
        row()
            .flex_shrink_0()
            .child(
                Button::new("batch-source")
                    .small()
                    .ghost()
                    .icon(assets::IconName::ArrowLeft)
                    .tooltip(label("space_origin"))
                    .disabled(origin.upgrade().is_none())
                    .on_click(move |_, _, cx| {
                        let _ = origin.update(cx, |_, cx| cx.emit(PaneEvent::Reveal));
                    }),
            )
            .when(self.folder.source.is_elevated(), |d| {
                d.child(div().text_color(cx.theme().danger).child("SUDO"))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(self.summary()),
            )
            .child(
                Button::new("batch-reset")
                    .small()
                    .ghost()
                    .label(label("batch_reset"))
                    .disabled(self.busy)
                    .on_click(
                        cx.listener(|s, _, win, cx| s.set_pattern(Pattern::default(), win, cx)),
                    ),
            )
            .child(
                Button::new("batch-help")
                    .small()
                    .ghost()
                    .label("?")
                    .tooltip(label("batch_help_title"))
                    .selected(self.show_help)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.show_help ^= true;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("batch-expand")
                    .small()
                    .ghost()
                    .icon(icon)
                    .tooltip(label(tip))
                    .on_click(cx.listener(|s, _, _, cx| s.expand(cx))),
            )
    }

    fn sort(&mut self, col: usize, cx: &mut Context<Self>) {
        if self.pending || self.busy || self.items.len() != self.preview.names.len() {
            return;
        }
        let descending = self.sorted == Some((col, false));
        let mut order: Vec<_> = (0..self.items.len()).collect();
        order.sort_by_cached_key(|&i| {
            let item = &self.items[i];
            let key = match col {
                0 => filename(item),
                1 => columns::listing_value(item, "extension", true).unwrap_or_default(),
                2 => self.preview.names[i].clone(),
                _ => String::new(),
            };
            (
                if col == 3 { item.size } else { None },
                if col == 4 {
                    item.metadata.modified
                } else {
                    None
                },
                key.to_lowercase(),
                filename(item),
            )
        });
        if descending {
            order.reverse();
        }
        self.items = Arc::new(order.iter().map(|&i| self.items[i].clone()).collect());
        if let Some(names) = &mut self.manual {
            *names = order.iter().map(|&i| names[i].clone()).collect();
        }
        self.sorted = Some((col, descending));
        self.recalculate(cx);
    }
    fn table(&self, cx: &Context<Self>) -> Div {
        let headings = [
            "batch_old",
            "field_extension",
            "batch_new",
            "size",
            "batch_date",
            "prop_path",
        ];
        let cell = |col| match col {
            0 | 2 | 5 => div().flex_1().min_w_0().truncate(),
            1 => div().w(px(58.)).truncate(),
            3 => div().w_20().truncate().text_right(),
            _ => div().w_32().truncate(),
        };
        let head = row()
            .px_2()
            .bg(cx.theme().muted)
            .h_7()
            .flex_shrink_0()
            .children(headings.into_iter().enumerate().map(|(i, key)| {
                let arrow = match self.sorted {
                    Some((c, true)) if c == i => " ↓",
                    Some((c, false)) if c == i => " ↑",
                    _ => "",
                };
                cell(i)
                    .id(("batch-col", i))
                    .child(format!("{}{arrow}", label(key)))
                    .when(i != 5, |d| {
                        d.cursor_pointer()
                            .on_click(cx.listener(move |s, _, _, cx| s.sort(i, cx)))
                    })
            }));
        let list = uniform_list(
            "batch-table",
            self.items.len(),
            cx.processor(move |s, range: Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let item = &s.items[i];
                        let old = filename(item);
                        let error = s.preview.errors.get(i).copied().flatten();
                        let new = s.preview.names.get(i).cloned().unwrap_or_default();
                        let changed = old != new;
                        let tip = match error {
                            Some(key) => format!("{} · {old} → {new}", label(key)),
                            None => format!("{old} → {new}"),
                        };
                        let value =
                            |id| columns::listing_value(item, id, false).unwrap_or_default();
                        row()
                            .px_2()
                            .h_7()
                            .id(("batch-row", i))
                            .test_support()
                            .when(i % 2 == 1, |d| d.bg(cx.theme().muted.opacity(0.28)))
                            .when(error.is_some(), |d| d.bg(cx.theme().danger.opacity(0.09)))
                            .hover(|d| d.bg(cx.theme().muted))
                            .child(cell(0).child(old))
                            .child(cell(1).child(value("extension")))
                            .child(
                                cell(2)
                                    .when(changed, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .when(error.is_some(), |d| d.text_color(cx.theme().danger))
                                    .child(error.map(label).unwrap_or(new)),
                            )
                            .child(cell(3).child(value("size")))
                            .child(cell(4).child(value("modified")))
                            .child(
                                cell(5)
                                    .text_color(cx.theme().muted_foreground)
                                    .text_ellipsis_middle()
                                    .child(s.display_path.clone()),
                            )
                            .tooltip(move |win, cx| Tooltip::new(tip.clone()).build(win, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        stack().size_full().gap_0().min_h_0().child(head).child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                .vertical_scrollbar(&self.scroll),
        )
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let v = &self.preview;
        let message = if let Some(key) = self.blocked {
            label(key)
        } else if self.busy || self.pending {
            label("working")
        } else if let Some(message) = &self.error {
            message.clone()
        } else if let Some(status) = &self.status {
            status.clone()
        } else {
            format!(
                "{}{} · {}  {} · {}",
                if self.manual.is_some() {
                    format!("{}   ", label("batch_list"))
                } else {
                    String::new()
                },
                label("batch_changes"),
                v.changed,
                label("batch_conflicts"),
                v.conflicts
            )
        };
        let warn = self.error.is_some() || v.conflicts != 0 || self.blocked.is_some();
        row()
            .flex_shrink_0()
            .pt_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("batch-status")
                    .test_support()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .when(warn, |d| d.text_color(cx.theme().danger))
                    .child(message.clone())
                    .tooltip(move |win, cx| Tooltip::new(message.clone()).build(win, cx)),
            )
            .child(
                Button::new("batch-run")
                    .small()
                    .primary()
                    .label(label("batch_run"))
                    .disabled(!self.ready() || self.show_log)
                    .on_click(cx.listener(|s, _, win, cx| s.execute(false, win, cx))),
            )
            .child(
                Button::new("batch-undo")
                    .small()
                    .label(label("batch_undo"))
                    .disabled(
                        self.undo.is_empty()
                            || self.busy
                            || self.loading_names
                            || self.blocked.is_some(),
                    )
                    .on_click(cx.listener(|s, _, win, cx| s.execute(true, win, cx))),
            )
            .child(
                Button::new("batch-log")
                    .small()
                    .label(label("batch_log"))
                    .selected(self.show_log)
                    .disabled(self.log.is_empty())
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.show_log ^= true;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("batch-close")
                    .small()
                    .label(label("batch_close"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| s.close(cx))),
            )
    }
}

impl Render for Batch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.show_log {
            let list = uniform_list(
                "batch-events",
                self.log.len(),
                cx.processor(|s, range: Range<usize>, _, _| {
                    range
                        .map(|i| {
                            let text = s.log[i].clone();
                            div()
                                .id(("batch-event", i))
                                .h_7()
                                .truncate()
                                .child(text.clone())
                                .tooltip(move |win, cx| Tooltip::new(text.clone()).build(win, cx))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .size_full();
            stack()
                .size_full()
                .child(
                    row().child(
                        Button::new("batch-log-copy")
                            .small()
                            .label(label("batch_copy_log"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(s.log.join("\n")));
                            })),
                    ),
                )
                .child(div().flex_1().min_h_0().child(list))
        } else {
            self.table(cx)
        };
        stack()
            .id("batch-tab")
            .track_focus(&self.focus_handle)
            .test_support()
            .key_context("SearchTab")
            .size_full()
            .min_h_0()
            .text_sm()
            .capture_key_down(cx.listener(|s, ev: &KeyDownEvent, win, cx| {
                if win.has_active_dialog(cx) {
                    return;
                }
                let k = &ev.keystroke;
                let plain = k.modifiers == Modifiers::default();
                if plain && k.key == "f2" {
                    s.presets_toggle(cx)
                } else if plain && k.key == "escape" {
                    if s.show_help || s.show_presets || s.show_log {
                        s.show_help = false;
                        s.show_presets = false;
                        s.show_log = false;
                        cx.notify();
                    } else {
                        s.close(cx)
                    }
                } else if k.key == "w"
                    && (k.modifiers.control || k.modifiers.platform)
                    && !k.modifiers.shift
                    && !k.modifiers.alt
                {
                    s.close(cx)
                } else {
                    return;
                }
                win.prevent_default();
                cx.stop_propagation();
            }))
            .child(self.header(cx))
            .child(
                div()
                    .id("batch-controls")
                    .max_h(relative(0.54))
                    .flex_shrink_0()
                    .overflow_y_scroll()
                    .child(
                        stack()
                            .pb_1()
                            .when(self.manual.is_none() && !self.loading_names, |d| {
                                d.child(self.controls(cx))
                            })
                            .when(self.manual.is_some() || self.loading_names, |d| {
                                d.child(
                                    row()
                                        .child(self.list_button(cx))
                                        .child(label("batch_manual")),
                                )
                            })
                            .when(self.show_presets, |d| d.child(self.preset_row(cx)))
                            .when(self.show_help, |d| {
                                d.child(
                                    div()
                                        .p_2()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(label("batch_help")),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .id("batch-preview")
                    .overflow_x_scroll()
                    .child(div().size_full().min_w(px(670.)).child(body)),
            )
            .child(self.footer(cx))
    }
}
