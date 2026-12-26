use super::query::{Age, Attr, Encoding, ObjectKind, SizeComparison, Units};
use super::*;
use gpui_kit::component::checkbox::Checkbox;
use itinavis_ui_components::DropdownMenu;
use itinavis_viewer_ui::search_bar::{self, Boundary, FieldStatus, SearchOption};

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
    (Age::Minutes, "search.date.minutes"),
    (Age::Hours, "search.date.hours"),
    (Age::Days, "search.date.days"),
    (Age::Weeks, "search.date.weeks"),
    (Age::Months, "search.date.months"),
    (Age::Years, "search.date.years"),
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
        match self.section {
            Section::General => self.fields[0].focus(win, cx),
            Section::Advanced => self.fields[2].focus(win, cx),
            Section::Plugins => self.focus_plugins(win, cx),
            Section::Presets => self
                .presets
                .name
                .update(cx, |field, cx| field.focus(win, cx)),
        }
    }

    fn input(&self, index: usize, cx: &Context<Self>) -> Div {
        let disabled = (index == 1 && self.rules.without_text)
            || (index == 4 && self.rules.selected)
            || (index == 5 && self.rules.current_only);
        let (id, caption) = FIELDS[index];
        let input = match &self.fields[index] {
            SearchInput::Line(field) => {
                let mut line = Input::new(field)
                    .cleanable(true)
                    .id(id)
                    .aria_label(label(caption))
                    .disabled(disabled)
                    .small();
                if index == 0 {
                    let mode = FilterMode {
                        partial: self.rules.partial,
                        case: self.rules.case,
                        regex: self.rules.name_regex,
                    };
                    line = line.suffix(mode.controls(
                        ["search-case", "search-name-exact", "search-name-regex"],
                        cx,
                        |s, mode, cx| {
                            s.rules.case = mode.case;
                            s.rules.partial = mode.partial;
                            s.rules.name_regex = mode.regex;
                            s.reset(cx);
                        },
                    ));
                }
                let input = div().min_w_0().flex_1().child(line);
                if index == 4 {
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(input.id("search-roots-hint").tooltip(|win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(label(
                                "search.scope.roots_hint",
                            ))
                            .build(win, cx)
                        }))
                } else {
                    input
                }
            }
            SearchInput::Content(field) => {
                let mut suffix = div();
                if !disabled && !field.read(cx).value().is_empty() {
                    suffix = suffix.child(search_bar::clear("search-content-clear", field));
                }
                if !disabled && !self.rules.hex {
                    suffix = suffix
                        .child(search_bar::newline("search-content-newline", field))
                        .child(search_bar::option_buttons(
                            [
                                "search-content-case",
                                "search.content.whole",
                                "search.content.regex",
                            ],
                            self.rules.case,
                            Boundary::WholeWords(self.rules.whole_word),
                            self.rules.text_regex,
                            cx,
                            |s, option, cx| {
                                match option {
                                    SearchOption::Case => s.rules.case ^= true,
                                    SearchOption::Boundary => s.rules.whole_word ^= true,
                                    SearchOption::Regex => {
                                        s.rules.text_regex ^= true;
                                        s.rules.escapes = false;
                                    }
                                }
                                s.reset(cx);
                            },
                        ));
                }
                search_bar::text_field(
                    id,
                    caption,
                    field,
                    suffix,
                    if disabled {
                        FieldStatus::Disabled
                    } else {
                        FieldStatus::Normal
                    },
                    cx,
                )
                .min_w_0()
            }
        };
        if !matches!(index, 0 | 1 | 4 | 5 | 6) {
            return input;
        }
        let field = self.fields[index].clone();
        let mut choices = self.recent[index].clone();
        let caption = if index == 5 {
            choices = ["", "0", "1", "2", "3", "4", "5", "10"]
                .map(SharedString::from)
                .to_vec();
            "search.scope.depth"
        } else {
            "search.history"
        };
        row().flex_1().child(input).child(
            Button::new(("search-choices", index))
                .ghost()
                .small()
                .compact()
                .disabled(disabled || choices.is_empty())
                .icon(assets::IconName::ChevronDown)
                .tooltip(label(caption))
                .accessibility_label(format!("{} · {}", label(caption), label(FIELDS[index].1)))
                .dropdown_menu(move |mut menu, _, cx| {
                    let current = field.value(cx);
                    for choice in &choices {
                        let title = if choice.is_empty() {
                            label("search.scope.all_depths")
                        } else {
                            choice.chars().take(80).collect()
                        };
                        let value = choice.clone();
                        let field = field.clone();
                        menu = menu.item(
                            PopupMenuItem::new(title)
                                .checked(current == value)
                                .on_click(move |_, win, cx| {
                                    field.set_value(value.clone(), win, cx);
                                    field.focus(win, cx);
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
            "search.names.case" => "search-case",
            "search.scope.subfolders" => "search-subfolders",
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
            .dropdown_caret(true)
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
        let SearchInput::Line(field) = self.fields[4].clone() else {
            unreachable!()
        };
        Button::new("search.scope.drives")
            .small()
            .compact()
            .icon(assets::IconName::HardDrive)
            .accessibility_label(label("search.scope.drives"))
            .tooltip(label("search.scope.drives"))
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
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (choice, key) in [
                    (Attr::Any, "search.attributes.any_attr"),
                    (Attr::Required, "search.attributes.required"),
                    (Attr::Excluded, "search.attributes.forbidden"),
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
        let name = group("search.names.name_label", cx)
            .child(row().child(self.input(0, cx)))
            .child(note(
                if r.name_regex {
                    "search.names.mask_regex"
                } else if r.partial {
                    "search.names.mask_partial"
                } else {
                    "search.names.mask_exact"
                },
                cx,
            ));
        let page = group("search.scope.where", cx)
            .flex_basis(rems(26.))
            .child(row().child(self.input(4, cx)).child(self.roots_menu()))
            .child(
                row()
                    .child(div().w_24().child(label("search.scope.except")))
                    .child(self.input(6, cx)),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(self.toggle(
                        "search.scope.selected",
                        r.selected,
                        |r| r.selected = !r.selected,
                        cx,
                    ))
                    .child(self.toggle(
                        "search.scope.archives",
                        r.archives,
                        |r| r.archives = !r.archives,
                        cx,
                    ))
                    .child(self.toggle(
                        "search.scope.subfolders",
                        !r.current_only,
                        |r| r.current_only = !r.current_only,
                        cx,
                    ))
                    .child(
                        row()
                            .child(note("search.scope.depth", cx))
                            .child(div().w(rems(8.)).child(self.input(5, cx))),
                    ),
            );
        let page = page.when(
            self.location(cx).as_ref().is_some_and(index::available),
            |d| {
                d.child(
                    row().child(
                        Button::new("search.index.title")
                            .small()
                            .compact()
                            .ghost()
                            .icon(assets::IconName::ChevronDown)
                            .selected(self.index_open || self.index.enabled)
                            .label(label(if self.index.enabled {
                                "search.index.enabled"
                            } else {
                                "search.index.title"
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
        group("search.content.pattern", cx)
            .flex_basis(rems(26.))
            .child(
                row()
                    .child(self.toggle(
                        "search.content.with_text",
                        !r.without_text,
                        |r| r.without_text = !r.without_text,
                        cx,
                    ))
                    .child(self.input(1, cx)),
            )
            .child(
                row()
                    .child(note("search.encoding.title", cx))
                    .child(self.picker(
                        "search.encoding.title",
                        &[
                            (Encoding::Auto, "search.encoding.auto"),
                            (Encoding::Utf8, "search.encoding.utf8"),
                            (Encoding::Utf16Le, "search.encoding.utf16le"),
                            (Encoding::Utf16Be, "search.encoding.utf16be"),
                            (Encoding::Windows1251, "search.encoding.cp1251"),
                            (Encoding::Windows1252, "search.encoding.cp1252"),
                            (Encoding::Dos866, "search.encoding.cp866"),
                            (Encoding::Koi8R, "search.encoding.koi8r"),
                        ],
                        r.encoding,
                        |r, v| r.encoding = v,
                        cx,
                    )),
            )
            .when(!r.without_text, |d| {
                d.child(
                    row()
                        .flex_wrap()
                        .child(self.toggle(
                            "search.scope.documents",
                            r.documents,
                            |r| r.documents = !r.documents,
                            cx,
                        ))
                        .child(self.toggle(
                            "search.content.negative",
                            r.negative,
                            |r| r.negative = !r.negative,
                            cx,
                        ))
                        .child(self.toggle(
                            "search.content.hex",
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
                            "search.content.escapes",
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
                        "search.content.hex_hint"
                    } else if r.text_regex {
                        "search.names.regex_hint"
                    } else {
                        "search.content.text_hint"
                    },
                    cx,
                ))
            })
    }

    fn limits(&self, cx: &Context<Self>) -> Div {
        use SizeComparison::*;
        let r = self.rules;
        let kind = group("search.size.title", cx).child(row().flex_wrap().child(self.picker(
            "search.size.object",
            &[
                (ObjectKind::Any, "search.size.any_kind"),
                (ObjectKind::Files, "search.size.only_files"),
                (ObjectKind::Folders, "search.size.only_folders"),
            ],
            r.kind,
            |r, v| r.kind = v,
            cx,
        )));
        let dates = group("search.date.modified", cx)
            .child(row().child(self.input(7, cx)).child(self.input(8, cx)))
            .child(
                row()
                    .child(div().w_32().child(label("search.date.recent")))
                    .child(self.input(9, cx))
                    .child(self.picker(
                        "search.date.age_unit",
                        AGE,
                        r.age_unit,
                        |r, v| r.age_unit = v,
                        cx,
                    )),
            )
            .child(
                row()
                    .child(div().w_32().child(label("search.date.older")))
                    .child(self.input(10, cx))
                    .child(self.picker(
                        "search.date.older_unit",
                        AGE,
                        r.older_unit,
                        |r, v| r.older_unit = v,
                        cx,
                    )),
            )
            .child(note("search.date.dates_hint", cx));
        let kind = kind.child(
            row()
                .flex_wrap()
                .child(self.picker(
                    "search.comparison.compare",
                    &[
                        (Range, "search.comparison.range"),
                        (Equal, "search.comparison.eq"),
                        (Greater, "search.comparison.gt"),
                        (AtLeast, "search.comparison.ge"),
                        (Less, "search.comparison.lt"),
                        (AtMost, "search.comparison.le"),
                    ],
                    r.comparison,
                    |r, v| r.comparison = v,
                    cx,
                ))
                .child(
                    row()
                        .flex_basis(rems(10.))
                        .flex_grow(1.)
                        .child(self.input(2, cx))
                        .when(r.comparison == Range, |d| d.child(self.input(3, cx))),
                )
                .child(self.picker(
                    "search.size.unit",
                    &[
                        (Units::Bytes, "search.size.bytes"),
                        (Units::KiB, "search.size.kib"),
                        (Units::MiB, "search.size.mib"),
                        (Units::GiB, "search.size.gib"),
                        (Units::TiB, "search.size.tib"),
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
        group("search.attributes.title", cx)
            .child(
                row()
                    .flex_wrap()
                    .child(self.attribute(
                        "search.attributes.hidden",
                        r.hidden,
                        |r, v| r.hidden = v,
                        cx,
                    ))
                    .child(self.attribute(
                        "search.attributes.system",
                        r.system,
                        |r, v| r.system = v,
                        cx,
                    ))
                    .child(self.attribute(
                        "search.attributes.readonly",
                        r.readonly,
                        |r, v| r.readonly = v,
                        cx,
                    )),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(self.attribute(
                        "search.attributes.archive_bit",
                        r.archive_bit,
                        |r, v| r.archive_bit = v,
                        cx,
                    ))
                    .child(self.attribute(
                        "search.attributes.compressed",
                        r.compressed,
                        |r, v| r.compressed = v,
                        cx,
                    ))
                    .child(self.attribute(
                        "search.attributes.encrypted",
                        r.encrypted,
                        |r, v| r.encrypted = v,
                        cx,
                    )),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(self.toggle(
                        "search.attributes.all_entries",
                        r.all_entries,
                        |r| r.all_entries = !r.all_entries,
                        cx,
                    ))
                    .child(note("search.attributes.hint", cx)),
            )
    }

    fn duplicates(&self, cx: &Context<Self>) -> Div {
        let r = self.rules;
        group("search.duplicates.title", cx)
            .child(
                row()
                    .flex_wrap()
                    .child(label("search.duplicates.match_by"))
                    .child(self.toggle(
                        "search.duplicates.name",
                        r.dup_name,
                        |r| r.dup_name = !r.dup_name,
                        cx,
                    ))
                    .child(self.toggle(
                        "search.duplicates.size",
                        r.dup_size,
                        |r| r.dup_size = !r.dup_size,
                        cx,
                    ))
                    .child(self.toggle(
                        "search.duplicates.time",
                        r.dup_time,
                        |r| r.dup_time = !r.dup_time,
                        cx,
                    ))
                    .child(self.toggle(
                        "search.duplicates.content",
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
                            "search.duplicates.ignore_extension",
                            r.ignore_extension,
                            |r| r.ignore_extension = !r.ignore_extension,
                            cx,
                        )
                        .disabled(!r.dup_name),
                    )
                    .child(self.toggle("search.names.case", r.case, |r| r.case = !r.case, cx)),
            )
            .child(note("search.duplicates.hint", cx))
            .child(note("search.duplicates.plugin_hint", cx))
    }

    pub(crate) fn blank(&self, cx: &App) -> bool {
        if self.index.enabled {
            return false;
        }
        !self.started
            && !self.plugins.enabled
            && self.rules == Rules::default()
            && self.fields.iter().all(|field| field.value(cx).is_empty())
    }

    pub(super) fn criteria(&self, cx: &Context<Self>) -> Div {
        use Section::*;
        let tabs = row()
            .flex_wrap()
            .flex_shrink_0()
            .children(
                [
                    (General, "search.general"),
                    (Advanced, "search.advanced"),
                    (Plugins, "search.plugins"),
                    (Presets, "search.presets"),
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
                        Button::new("search.reset")
                            .small()
                            .compact()
                            .ghost()
                            .label(label("search.reset"))
                            .on_click(cx.listener(|s, _, win, cx| {
                                s.apply_criteria(Criteria::default(), win, cx)
                            })),
                    )
                    .child(
                        Button::new("search-help")
                            .small()
                            .compact()
                            .ghost()
                            .label(label("search.help"))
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
                                    "search.expand_form"
                                } else {
                                    "search.collapse_form"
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
                                .when(self.help_open, |d| d.child(note("search.help_text", cx)))
                                .child(page),
                        ),
                )
            })
    }
}
