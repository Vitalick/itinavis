use super::query::{Age, Attr, Encoding, ObjectKind, SizeComparison, Units};
use super::*;
use gpui_kit::component::{checkbox::Checkbox, menu::DropdownMenu};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    General,
    Advanced,
    Plugins,
    Presets,
}

fn row() -> Div {
    div().flex().min_w_0().items_center().gap_1p5()
}
fn column() -> Div {
    div().flex().flex_col().min_w_0().gap_2()
}

fn sections() -> Div {
    row().items_stretch().gap_2().flex_wrap()
}

fn group(key: &'static str, cx: &App) -> Div {
    crate::form_section(label(key), cx)
        .flex_basis(rems(23.))
        .flex_grow(1.)
        .gap_2()
}

const AGE: &[(Age, &str)] = &[
    (Age::Minutes, "search_minutes"),
    (Age::Hours, "search_hours"),
    (Age::Days, "search_days"),
    (Age::Weeks, "search_weeks"),
    (Age::Months, "search_months"),
    (Age::Years, "search_years"),
];

fn note(key: &'static str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(label(key))
}

impl Search {
    pub(super) fn focus_criteria(&self, win: &mut Window, cx: &mut App) {
        if self.collapsed {
            return win.focus(&self.focus_handle, cx);
        }
        let field = match self.section {
            Section::General => &self.fields[0],
            Section::Advanced => &self.fields[2],
            Section::Plugins => return self.focus_plugins(win, cx),
            Section::Presets => &self.presets.name,
        };
        field.update(cx, |field, cx| field.focus(win, cx));
    }

    fn input(&self, index: usize) -> Div {
        let disabled = (index == 1 && self.rules.without_text)
            || (index == 4 && self.rules.selected)
            || (index == 5 && self.rules.current_only);
        let input = div().min_w_0().flex_1().child(
            Input::new(&self.fields[index])
                .cleanable(true)
                .id(FIELDS[index])
                .aria_label(label(FIELDS[index]))
                .disabled(disabled)
                .small(),
        );
        if !matches!(index, 0 | 1 | 4 | 5 | 6) {
            return input;
        }
        let field = self.fields[index].clone();
        let mut choices = self.recent[index].clone();
        let caption = if index == 5 {
            choices = ["", "0", "1", "2", "3", "4", "5", "10"]
                .map(SharedString::from)
                .to_vec();
            "search_depth"
        } else {
            "search_history"
        };
        row().flex_1().child(input).child(
            Button::new(("search-choices", index))
                .ghost()
                .small()
                .compact()
                .disabled(disabled || choices.is_empty())
                .icon(assets::IconName::ChevronDown)
                .tooltip(label(caption))
                .accessibility_label(format!("{} · {}", label(caption), label(FIELDS[index])))
                .dropdown_menu(move |mut menu, _, cx| {
                    let current = field.read(cx).value();
                    for choice in &choices {
                        let title = if choice.is_empty() {
                            label("search_all_depths")
                        } else {
                            choice.chars().take(80).collect()
                        };
                        let value = choice.clone();
                        let field = field.clone();
                        menu = menu.item(
                            PopupMenuItem::new(title)
                                .checked(current == value)
                                .on_click(move |_, win, cx| {
                                    field.update(cx, |field, cx| {
                                        field.set_value(value.clone(), win, cx);
                                        field.focus(win, cx);
                                    })
                                }),
                        );
                    }
                    menu.scrollable(true)
                }),
        )
    }

    fn toggle(
        &self,
        key: &'static str,
        selected: bool,
        change: fn(&mut Rules),
        cx: &Context<Self>,
    ) -> Checkbox {
        Checkbox::new(match key {
            "search_case" => "search-case",
            "search_subfolders" => "search-subfolders",
            _ => key,
        })
        .small()
        .checked(selected)
        .label(label(key))
        .on_click(cx.listener(move |s, _: &bool, _, cx| {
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
        let name = group("search_name_label", cx)
            .child(row().child(self.input(0)))
            .child(
                row()
                    .flex_wrap()
                    .child(
                        self.toggle(
                            "search_partial",
                            r.partial && !r.name_regex,
                            |r| r.partial = !r.partial,
                            cx,
                        )
                        .disabled(r.name_regex),
                    )
                    .child(self.toggle(
                        "search_name_regex",
                        r.name_regex,
                        |r| r.name_regex = !r.name_regex,
                        cx,
                    ))
                    .child(self.toggle("search_case", r.case, |r| r.case = !r.case, cx)),
            )
            .child(note(
                if r.name_regex {
                    "search_mask_regex"
                } else if r.partial {
                    "search_mask_partial"
                } else {
                    "search_mask_exact"
                },
                cx,
            ));
        let page = group("search_where", cx)
            .flex_basis(rems(26.))
            .child(row().child(self.input(4)).child(self.roots_menu()))
            .child(
                row()
                    .child(div().w_24().child(label("search_except")))
                    .child(self.input(6)),
            )
            .child(
                row()
                    .flex_wrap()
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
                    ))
                    .child(self.toggle(
                        "search_subfolders",
                        !r.current_only,
                        |r| r.current_only = !r.current_only,
                        cx,
                    ))
                    .child(
                        row()
                            .child(note("search_depth", cx))
                            .child(div().w(rems(8.)).child(self.input(5))),
                    ),
            );
        #[cfg(windows)]
        let page = page.when(
            self.location(cx).as_ref().is_some_and(index::available),
            |d| {
                d.child(
                    row().child(
                        Button::new("search_index")
                            .small()
                            .compact()
                            .ghost()
                            .icon(assets::IconName::ChevronDown)
                            .selected(self.index_open || self.index.enabled)
                            .label(label(if self.index.enabled {
                                "search_index_on"
                            } else {
                                "search_index"
                            }))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.index_open = !s.index_open;
                                cx.notify();
                            })),
                    ),
                )
                .when(self.index_open, |d| d.child(self.index_form(cx)))
            },
        );
        sections()
            .child(name.id("search-name-group").test_support())
            .child(page.id("search-location-group").test_support())
            .child(self.content(cx).id("search-content-group").test_support())
    }

    fn content(&self, cx: &Context<Self>) -> Div {
        let r = self.rules;
        group("search_content", cx)
            .flex_basis(rems(26.))
            .child(
                row()
                    .child(self.toggle(
                        "search_with_text",
                        !r.without_text,
                        |r| r.without_text = !r.without_text,
                        cx,
                    ))
                    .child(self.input(1)),
            )
            .child(row().child(note("search_encoding", cx)).child(self.picker(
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
            .when(!r.without_text, |d| {
                d.child(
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
                        .child(self.toggle(
                            "search_documents",
                            r.documents,
                            |r| r.documents = !r.documents,
                            cx,
                        ))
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
            })
    }

    fn limits(&self, cx: &Context<Self>) -> Div {
        use SizeComparison::*;
        let r = self.rules;
        let kind = group("search_type_size", cx).child(row().flex_wrap().child(self.picker(
            "search_object",
            &[
                (ObjectKind::Any, "search_any_kind"),
                (ObjectKind::Files, "search_only_files"),
                (ObjectKind::Folders, "search_only_folders"),
            ],
            r.kind,
            |r, v| r.kind = v,
            cx,
        )));
        let dates = group("search_modified", cx)
            .child(row().child(self.input(7)).child(self.input(8)))
            .child(
                row()
                    .child(div().w_32().child(label("search_recent")))
                    .child(self.input(9))
                    .child(self.picker(
                        "search_age_unit",
                        AGE,
                        r.age_unit,
                        |r, v| r.age_unit = v,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(div().w_32().child(label("search_older")))
                    .child(self.input(10))
                    .child(self.picker(
                        "search_older_unit",
                        AGE,
                        r.older_unit,
                        |r, v| r.older_unit = v,
                        cx,
                    )),
            )
            .child(note("search_dates_hint", cx));
        let kind = kind.child(
            row()
                .flex_wrap()
                .child(self.picker(
                    "search_compare",
                    &[
                        (Range, "search_range"),
                        (Equal, "search_eq"),
                        (Greater, "search_gt"),
                        (AtLeast, "search_ge"),
                        (Less, "search_lt"),
                        (AtMost, "search_le"),
                    ],
                    r.comparison,
                    |r, v| r.comparison = v,
                    cx,
                ))
                .child(
                    row()
                        .flex_basis(rems(10.))
                        .flex_grow(1.)
                        .child(self.input(2))
                        .when(r.comparison == Range, |d| d.child(self.input(3))),
                )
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
                )),
        );
        sections()
            .child(kind.id("search-size-group").test_support())
            .child(dates.id("search-dates-group").test_support())
            .child(
                self.attributes(cx)
                    .id("search-attributes-group")
                    .test_support(),
            )
            .child(
                self.duplicates(cx)
                    .id("search-duplicates-group")
                    .test_support(),
            )
    }

    fn attributes(&self, cx: &Context<Self>) -> Div {
        let r = self.rules;
        group("search_attributes", cx)
            .child(
                row()
                    .flex_wrap()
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
                    .flex_wrap()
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
                    .flex_wrap()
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
        group("search_duplicates", cx)
            .child(
                row()
                    .flex_wrap()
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
                    .flex_wrap()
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
            .child(note("search_dup_plugin_hint", cx))
    }

    pub(crate) fn blank(&self, cx: &App) -> bool {
        #[cfg(windows)]
        if self.index.enabled {
            return false;
        }
        !self.started
            && !self.plugins.enabled
            && self.rules == Rules::default()
            && self
                .fields
                .iter()
                .all(|field| field.read(cx).value().is_empty())
    }

    pub(super) fn criteria(&self, cx: &Context<Self>) -> Div {
        use Section::*;
        let tabs = row()
            .flex_wrap()
            .flex_shrink_0()
            .children(
                [
                    (General, "search_general"),
                    (Advanced, "search_advanced"),
                    (Plugins, "search_plugins"),
                    (Presets, "search_presets"),
                ]
                .into_iter()
                .map(|(tab, key)| {
                    Button::new(key)
                        .small()
                        .compact()
                        .ghost()
                        .selected(!self.collapsed && self.section == tab)
                        .label(label(key))
                        .on_click(cx.listener(move |s, _, win, cx| {
                            s.section = tab;
                            s.collapsed = false;
                            s.focus_criteria(win, cx);
                            cx.notify();
                        }))
                }),
            )
            .child(
                row()
                    .ml_auto()
                    .flex_wrap()
                    .child(
                        Button::new("search_reset")
                            .small()
                            .compact()
                            .ghost()
                            .label(label("search_reset"))
                            .on_click(cx.listener(|s, _, win, cx| {
                                s.apply_criteria(Criteria::default(), win, cx)
                            })),
                    )
                    .child(
                        Button::new("search-help")
                            .small()
                            .compact()
                            .ghost()
                            .label(label("search_help"))
                            .selected(self.help_open)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.help_open = !s.help_open;
                                s.collapsed = false;
                                cx.notify();
                            })),
                    )
                    .when(self.started, |d| {
                        d.child(
                            Button::new("search-collapse")
                                .small()
                                .compact()
                                .ghost()
                                .label(label(if self.collapsed {
                                    "search_expand_form"
                                } else {
                                    "search_collapse_form"
                                }))
                                .on_click(cx.listener(|s, _, win, cx| {
                                    s.collapsed = !s.collapsed;
                                    s.focus_criteria(win, cx);
                                    cx.notify();
                                })),
                        )
                    }),
            );
        column()
            .min_h_0()
            .when(!self.started, |d| d.flex_1())
            .when(self.started, |d| d.max_h(relative(0.52)))
            .child(tabs)
            .when(!self.collapsed, |d| {
                let page = match self.section {
                    General => self.general(cx),
                    Advanced => self.limits(cx),
                    Plugins => self.plugin_form(cx),
                    Presets => self.presets(cx),
                };
                d.child(
                    div()
                        .id(("search-fields", self.section as usize))
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .pr_3()
                        .pb_1()
                        .child(
                            column()
                                .when(self.help_open, |d| d.child(note("search_help_text", cx)))
                                .child(page),
                        ),
                )
            })
    }
}
