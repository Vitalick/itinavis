use super::query::{Age, Attr, Encoding, ObjectKind, Units};
use super::*;
use gpui_kit::component::menu::DropdownMenu;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    General,
    Text,
    Limits,
    Attributes,
    Duplicates,
    #[cfg(windows)]
    Index,
    Presets,
}

fn row() -> Div {
    div().flex().min_w_0().items_center().gap_1p5()
}
fn note(key: &'static str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(label(key))
}

impl Search {
    pub(super) fn focus_criteria(&self, win: &mut Window, cx: &mut App) {
        let field = match self.section {
            Section::General => &self.fields[0],
            Section::Text => &self.fields[1],
            Section::Limits => &self.fields[2],
            Section::Presets => &self.presets.name,
            Section::Attributes | Section::Duplicates => return win.focus(&self.focus_handle, cx),
            #[cfg(windows)]
            Section::Index => return win.focus(&self.focus_handle, cx),
        };
        field.update(cx, |field, cx| field.focus(win, cx));
    }

    fn input(&self, index: usize) -> Div {
        div().min_w_0().flex_1().child(
            Input::new(&self.fields[index])
                .cleanable(true)
                .id(FIELDS[index])
                .aria_label(label(FIELDS[index]))
                .disabled(
                    (index == 4 && self.rules.selected) || (index == 5 && self.rules.current_only),
                )
                .small(),
        )
    }

    fn toggle(
        &self,
        key: &'static str,
        selected: bool,
        change: fn(&mut Rules),
        cx: &Context<Self>,
    ) -> Button {
        Button::new(match key {
            "search_case" => "search-case",
            "search_subfolders" => "search-subfolders",
            _ => key,
        })
        .small()
        .compact()
        .selected(selected)
        .toggled(selected)
        .label(label(key))
        .on_click(cx.listener(move |s, _, _, cx| {
            change(&mut s.rules);
            s.reset(cx);
        }))
    }

    fn picker<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        choices: &'static [(T, &'static str)],
        value: T,
        set: fn(&mut Rules, T),
        cx: &Context<Self>,
    ) -> impl IntoElement + use<T> {
        let owner = cx.weak_entity();
        let caption = choices
            .iter()
            .find(|(v, _)| *v == value)
            .map_or(id, |(_, k)| *k);
        Button::new(id)
            .small()
            .compact()
            .label(label(caption))
            .icon(assets::IconName::ChevronDown)
            .accessibility_label(format!("{} · {}", label(id), label(caption)))
            .dropdown_menu(move |mut menu, _, _| {
                for &(choice, key) in choices {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label(key))
                            .checked(value == choice)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    set(&mut s.rules, choice);
                                    s.reset(cx);
                                });
                            }),
                    );
                }
                menu.scrollable(true)
            })
    }

    fn roots_menu(&self) -> impl IntoElement + use<> {
        let pane = self.pane.clone();
        let field = self.fields[4].clone();
        Button::new("search_drives")
            .small()
            .compact()
            .icon(assets::IconName::HardDrive)
            .accessibility_label(label("search_drives"))
            .tooltip(label("search_drives"))
            .disabled(self.rules.selected)
            .dropdown_menu(move |mut menu, _, cx| {
                let Some(pane) = pane.upgrade() else {
                    return menu;
                };
                let value = field.read(cx).value();
                for (item, path) in pane.read(cx).search_roots(cx) {
                    let field = field.clone();
                    let checked = value.split(';').any(|p| p.trim() == path);
                    menu = menu.item(item.checked(checked).on_click(move |_, win, cx| {
                        field.update(cx, |f, cx| {
                            let old = f.value();
                            let mut paths = old
                                .split(';')
                                .map(str::trim)
                                .filter(|s| !s.is_empty() && *s != path)
                                .collect::<Vec<_>>();
                            if !checked {
                                paths.push(&path);
                            }
                            f.set_value(paths.join("; "), win, cx);
                        });
                    }));
                }
                menu.scrollable(true)
            })
    }

    fn attribute(
        &self,
        key: &'static str,
        attr: Attr,
        set: fn(&mut Rules, Attr),
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let name = label(key);
        let text = match attr {
            Attr::Any => name.clone(),
            Attr::Required => format!("+ {name}"),
            Attr::Excluded => format!("− {name}"),
        };
        Button::new(key)
            .small()
            .compact()
            .selected(attr != Attr::Any)
            .label(text)
            .icon(assets::IconName::ChevronDown)
            .dropdown_menu(move |mut menu, _, _| {
                for (choice, key) in [
                    (Attr::Any, "search_any_attr"),
                    (Attr::Required, "search_required"),
                    (Attr::Excluded, "search_forbidden"),
                ] {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label(key))
                            .checked(choice == attr)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    set(&mut s.rules, choice);
                                    s.reset(cx);
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn general(&self, cx: &Context<Self>) -> Div {
        let r = self.rules;
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                row()
                    .child(self.input(0))
                    .child(self.input(6))
                    .child(self.toggle(
                        "search_name_regex",
                        r.name_regex,
                        |r| r.name_regex = !r.name_regex,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(self.input(4))
                    .child(self.roots_menu())
                    .child(self.toggle(
                        "search_selected",
                        r.selected,
                        |r| r.selected = !r.selected,
                        cx,
                    ))
                    .child(self.toggle(
                        "search_archives",
                        r.archives,
                        |r| r.archives = !r.archives,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(self.input(1))
                    .child(self.toggle("search_case", r.case, |r| r.case = !r.case, cx))
                    .child(self.toggle(
                        "search_subfolders",
                        !r.current_only,
                        |r| r.current_only = !r.current_only,
                        cx,
                    ))
                    .child(div().w_24().child(self.input(5))),
            )
    }

    fn content(&self, cx: &Context<Self>) -> Div {
        let r = self.rules;
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(row().child(self.input(1)).child(self.picker(
                "search_encoding",
                &[
                    (Encoding::Auto, "search_auto"),
                    (Encoding::Utf8, "search_utf8"),
                    (Encoding::Utf16Le, "search_utf16le"),
                    (Encoding::Utf16Be, "search_utf16be"),
                    (Encoding::Windows1251, "search_cp1251"),
                    (Encoding::Windows1252, "search_cp1252"),
                    (Encoding::Dos866, "search_cp866"),
                    (Encoding::Koi8R, "search_koi8r"),
                ],
                r.encoding,
                |r, v| r.encoding = v,
                cx,
            )))
            .child(
                row()
                    .flex_wrap()
                    .child(self.toggle(
                        "search_content_regex",
                        r.text_regex,
                        |r| {
                            r.text_regex = !r.text_regex;
                            r.hex = false;
                            r.escapes = false
                        },
                        cx,
                    ))
                    .child(
                        self.toggle(
                            "search_whole",
                            r.whole_word,
                            |r| r.whole_word = !r.whole_word,
                            cx,
                        )
                        .disabled(r.hex),
                    )
                    .child(self.toggle("search_case", r.case, |r| r.case = !r.case, cx))
                    .child(self.toggle(
                        "search_negative",
                        r.negative,
                        |r| r.negative = !r.negative,
                        cx,
                    ))
                    .child(self.toggle(
                        "search_hex",
                        r.hex,
                        |r| {
                            r.hex = !r.hex;
                            r.text_regex = false;
                            r.escapes = false;
                            r.whole_word = false
                        },
                        cx,
                    ))
                    .child(self.toggle(
                        "search_escapes",
                        r.escapes,
                        |r| {
                            r.escapes = !r.escapes;
                            r.hex = false;
                            r.text_regex = false
                        },
                        cx,
                    )),
            )
            .child(note(
                if r.hex {
                    "search_hex_hint"
                } else if r.text_regex {
                    "search_regex_hint"
                } else {
                    "search_text_hint"
                },
                cx,
            ))
    }

    fn limits(&self, cx: &Context<Self>) -> Div {
        let r = self.rules;
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                row()
                    .child(self.input(2))
                    .child(self.input(3))
                    .child(self.picker(
                        "search_unit",
                        &[
                            (Units::Bytes, "search_bytes"),
                            (Units::KiB, "search_kib"),
                            (Units::MiB, "search_mib"),
                            (Units::GiB, "search_gib"),
                            (Units::TiB, "search_tib"),
                        ],
                        r.unit,
                        |r, v| r.unit = v,
                        cx,
                    ))
                    .child(self.picker(
                        "search_object",
                        &[
                            (ObjectKind::Any, "search_any_kind"),
                            (ObjectKind::Files, "search_only_files"),
                            (ObjectKind::Folders, "search_only_folders"),
                        ],
                        r.kind,
                        |r, v| r.kind = v,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(label("search_modified"))
                    .child(self.input(7))
                    .child(self.input(8)),
            )
            .child(
                row()
                    .child(self.input(9))
                    .child(self.picker(
                        "search_age_unit",
                        &[
                            (Age::Minutes, "search_minutes"),
                            (Age::Hours, "search_hours"),
                            (Age::Days, "search_days"),
                            (Age::Weeks, "search_weeks"),
                            (Age::Months, "search_months"),
                            (Age::Years, "search_years"),
                        ],
                        r.age_unit,
                        |r, v| r.age_unit = v,
                        cx,
                    ))
                    .child(note("search_dates_hint", cx)),
            )
    }

    fn attributes(&self, cx: &Context<Self>) -> Div {
        let r = self.rules;
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                row()
                    .child(self.attribute("search_hidden", r.hidden, |r, v| r.hidden = v, cx))
                    .child(self.attribute("search_system", r.system, |r, v| r.system = v, cx))
                    .child(self.attribute(
                        "search_readonly",
                        r.readonly,
                        |r, v| r.readonly = v,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(self.attribute(
                        "search_archive_bit",
                        r.archive_bit,
                        |r, v| r.archive_bit = v,
                        cx,
                    ))
                    .child(self.attribute(
                        "search_compressed",
                        r.compressed,
                        |r, v| r.compressed = v,
                        cx,
                    ))
                    .child(self.attribute(
                        "search_encrypted",
                        r.encrypted,
                        |r, v| r.encrypted = v,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(self.toggle(
                        "search_all_entries",
                        r.all_entries,
                        |r| r.all_entries = !r.all_entries,
                        cx,
                    ))
                    .child(note("search_attributes_hint", cx)),
            )
    }

    fn duplicates(&self, cx: &Context<Self>) -> Div {
        let r = self.rules;
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                row()
                    .child(label("search_match_by"))
                    .child(self.toggle(
                        "search_dup_name",
                        r.dup_name,
                        |r| r.dup_name = !r.dup_name,
                        cx,
                    ))
                    .child(self.toggle(
                        "search_dup_size",
                        r.dup_size,
                        |r| r.dup_size = !r.dup_size,
                        cx,
                    ))
                    .child(self.toggle(
                        "search_dup_time",
                        r.dup_time,
                        |r| r.dup_time = !r.dup_time,
                        cx,
                    ))
                    .child(self.toggle(
                        "search_dup_content",
                        r.dup_content,
                        |r| r.dup_content = !r.dup_content,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(
                        self.toggle(
                            "search_ignore_extension",
                            r.ignore_extension,
                            |r| r.ignore_extension = !r.ignore_extension,
                            cx,
                        )
                        .disabled(!r.dup_name),
                    )
                    .child(self.toggle("search_case", r.case, |r| r.case = !r.case, cx)),
            )
            .child(note("search_duplicate_hint", cx))
    }

    fn extra_conditions(&self, cx: &App) -> bool {
        #[cfg(windows)]
        if self.index.enabled {
            return true;
        }
        let visible = Rules {
            current_only: self.rules.current_only,
            case: self.rules.case,
            ..Rules::default()
        };
        self.rules != visible
            || self.fields[2..]
                .iter()
                .any(|field| !field.read(cx).value().is_empty())
    }

    pub(crate) fn blank(&self, cx: &App) -> bool {
        !self.started
            && !self.extra_conditions(cx)
            && self.rules == Rules::default()
            && self.fields[..2]
                .iter()
                .all(|field| field.read(cx).value().is_empty())
    }

    fn mode_button(&self, cx: &Context<Self>) -> Button {
        let title = if self.advanced {
            "search_simple"
        } else if self.extra_conditions(cx) {
            "search_more_active"
        } else {
            "search_more"
        };
        Button::new("search-mode")
            .small()
            .compact()
            .label(label(title))
            .icon(assets::IconName::Settings)
            .on_click(cx.listener(|s, _, win, cx| {
                s.advanced = !s.advanced;
                s.section = Section::General;
                s.focus_criteria(win, cx);
                cx.notify();
            }))
    }

    pub(super) fn criteria(&self, win: &Window, cx: &Context<Self>) -> Div {
        use Section::*;
        if !self.advanced {
            return div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(row().child(self.input(0)).child(self.input(1)))
                .child(
                    row()
                        .flex_wrap()
                        .child(self.toggle(
                            "search_subfolders",
                            !self.rules.current_only,
                            |r| r.current_only = !r.current_only,
                            cx,
                        ))
                        .child(self.toggle(
                            "search_case",
                            self.rules.case,
                            |r| r.case = !r.case,
                            cx,
                        ))
                        .child(self.mode_button(cx)),
                );
        }
        let tabs = row()
            .flex_wrap()
            .when(self.in_tab, |d| d.child(self.mode_button(cx)))
            .children(
                [
                    (General, "search_general"),
                    (Text, "search_text"),
                    (Limits, "search_limits"),
                    (Attributes, "search_attributes"),
                    (Duplicates, "search_duplicates"),
                    #[cfg(windows)]
                    (Index, "search_index"),
                    (Presets, "search_presets"),
                ]
                .into_iter()
                .filter_map(|(tab, key)| {
                    #[cfg(windows)]
                    if tab == Index && !self.location(cx).as_ref().is_some_and(index::available) {
                        return None;
                    }
                    #[cfg(windows)]
                    let caption = if tab == Index && self.index.enabled {
                        label("search_index_on")
                    } else {
                        label(key)
                    };
                    #[cfg(not(windows))]
                    let caption = label(key);
                    Some(
                        Button::new(key)
                            .small()
                            .compact()
                            .ghost()
                            .selected(self.section == tab)
                            .label(caption)
                            .on_click(cx.listener(move |s, _, win, cx| {
                                s.section = tab;
                                s.focus_criteria(win, cx);
                                cx.notify();
                            })),
                    )
                }),
            )
            .child(
                Button::new("search_reset")
                    .small()
                    .compact()
                    .label(label("search_reset"))
                    .on_click(
                        cx.listener(|s, _, win, cx| s.apply_criteria(Criteria::default(), win, cx)),
                    ),
            );
        let page = match self.section {
            General => self.general(cx),
            Text => self.content(cx),
            Limits => self.limits(cx),
            Attributes => self.attributes(cx),
            Duplicates => self.duplicates(cx),
            #[cfg(windows)]
            Index => self.index_form(cx),
            Presets => self.presets(cx),
        };
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(tabs)
            .child(div().min_h(win.rem_size() * 5.6).child(page))
    }
}
