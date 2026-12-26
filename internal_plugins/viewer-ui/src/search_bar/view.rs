use super::{matches::Scope, *};
use gpui_kit::{
    assets::IconName as Icon,
    component::{
        input::{Enter, Escape, Textarea},
        menu::PopupMenuItem,
    },
};
use itinavis_ui_components::{DropdownMenu, field_style};

fn button(id: &'static str, key: &'static str, icon: Icon) -> Button {
    Button::new(id)
        .small()
        .compact()
        .ghost()
        .flex_shrink_0()
        .icon(icon)
        .accessibility_label(label(key))
        .tooltip(label(key))
}

fn toggle(id: &'static str, key: &'static str, icon: Icon, on: bool) -> Button {
    button(id, key, icon).selected(on).toggled(on)
}

fn field(
    id: &'static str,
    key: &'static str,
    state: &Entity<TextareaState>,
    suffix: Div,
    no_matches: bool,
    cx: &App,
) -> Div {
    field_style(div().border_1(), cx)
        .flex()
        .items_center()
        .flex_1()
        .child(
            div().id(id).test_support().flex_1().min_w_0().child(
                Textarea::new(state)
                    .small()
                    .appearance(false)
                    .bordered(false)
                    .aria_label(label(key))
                    .when(no_matches, |input| input.text_color(cx.theme().danger)),
            ),
        )
        .child(suffix.flex().items_center().flex_shrink_0())
}

fn newline(id: &'static str, field: &Entity<TextareaState>) -> Button {
    let field = field.clone();
    button(id, "editor.search.newline", Icon::CornerDownLeft).on_click(move |_, win, cx| {
        field.update(cx, |s, cx| {
            if !s.is_composing() {
                s.replace("\n", win, cx);
            }
            s.focus(win, cx);
        });
    })
}

impl SearchBar {
    fn filter(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let bar = cx.weak_entity();
        let selection = self.query.selection_only;
        let has_selection = self.source.selection.iter().any(|r| !r.is_empty());
        let scope = self.query.scope;
        let language = self.source.language.is_some();
        let terminal = self.terminal;
        toggle(
            "search-filter",
            "editor.search.filter",
            Icon::ListFilter,
            selection || scope != Scope::Anywhere,
        )
        .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
            if terminal {
                let owner = bar.clone();
                menu = menu.item(
                    PopupMenuItem::new(label("editor.search.output"))
                        .checked(!selection)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |bar, cx| {
                                bar.query.selection_only = false;
                                bar.refresh(cx);
                            });
                        }),
                );
            }
            let owner = bar.clone();
            menu = menu.item(
                PopupMenuItem::new(label("editor.search.selection"))
                    .checked(selection)
                    .disabled(!has_selection && !selection)
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |bar, cx| {
                            bar.query.selection_only = terminal || !selection;
                            bar.refresh(cx);
                        });
                    }),
            );
            if language {
                menu = menu.separator();
                for choice in Scope::ALL {
                    let owner = bar.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label(choice.key()))
                            .checked(choice == scope)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |bar, cx| {
                                    bar.query.scope = choice;
                                    bar.refresh(cx);
                                });
                            }),
                    );
                }
            }
            menu.scrollable(true)
        })
    }

    fn key(&mut self, e: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        let mods = key.modifiers;
        let query = self.field.read(cx);
        let replacement = self.replacement.as_ref().map(|r| r.read(cx));
        let in_replacement = replacement.is_some_and(|s| s.focus_handle(cx).is_focused(win));
        let in_query = query.focus_handle(cx).is_focused(win);
        if query.is_composing() || replacement.is_some_and(|s| s.is_composing()) {
            return;
        }
        match key.key.as_str() {
            "escape" => cx.emit(SearchEvent::Close),
            "f3" if !mods.alt => self.navigate(mods.shift, cx),
            "enter" if in_replacement => self.replace(mods.control || mods.secondary(cx), cx),
            "enter" if in_query => self.navigate(mods.shift, cx),
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }

    // Identical tracks keep the inputs aligned even when controls wrap below them.
    fn fields(&self) -> Div {
        div()
            .flex()
            .items_center()
            .flex_1()
            .min_w(rems(14.))
            .max_w(rems(22.))
    }

    fn controls(&self) -> Div {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .w(rems(14.))
            .gap_0p5()
    }

    fn render_query(&self, cx: &Context<Self>) -> Div {
        let options = div()
            .when(!self.query.text.is_empty(), |d| {
                d.child(
                    button("search-clear", "common.clear_all", Icon::CircleX).on_click(
                        cx.listener(|bar, _, win, cx| {
                            bar.field.update(cx, |s, cx| {
                                s.replace_all("", win, cx);
                                s.focus(win, cx);
                            });
                        }),
                    ),
                )
            })
            .child(newline("search-newline", &self.field))
            .child(
                toggle(
                    "search-case",
                    "editor.search.case",
                    Icon::CaseSensitive,
                    self.query.case_sensitive,
                )
                .on_click(cx.listener(|bar, _, _, cx| {
                    bar.query.case_sensitive ^= true;
                    bar.refresh(cx);
                })),
            )
            .child(
                toggle(
                    "search-word",
                    "editor.search.words",
                    Icon::WholeWord,
                    self.query.whole_words,
                )
                .on_click(cx.listener(|bar, _, _, cx| {
                    bar.query.whole_words ^= true;
                    bar.refresh(cx);
                })),
            )
            .child(
                toggle(
                    "search-regex",
                    "editor.search.pattern",
                    Icon::Regex,
                    self.query.regex,
                )
                .on_click(cx.listener(|bar, _, _, cx| {
                    bar.query.regex ^= true;
                    bar.refresh(cx);
                })),
            );
        let no_matches = self.task.is_none()
            && self.hits.is_empty()
            && !self.query.text.is_empty()
            && self.error.is_none();
        let count = if no_matches {
            label("editor.search.zero_results")
        } else if self.task.is_some() {
            "…".into()
        } else if self.hits.is_empty() {
            "0".into()
        } else {
            format!("{}/{}", self.current + 1, self.hits.len())
        };
        let nav = |previous| {
            let (id, name, icon, key) = if previous {
                (
                    "search-prev",
                    "editor.search.previous",
                    Icon::ArrowUp,
                    "Shift+F3",
                )
            } else {
                ("search-next", "editor.search.next", Icon::ArrowDown, "F3")
            };
            button(id, name, icon)
                .disabled(self.hits.is_empty())
                .tooltip(format!("{} · {}", label(name), itinavis::shortcut(key)))
                .on_click(cx.listener(move |bar, _, _, cx| bar.navigate(previous, cx)))
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(
                self.fields()
                    .when(self.replacement.is_some(), |d| {
                        d.child(
                            button(
                                "search-expand",
                                "editor.search.show_replace",
                                if self.expanded {
                                    Icon::ChevronDown
                                } else {
                                    Icon::ChevronRight
                                },
                            )
                            .w_6()
                            .aria_expanded(self.expanded)
                            .on_click(cx.listener(|bar, _, _, cx| {
                                bar.expanded ^= true;
                                bar.refresh_preview(cx);
                            })),
                        )
                    })
                    .child(
                        field(
                            "search-query",
                            "common.find",
                            &self.field,
                            options,
                            no_matches,
                            cx,
                        )
                        .min_w_0(),
                    ),
            )
            .child(
                self.controls()
                    .child(
                        div()
                            .id("search-count")
                            .test_support()
                            .role(Role::Status)
                            .aria_label(count.clone())
                            .text_xs()
                            .whitespace_nowrap()
                            .when(no_matches, |d| d.text_color(cx.theme().danger))
                            .px_1()
                            .child(count),
                    )
                    .child(nav(true))
                    .child(nav(false))
                    .child(self.filter(cx))
                    .child(
                        button("search-close", "editor.search.close", Icon::X)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(SearchEvent::Close))),
                    ),
            )
    }

    fn render_replacement(&self, input: &Entity<TextareaState>, cx: &Context<Self>) -> Div {
        let excluded = self.current().is_some_and(|hit| self.excluded(hit));
        let options = div().child(newline("replace-newline", input)).child(
            toggle(
                "replace-case",
                "editor.search.preserve",
                Icon::CaseUpper,
                self.preserve_case,
            )
            .on_click(cx.listener(|bar, _, _, cx| {
                bar.preserve_case ^= true;
                bar.refresh_preview(cx);
            })),
        );
        let busy = self.task.is_some();
        let unchanged = self.current().is_some_and(|hit| {
            self.preview
                .as_ref()
                .is_some_and(|p| p.replacement(hit).is_none())
        });
        let changes = self.preview.as_ref().map_or(0, |p| p.edits.len());
        let count = if busy || self.preview_task.is_some() {
            "…".into()
        } else {
            changes.to_string()
        };
        let replace_all = format!("{} · {count}", label("editor.search.all"));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(
                self.fields().child(div().w_6().flex_shrink_0()).child(
                    field(
                        "search-replacement",
                        "editor.search.literal",
                        input,
                        options,
                        false,
                        cx,
                    )
                    .min_w_0(),
                ),
            )
            .child(
                self.controls()
                    .child(
                        button("replace-current", "editor.search.replace", Icon::Replace)
                            .disabled(busy || self.hits.is_empty() || excluded || unchanged)
                            .on_click(cx.listener(|bar, _, _, cx| bar.replace(false, cx))),
                    )
                    .child(
                        button("replace-all", "editor.search.all", Icon::ReplaceAll)
                            .label(count)
                            .accessibility_label(replace_all.clone())
                            .tooltip(replace_all)
                            .disabled(busy || (self.preview_task.is_none() && changes == 0))
                            .on_click(cx.listener(|bar, _, _, cx| bar.replace(true, cx))),
                    )
                    .child(
                        button(
                            "replace-exclude",
                            if excluded {
                                "editor.search.include"
                            } else {
                                "editor.search.exclude"
                            },
                            if excluded {
                                Icon::CirclePlus
                            } else {
                                Icon::CircleMinus
                            },
                        )
                        .selected(excluded)
                        .disabled(busy || self.hits.is_empty())
                        .on_click(cx.listener(|bar, _, _, cx| bar.toggle_excluded(cx))),
                    ),
            )
    }
}

impl Render for SearchBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("search-bar")
            .test_support()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .p_1()
            .text_sm()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_action(cx.listener(|bar, action: &Enter, win, cx| {
                if bar.field.read(cx).is_composing()
                    || bar
                        .replacement
                        .as_ref()
                        .is_some_and(|s| s.read(cx).is_composing())
                {
                    return;
                }
                if bar
                    .replacement
                    .as_ref()
                    .is_some_and(|r| r.focus_handle(cx).is_focused(win))
                {
                    bar.replace(action.secondary, cx);
                } else {
                    bar.navigate(action.shift, cx);
                }
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.emit(SearchEvent::Close);
                cx.stop_propagation();
            }))
            .capture_key_down(cx.listener(Self::key))
            .child(self.render_query(cx))
            .when_some(
                self.replacement.as_ref().filter(|_| self.expanded),
                |d, input| d.child(self.render_replacement(input, cx)),
            )
            .when_some(self.error, |d, key| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(label(key)),
                )
            })
    }
}
