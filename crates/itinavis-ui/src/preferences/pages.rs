use super::*;
use crate::controls::Checkbox;
use crate::startup::FolderMode;
use crate::{settings::Appearance, view::WorkMode};
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_files_ui::{DriveLabels, FileDesign, FileLayout, FolderSpace};
use itinavis_files_ui::{Fill, Ink, Navigation, RowStyle, SelectionStyle, Weight};
use itinavis_terminal::Scheme;
use itinavis_ui_components::DropdownMenu;

/// Keep the search terms with each control, including its alternate values.
pub(super) struct Field {
    keys: Vec<&'static str>,
    pub(super) element: AnyElement,
}

impl Field {
    pub(super) fn new(key: &'static str, element: impl IntoElement) -> Self {
        Self {
            keys: vec![key],
            element: element.into_any_element(),
        }
    }

    pub(super) fn labelled(mut self) -> Self {
        self.element = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label(self.keys[0]))
            .child(self.element)
            .into_any_element();
        self
    }

    pub(super) fn matches(&self, query: &str) -> bool {
        self.keys
            .iter()
            .any(|key| label(key).to_lowercase().contains(query))
    }

    pub(super) fn hint(mut self, key: &'static str, cx: &App) -> Self {
        self.keys.push(key);
        self.element = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.element)
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(key)),
            )
            .into_any_element();
        self
    }
}

impl Role {
    fn style(self, s: &mut SelectionStyle) -> &mut RowStyle {
        match self {
            Self::Cursor => &mut s.cursor,
            Self::Marked => &mut s.marked,
            Self::Both => &mut s.both,
        }
    }
}

impl Preferences {
    pub(super) fn grouped_fields(&self, rows: Vec<Field>, compact: bool, cx: &App) -> Vec<Div> {
        // Keep the search order, collecting adjacent settings under one heading.
        let mut blocks: Vec<(&str, Vec<AnyElement>)> = Vec::new();
        for row in rows {
            let group = match (self.section, row.keys[0]) {
                (Section::Bars, "bar_menus") => "bar_menus",
                (
                    Section::Bars,
                    "top_bar" | "side_bar" | "pref_rail" | "pref_command" | "buttons",
                ) => "pref_visibility",
                (Section::Bars, _) => "bar_order",
                (Section::Icons, "icons_mode" | "icons_hint") => "pref_display_group",
                (Section::Icons, "icons_list" | "icons_tiles") => "icons_sizes",
                (Section::Icons, "icons_shortcuts" | "icons_system_badge" | "hidden_badge") => {
                    "icons_overlay"
                }
                (Section::Icons, "icons_rules") => "icons_rules",
                (Section::Icons, _) => "icons_detail",
                (Section::Listing, "file_design" | "startup_listing") => "pref_layout_group",
                (Section::Listing, "show_hidden" | "dim_hidden" | "dot_files" | "show_system") => {
                    "pref_hidden_group"
                }
                (Section::Listing, _) => "pref_display_group",
                (Section::Startup, "ask_at_start" | "start_server" | "use_question") => {
                    "pref_session_group"
                }
                (Section::Startup, _) => "pref_layout_group",
                (Section::Tabs, "tab_double_click" | "pref_legacy") => "pref_input_group",
                (Section::Tabs, _) => "pref_display_group",
                (Section::Marking, "right_button" | "pref_context") => "pref_mouse_group",
                (Section::Marking, _) => "pref_keys_group",
                (Section::Navigation, "show_path_bar" | "crumb_bar") => "pref_path_group",
                (Section::Navigation, key)
                    if key == "show_status" || key.starts_with("status_") =>
                {
                    "pref_status_group"
                }
                (Section::Transfers, key) if key.starts_with("tx_sound") => "pref_sound_group",
                (Section::Transfers, key)
                    if key.starts_with("tx_notice") || key == "tx_duration" =>
                {
                    "pref_notice_group"
                }
                (Section::Files, "doc_formats") => "doc_formats",
                (Section::Files, _) => "pref_display_group",
                _ => "",
            };
            if let Some((name, fields)) = blocks.last_mut()
                && *name == group
            {
                fields.push(row.element);
            } else {
                blocks.push((group, vec![row.element]));
            }
        }
        let theme = cx.theme();
        blocks
            .into_iter()
            .map(|(key, fields)| {
                let block = div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_shrink_0()
                    .gap_3()
                    .when(compact, |d| d.gap_2());
                if self.section == Section::Selection {
                    return block.children(fields);
                }
                block
                    .rounded_md()
                    .border_1()
                    .border_color(theme.table_row_border)
                    .bg(theme.group_box)
                    .p_3()
                    .when(compact, |d| d.p_2())
                    .when(!key.is_empty(), |d| {
                        d.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .pb_2()
                                .border_b_1()
                                .border_color(theme.table_row_border)
                                .child(label(key)),
                        )
                    })
                    .children(fields)
            })
            .collect()
    }

    fn profile_field(&self, cx: &Context<Self>) -> Field {
        let selected = self.draft.startup_profile;
        let name = selected.map_or_else(
            || label("no_start_server"),
            |id| {
                self.profiles
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| label("snapshot_missing"))
            },
        );
        let owner = cx.weak_entity();
        let profiles = self.profiles.clone();
        Field::new(
            "start_server",
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_1()
                .child(label("start_server"))
                .child(
                    Button::new("start_server")
                        .label(name)
                        .dropdown_caret(true)
                        .dropdown_menu(move |mut menu, _, _| {
                            for (id, name) in std::iter::once((None, label("no_start_server")))
                                .chain(profiles.iter().map(|(i, n)| (Some(*i), n.clone())))
                            {
                                let owner = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(name).checked(selected == id).on_click(
                                        move |_, _, cx| {
                                            let _ = owner.update(cx, |p, cx| {
                                                p.draft.startup_profile = id;
                                                p.draft.ask_at_start = false;
                                                if id.is_some()
                                                    && !matches!(
                                                        p.draft.startup.mode,
                                                        WorkMode::Both | WorkMode::Ssh
                                                    )
                                                {
                                                    p.draft.startup.mode = WorkMode::Both;
                                                }
                                                cx.notify();
                                            });
                                        },
                                    ),
                                );
                            }
                            menu.scrollable(true)
                        }),
                ),
        )
    }

    pub(super) fn check(
        &self,
        key: &'static str,
        checked: bool,
        change: impl Fn(&mut Self, bool) + 'static,
        cx: &Context<Self>,
    ) -> Field {
        Field::new(
            key,
            Checkbox::new(key)
                .label(label(key))
                .checked(checked)
                .on_change(cx.listener(move |form, value, _, cx| {
                    change(form, *value);
                    cx.notify();
                })),
        )
    }

    pub(super) fn pane_check(
        &self,
        key: &'static str,
        field: fn(&mut PaneOptions) -> &mut bool,
        cx: &Context<Self>,
    ) -> Field {
        self.check(
            key,
            *field(&mut self.options()),
            move |p, value| p.edit(|o| *field(o) = value),
            cx,
        )
    }

    pub(super) fn choice<T: Copy + PartialEq + 'static, const N: usize>(
        &self,
        key: &'static str,
        choices: [(&'static str, T); N],
        selected: T,
        change: impl Fn(&mut Self, T) + 'static,
        cx: &Context<Self>,
    ) -> Field {
        let inline = matches!(key, "row_role" | "family" | "weight" | "ink" | "fill");
        let caption = div()
            .text_color(cx.theme().muted_foreground)
            .child(label(key));
        let row = if inline {
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(caption.w(rems(6.5)).flex_shrink_0())
                .child(
                    RadioGroup::horizontal(key)
                        .selected_index(choices.iter().position(|(_, v)| *v == selected))
                        .children(choices.map(|(key, _)| Radio::new(key).label(label(key))))
                        .on_change(cx.listener(move |form, ix: &usize, _, cx| {
                            change(form, choices[*ix].1);
                            cx.notify();
                        })),
                )
        } else {
            let owner = cx.weak_entity();
            let change = std::rc::Rc::new(change);
            let name = choices
                .iter()
                .find(|(_, value)| *value == selected)
                .map_or_else(|| label("import_default"), |(key, _)| label(key));
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .child(caption)
                .child(
                    Button::new(key)
                        .small()
                        .w_full()
                        .accessibility_label(format!("{} · {name}", label(key)))
                        .label(name)
                        .dropdown_caret(true)
                        .dropdown_menu(move |mut menu, _, _| {
                            for (option, value) in choices {
                                let owner = owner.clone();
                                let change = change.clone();
                                menu = menu.item(
                                    PopupMenuItem::element(move |_, _| {
                                        div()
                                            .id(option)
                                            .test_support()
                                            .truncate()
                                            .child(label(option))
                                    })
                                    .accessibility_label(label(option))
                                    .checked(value == selected)
                                    .on_click(
                                        move |_, win, cx| {
                                            let _ = owner.update(cx, |form, cx| {
                                                let before =
                                                    (form.draft.language, form.draft.appearance);
                                                change(form, value);
                                                if before
                                                    != (form.draft.language, form.draft.appearance)
                                                {
                                                    form.preview(win, cx);
                                                }
                                                cx.notify();
                                            });
                                        },
                                    ),
                                );
                            }
                            menu.scrollable(true)
                        }),
                )
        };
        let mut field = Field::new(key, row);
        field.keys.extend(choices.map(|(key, _)| key));
        field
    }

    fn style_choice<T: Copy + PartialEq + 'static, const N: usize>(
        &self,
        key: &'static str,
        choices: [(&'static str, T); N],
        field: fn(&mut RowStyle) -> &mut T,
        cx: &Context<Self>,
    ) -> Field {
        let role = self.role;
        let selected = *field(role.style(&mut self.options().selection));
        self.choice(
            key,
            choices,
            selected,
            move |p, value| {
                p.edit(|o| *field(role.style(&mut o.selection)) = value);
            },
            cx,
        )
    }

    pub(super) fn fields(&self, section: Section, cx: &Context<Self>) -> Vec<Field> {
        let draft = &self.draft;
        match section {
            Section::General => vec![
                self.choice(
                    "pref_language",
                    [("pref_english", "en"), ("pref_russian", "ru")],
                    draft.language,
                    |p, v| p.draft.language = v,
                    cx,
                ),
                self.choice(
                    "pref_theme",
                    [Appearance::System, Appearance::Light, Appearance::Dark].map(|a| (a.key(), a)),
                    draft.appearance,
                    |p, value| p.draft.appearance = value,
                    cx,
                ),
            ],
            Section::Plugins | Section::PluginOptions => Vec::new(),
            Section::Startup => {
                let mut fields = self.opening_fields(cx);
                if draft.opening() == Some(FolderMode::Current)
                    || draft.ask_at_start
                    || draft.startup_profile.is_some()
                    || draft.startup.mode != WorkMode::Files
                {
                    fields.extend([
                        self.check(
                            "ask_at_start",
                            draft.ask_at_start,
                            |p, v| {
                                p.draft.ask_at_start = v;
                                if v {
                                    p.draft.startup_profile = None;
                                    p.draft.restore_layout = false;
                                    p.draft.startup_folders.mode = FolderMode::Current;
                                }
                            },
                            cx,
                        ),
                        self.profile_field(cx),
                        self.choice(
                            "use_question",
                            [
                                ("mode_files", WorkMode::Files),
                                ("mode_ssh", WorkMode::Ssh),
                                ("mode_both", WorkMode::Both),
                                ("mode_local", WorkMode::Local),
                                ("mode_local_both", WorkMode::LocalBoth),
                            ],
                            draft.startup.mode,
                            |p, v| {
                                p.draft.startup.mode = v;
                                p.draft.ask_at_start = false;
                                if matches!(
                                    v,
                                    WorkMode::Local | WorkMode::LocalBoth | WorkMode::Files
                                ) {
                                    p.draft.startup_profile = None;
                                }
                            },
                            cx,
                        ),
                    ]);
                }
                fields.extend([
                    self.choice(
                        "navigation_question",
                        [
                            ("nav_panels", Navigation::Panels),
                            ("nav_tree", Navigation::Tree),
                            ("nav_columns", Navigation::Columns),
                        ],
                        draft.startup.navigation,
                        |p, v| p.draft.startup.navigation = v,
                        cx,
                    )
                    .hint("next_launch_hint", cx),
                    self.check(
                        "pref_reset_layout",
                        self.reset_layout,
                        |p, v| p.reset_layout = v,
                        cx,
                    ),
                ]);
                fields
            }
            Section::Tabs => vec![
                self.check(
                    "pref_show_tabs",
                    draft.show_tabs,
                    |p, v| p.draft.show_tabs = v,
                    cx,
                ),
                self.check(
                    "tab_bottom",
                    draft.tab_bar.bottom,
                    |p, v| p.draft.tab_bar.bottom = v,
                    cx,
                ),
                self.check(
                    "tab_hide_single",
                    draft.tab_bar.hide_single,
                    |p, v| p.draft.tab_bar.hide_single = v,
                    cx,
                ),
                self.choice(
                    "tab_width",
                    [
                        ("tab_equal", crate::settings::TabWidth::Equal),
                        ("tab_fixed", crate::settings::TabWidth::Fixed),
                        ("tab_fit", crate::settings::TabWidth::Title),
                    ],
                    draft.tab_bar.width,
                    |p, v| p.draft.tab_bar.width = v,
                    cx,
                ),
                self.choice(
                    "tab_double_click",
                    [
                        ("tab_ignore", crate::settings::DoubleClick::None),
                        ("tab_close", crate::settings::DoubleClick::Close),
                        ("tab_duplicate", crate::settings::DoubleClick::Duplicate),
                        ("tab_detach", crate::settings::DoubleClick::Move),
                    ],
                    draft.tab_bar.double_click,
                    |p, v| p.draft.tab_bar.double_click = v,
                    cx,
                ),
                self.check(
                    "pref_legacy",
                    draft.legacy_pane_keys,
                    |p, v| p.draft.legacy_pane_keys = v,
                    cx,
                ),
            ],
            Section::Icons => self.icon_fields(cx),
            Section::Listing => {
                let columns = self.columns().local;
                let mut fields = vec![
                    self.pane_check("compact", |o| &mut o.compact, cx),
                    self.pane_check("exact", |o| &mut o.exact_bytes, cx),
                    self.pane_check("brackets", |o| &mut o.brackets, cx),
                    self.pane_check("suffix_dir", |o| &mut o.trailing_separator, cx),
                    self.choice(
                        "file_design",
                        FileDesign::ALL.map(|design| (design.label_key(), design)),
                        self.options().design,
                        |p, v| p.edit(|o| o.design = v),
                        cx,
                    ),
                    self.choice(
                        "startup_listing",
                        [
                            ("menu_detailed", (FileLayout::List, false)),
                            ("menu_brief", (FileLayout::List, true)),
                            ("view_small_icons", (FileLayout::SmallIcons, false)),
                            ("view_large_icons", (FileLayout::LargeIcons, false)),
                            ("view_gallery", (FileLayout::Gallery, false)),
                        ],
                        (columns.layout, columns.brief),
                        |p, (layout, brief)| p.set_listing(layout, brief),
                        cx,
                    ),
                    self.pane_check("show_hidden", |o| &mut o.show_hidden, cx),
                    self.pane_check("dim_hidden", |o| &mut o.selection.dim_hidden, cx),
                ];
                if cfg!(windows) {
                    fields.push(self.pane_check("dot_files", |o| &mut o.show_dots, cx));
                    fields.push(self.pane_check("show_system", |o| &mut o.show_system, cx));
                }
                fields.push(self.units_field(cx));
                fields
            }
            Section::Selection => vec![
                self.choice(
                    "row_role",
                    [
                        ("cursor_row", Role::Cursor),
                        ("marked_row", Role::Marked),
                        ("both_row", Role::Both),
                    ],
                    self.role,
                    |p, v| p.role = v,
                    cx,
                ),
                self.style_choice(
                    "family",
                    [("ui_font", false), ("mono_font", true)],
                    |s| &mut s.mono,
                    cx,
                ),
                self.style_choice(
                    "weight",
                    [
                        ("normal", Weight::Normal),
                        ("semibold", Weight::Semibold),
                        ("bold", Weight::Bold),
                    ],
                    |s| &mut s.weight,
                    cx,
                ),
                self.style_choice(
                    "ink",
                    [
                        ("main_ink", Ink::Text),
                        ("accent_ink", Ink::Link),
                        ("muted_ink", Ink::Muted),
                    ],
                    |s| &mut s.ink,
                    cx,
                ),
                self.style_choice(
                    "fill",
                    [
                        ("plain", Fill::Plain),
                        ("subtle", Fill::Subtle),
                        ("highlight", Fill::Highlight),
                    ],
                    |s| &mut s.fill,
                    cx,
                ),
            ],
            Section::Marking => vec![
                self.choice(
                    "right_button",
                    [("right_menu", false), ("right_marks", true)],
                    self.options().right_button_marks,
                    |p, v| p.edit(|o| o.right_button_marks = v),
                    cx,
                )
                .hint("right_marks_hint", cx),
                #[cfg(windows)]
                self.choice(
                    "pref_context",
                    [("pref_context_shell", true), ("pref_context_app", false)],
                    self.options().system_context_menu,
                    |p, v| p.edit(|o| o.system_context_menu = v),
                    cx,
                )
                .hint("pref_context_hint", cx),
                self.choice(
                    "folder_space",
                    [
                        ("folder_space_mark_measure", FolderSpace::MarkAndMeasure),
                        ("folder_space_mark", FolderSpace::Mark),
                        ("folder_space_measure", FolderSpace::Measure),
                    ],
                    self.options().folder_space,
                    |p, v| p.edit(|o| o.folder_space = v),
                    cx,
                )
                .hint("mark_range_hint", cx),
                self.pane_check("auto_measure_remote", |o| &mut o.auto_measure_remote, cx),
            ],
            Section::Navigation => vec![
                self.pane_check("show_path_bar", |o| &mut o.show_path, cx),
                self.pane_check("crumb_bar", |o| &mut o.breadcrumbs, cx),
                self.pane_check("show_status", |o| &mut o.status_bar, cx),
                self.pane_check("status_name", |o| &mut o.status_fields.name, cx),
                self.pane_check("status_counts", |o| &mut o.status_fields.counts, cx),
                self.pane_check("status_total", |o| &mut o.status_fields.total, cx),
                self.pane_check("status_size", |o| &mut o.status_fields.size, cx),
                self.pane_check("status_metadata", |o| &mut o.status_fields.metadata, cx),
                self.pane_check("status_hints", |o| &mut o.status_fields.hints, cx),
                self.pane_check("parent_at_root", |o| &mut o.parent_at_root, cx),
                self.choice(
                    "left_key",
                    [("first_row", false), ("root", true)],
                    self.options().left_to_root,
                    |p, value| p.edit(|o| o.left_to_root = value),
                    cx,
                )
                .hint("left_hint", cx),
                self.choice(
                    "pane_navigation",
                    [
                        ("import_default", None),
                        ("nav_panels", Some(Navigation::Panels)),
                        ("nav_tree", Some(Navigation::Tree)),
                        ("nav_columns", Some(Navigation::Columns)),
                    ],
                    self.options().navigation,
                    |p, v| p.edit(|o| o.navigation = v),
                    cx,
                ),
            ],
            Section::Drives => vec![
                self.choice(
                    "drive_labels",
                    [
                        (
                            if cfg!(target_os = "macos") {
                                "drive_id"
                            } else {
                                "drive_let"
                            },
                            DriveLabels::Letter,
                        ),
                        (
                            if cfg!(target_os = "macos") {
                                "drive_id_name"
                            } else {
                                "drive_let_name"
                            },
                            DriveLabels::LetterName,
                        ),
                        ("drive_icon_name", DriveLabels::IconName),
                    ],
                    self.options().drive_labels,
                    |p, v| p.edit(|o| o.drive_labels = v),
                    cx,
                ),
                self.pane_check("pref_drive_bar", |o| &mut o.drive_bar, cx),
                self.pane_check("pref_drive_selector", |o| &mut o.drive_selector, cx),
                self.pane_check("pref_always_root", |o| &mut o.always_root, cx)
                    .hint("pref_root_hint", cx),
            ],
            Section::Transfers => self.transfer_page(cx),
            Section::Bars => self.bar_page(cx),
            Section::Columns => self.column_page(cx),
            Section::Servers => self.server_page(cx),
            Section::Import => self.import_page(cx),
            Section::Files => self.viewer_fields(cx),
            Section::Associations => vec![
                self.check(
                    "doc_plugins",
                    draft.viewers.external,
                    |p, value| p.draft.viewers.external = value,
                    cx,
                ),
                Field {
                    keys: vec![
                        "association_editor",
                        "association_extensions",
                        "association_add",
                        "association_program",
                        "association_text",
                        "association_blocks",
                        "association_syntax",
                        "doc_plugins",
                        "association_hint",
                        "association_pick",
                        "local_program_path",
                    ],
                    element: self.associations.clone().into_any_element(),
                },
            ],
            Section::Terminal => {
                use terminal::Bell;
                let owner = cx.weak_entity();
                let selected = draft.terminal_font.clone();
                let name = selected.clone().unwrap_or_else(|| label("term_default"));
                let mut fields = vec![
                    Field::new(
                        "term_font",
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(label("term_font"))
                            .child(
                                Button::new("term_font")
                                    .small()
                                    .w_full()
                                    .accessibility_label(format!("{} · {name}", label("term_font")))
                                    .label(name)
                                    .dropdown_caret(true)
                                    .dropdown_menu(move |mut menu, _, cx| {
                                        let names = terminal::Appearance::installed(cx);
                                        for value in
                                            std::iter::once(None).chain(names.into_iter().map(Some))
                                        {
                                            let owner = owner.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(
                                                    value
                                                        .clone()
                                                        .unwrap_or_else(|| label("term_default")),
                                                )
                                                .checked(selected == value)
                                                .on_click(move |_, _, cx| {
                                                    let _ = owner.update(cx, |p, cx| {
                                                        p.draft.terminal_font.clone_from(&value);
                                                        cx.notify();
                                                    });
                                                }),
                                            );
                                        }
                                        menu
                                    }),
                            ),
                    ),
                    self.choice(
                        "term_alerts",
                        [
                            ("term_visual", Bell::Visual),
                            ("term_audio", Bell::Audio),
                            ("term_both", Bell::Both),
                            ("term_none", Bell::Off),
                        ],
                        draft.terminal_bell,
                        |p, mode| p.draft.terminal_bell = mode,
                        cx,
                    ),
                    Field::new(
                        "term_test",
                        Button::new("term_test")
                            .small()
                            .label(label("term_test"))
                            .disabled(draft.terminal_bell == Bell::Off)
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.draft.terminal_bell.preview(cx);
                                if p.draft.terminal_bell.visual() {
                                    p.preview_bell = true;
                                    cx.notify();
                                    cx.spawn(async move |entity, cx| {
                                        cx.background_executor().timer(terminal::FLASH).await;
                                        let _ = entity.update(cx, |p, cx| {
                                            p.preview_bell = false;
                                            cx.notify();
                                        });
                                    })
                                    .detach();
                                }
                            })),
                    ),
                    self.choice(
                        "terminal_colors",
                        Scheme::ALL.map(|s| (s.key(), s)),
                        draft.scheme,
                        |p, v| p.draft.scheme = v,
                        cx,
                    )
                    .hint("new_session_colors", cx),
                    Field::new(
                        "terminal_custom",
                        terminal::custom_button(
                            draft.scheme,
                            |p, scheme| p.draft.scheme = scheme,
                            cx,
                        ),
                    ),
                ];
                if self.session.is_some() {
                    fields.push(self.check(
                        "pref_session",
                        self.update_session,
                        |p, v| p.update_session = v,
                        cx,
                    ));
                }
                fields
            }
        }
    }
}
