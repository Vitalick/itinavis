use super::*;
use gpui_kit::component::{Selectable, tooltip::Tooltip};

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

fn section(id: &'static str, title: String, cx: &App) -> Stateful<Div> {
    crate::form_section(title.clone(), cx)
        .id(id)
        .aria_label(title)
}

fn stretch(control: impl IntoElement) -> Div {
    div().flex_1().min_w_0().child(control)
}

const TOKENS: &[(&str, &str)] = &[
    ("[P]", "batch.mask.parent"),
    ("[G]", "batch.mask.grand"),
    ("[A]", "batch.mask.full"),
    ("[E]", "batch.mask.ext"),
    ("[d]", "batch.mask.date"),
    ("[t]", "batch.mask.time"),
    ("[S]", "columns.size"),
    ("[U]", "batch.case.upper"),
    ("[L]", "batch.case.lower"),
    ("[F]", "batch.case.title_case"),
    ("[f]", "batch.case.title_short"),
    ("[n]", "batch.case.original"),
    ("[%USERNAME%]", "batch.mask.user"),
    ("[[]", "batch.mask.open_bracket"),
    ("[]]", "batch.mask.close_bracket"),
    ("[!]", "batch.mask.folders"),
];
const RANGES: &[(&str, &str)] = &[
    ("[N1-3]", "batch.mask.name"),
    ("[E1-3]", "batch.mask.ext"),
    ("[P1-3]", "batch.mask.parent"),
    ("[G1-3]", "batch.mask.grand"),
    ("[A1-3]", "batch.mask.full"),
    ("[1-3]", "properties.path"),
    ("[N-3-]", "batch.mask.last"),
];
const CASES: [&str; 6] = [
    "batch.case.original",
    "batch.case.lower",
    "batch.case.upper",
    "batch.case.sentence",
    "batch.case.title_case",
    "batch.case.title_short",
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
                    .tooltip(label("batch.recent"))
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
            .w_full()
            .disabled(self.busy)
            .label(format!("{text}  {}", label(tip)))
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
            .when(key == "batch.mask.range", |b| b.w_full())
            .label(label(key))
            .dropdown_caret(true)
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
            .w_full()
            .label(label("batch.mask.plugin"))
            .disabled(self.busy || self.properties.is_empty())
            .dropdown_caret(true)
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
            .w_full()
            .disabled(self.busy)
            .label(label(CASES.get(case).unwrap_or(&CASES[0])))
            .dropdown_caret(true)
            .tooltip(label("batch.case.title"))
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
            .disabled(self.busy || id == "batch.replace.substitute" && !self.pattern.search.regex)
            .on_click(cx.listener(move |s, _: &bool, _, cx| {
                update(&mut s.pattern);
                s.manual = None;
                s.recalculate(cx);
            }))
    }

    fn labeled_field(&self, index: usize, width: f32, cx: &App) -> Div {
        row()
            .child(caption(INPUTS[index], cx).w(rems(width)).flex_none())
            .child(stretch(self.field(index)))
    }

    fn masks(&self, cx: &Context<Self>) -> Div {
        let name = section("batch-name-group", label("batch.mask.name"), cx)
            .flex_basis(rems(16.5))
            .flex_grow(3.)
            .child(row().child(stretch(self.field(0))).child(self.token_menu(
                "batch.mask.tokens",
                TOKENS,
                0,
            )))
            .child(
                row()
                    .child(stretch(self.token(0, "[N]", "columns.name")))
                    .child(stretch(self.token(0, "[YMD]", "batch.mask.date"))),
            )
            .child(
                row()
                    .child(stretch(self.token_menu("batch.mask.range", RANGES, 0)))
                    .child(stretch(self.token(0, "[hms]", "batch.mask.time"))),
            )
            .child(
                row()
                    .child(stretch(self.token(0, "[C]", "batch.counter.title")))
                    .child(stretch(self.properties(cx))),
            );
        let extension = section("batch-extension-group", label("batch.mask.ext"), cx)
            .flex_basis(rems(9.5))
            .flex_grow(1.)
            .child(self.field(1))
            .child(self.token(1, "[E]", "columns.extension"))
            .child(self.token(1, "[E1-3]", "batch.mask.range"))
            .child(self.token(1, "[C]", "batch.counter.title"));
        row()
            .items_stretch()
            .gap_2()
            .flex_wrap()
            .flex_basis(rems(28.))
            .flex_grow(1.)
            .child(name.test_support())
            .child(extension.test_support())
    }

    fn controls(&self, cx: &Context<Self>) -> Div {
        let query = &self.pattern.search;
        let search = section("batch-search-group", label("batch.replace.title"), cx)
            .flex_basis(rems(19.))
            .flex_grow(5.)
            .child(self.labeled_field(2, 5.5, cx))
            .child(self.labeled_field(3, 5.5, cx))
            .child(
                row()
                    .flex_wrap()
                    .gap_x_2()
                    .child(self.toggle(
                        "search.names.case",
                        query.case_sensitive,
                        |p| p.search.case_sensitive ^= true,
                        cx,
                    ))
                    .child(self.toggle(
                        "batch.replace.first",
                        query.first,
                        |p| p.search.first ^= true,
                        cx,
                    ))
                    .child(self.toggle(
                        "batch.replace.with_ext",
                        self.pattern.masks.include_extension,
                        |p| p.masks.include_extension ^= true,
                        cx,
                    ))
                    .child(self.toggle(
                        "search.names.name_regex",
                        query.regex,
                        |p| {
                            p.search.regex ^= true;
                            p.search.substitute = false;
                        },
                        cx,
                    ))
                    .child(self.toggle(
                        "batch.replace.substitute",
                        query.substitute,
                        |p| p.search.substitute ^= true,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(caption("batch.case.title", cx).w(rems(5.5)).flex_none())
                    .child(stretch(self.case_picker(cx))),
            );
        let counter = section(
            "batch-counter-group",
            format!("{} [C]", label("batch.counter.title")),
            cx,
        )
        .flex_basis(rems(9.))
        .flex_grow(1.)
        .children((4..7).map(|i| self.labeled_field(i, 4., cx)));

        // Wrap the two pairs as units before stacking individual sections in very narrow panes.
        row()
            .items_stretch()
            .gap_2()
            .flex_wrap()
            .child(self.masks(cx))
            .child(
                row()
                    .items_stretch()
                    .gap_2()
                    .flex_wrap()
                    .flex_basis(rems(33.))
                    .flex_grow(1.2)
                    .child(search.test_support())
                    .child(counter.test_support()),
            )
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
            (IconName::WindowRestore, "activity.restore")
        } else {
            (IconName::WindowMaximize, "activity.expand")
        };
        row()
            .flex_shrink_0()
            .flex_wrap()
            .child(
                Button::new("batch-source")
                    .small()
                    .ghost()
                    .icon(assets::IconName::ArrowLeft)
                    .tooltip(label("usage.analysis.origin"))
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
                    .min_w_32()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(self.summary()),
            )
            .child(
                row()
                    .flex_wrap()
                    .justify_end()
                    .child(self.list_button(cx))
                    .child(
                        Button::new("batch-presets")
                            .small()
                            .compact()
                            .selected(self.show_presets)
                            .label(format!("F2  {}", label("batch.templates")))
                            .on_click(cx.listener(|s, _, _, cx| s.presets_toggle(cx))),
                    )
                    .child(div().w(px(1.)).h_4().mx_1().bg(cx.theme().border))
                    .child(
                        Button::new("batch-reset")
                            .small()
                            .ghost()
                            .label(label("batch.reset"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, win, cx| {
                                s.set_pattern(Pattern::default(), win, cx)
                            })),
                    )
                    .child(
                        Button::new("batch-help")
                            .small()
                            .ghost()
                            .label("?")
                            .tooltip(label("batch.help_title"))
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
                    ),
            )
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let v = &self.preview;
        let message = if let Some(key) = self.blocked {
            label(key)
        } else if self.busy || self.pending {
            label("status.working")
        } else if let Some(message) = &self.error {
            message.clone()
        } else if let Some(status) = &self.status {
            status.clone()
        } else {
            format!(
                "{}{} · {}  {} · {}",
                if self.manual.is_some() {
                    format!("{}   ", label("batch.names.list"))
                } else {
                    String::new()
                },
                label("batch.changes"),
                v.changed,
                label("batch.conflicts"),
                v.conflicts
            )
        };
        let warn = self.error.is_some() || v.conflicts != 0 || self.blocked.is_some();
        row()
            .flex_wrap()
            .flex_shrink_0()
            .pt_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("batch-status")
                    .test_support()
                    .min_w(px(126.))
                    .flex_1()
                    .truncate()
                    .when(warn, |d| d.text_color(cx.theme().danger))
                    .child(message.clone())
                    .tooltip(move |win, cx| Tooltip::new(message.clone()).build(win, cx)),
            )
            .child(
                row()
                    .flex_wrap()
                    .justify_end()
                    .child(
                        Button::new("batch-run")
                            .small()
                            .primary()
                            .label(label("batch.run"))
                            .disabled(!self.ready() || self.show_log)
                            .on_click(cx.listener(|s, _, win, cx| s.execute(false, win, cx))),
                    )
                    .child(
                        Button::new("batch-undo")
                            .small()
                            .label(label("batch.undo"))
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
                            .label(label("batch.log"))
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
                            .label(label("batch.close"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| s.close(cx))),
                    ),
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
                            .label(label("batch.copy_log"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(s.log.join("\n")));
                            })),
                    ),
                )
                .child(div().flex_1().min_h_0().child(list))
        } else {
            div().size_full().child(container_query(
                cx.processor(|s, size: Size<Pixels>, win, cx| s.table(size, win, cx)),
            ))
        };
        stack()
            .id("batch-tab")
            .track_focus(&self.focus_handle)
            .test_support()
            .key_context("SearchTab")
            .size_full()
            .min_w_0()
            .min_h_0()
            .gap_0()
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
            .child(div().flex_shrink_0().pb_1().child(self.header(cx)))
            .child(
                div()
                    .id("batch-controls")
                    .test_support()
                    .max_h(relative(0.54))
                    .flex_shrink_0()
                    .bg(cx.theme().table_head.opacity(0.60))
                    .border_t_1()
                    .border_color(cx.theme().table_row_border.opacity(0.65))
                    .overflow_y_scroll()
                    .child(
                        stack()
                            .p_2()
                            .when(self.show_presets, |d| d.child(self.preset_row(cx)))
                            .when(self.manual.is_none() && !self.loading_names, |d| {
                                d.child(self.controls(cx))
                            })
                            .when(self.manual.is_some() || self.loading_names, |d| {
                                d.child(label("batch.names.manual"))
                            })
                            .when(self.show_help, |d| {
                                d.child(
                                    div()
                                        .p_2()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(label("batch.help")),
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
                    .test_support()
                    .overflow_hidden()
                    .child(body),
            )
            .child(self.footer(cx))
    }
}
