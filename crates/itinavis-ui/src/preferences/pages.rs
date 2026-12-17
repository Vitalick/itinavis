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
                (Section::Bars, "toolbar.menus") => "toolbar.menus",
                (
                    Section::Bars,
                    "toolbar.top"
                    | "toolbar.side"
                    | "settings.toolbars.rail"
                    | "settings.toolbars.command"
                    | "toolbar.buttons",
                ) => "settings.toolbars.visibility",
                (Section::Bars, _) => "toolbar.order",
                (Section::Icons, "icons.mode" | "icons.hint") => "settings.groups.display",
                (Section::Icons, "icons.size.list" | "icons.size.tiles") => "icons.size.title",
                (
                    Section::Icons,
                    "icons.shortcuts" | "icons.system_badge" | "files.hidden_badge",
                ) => "icons.overlay",
                (Section::Icons, "icons.rules.title") => "icons.rules.title",
                (Section::Icons, _) => "icons.sources.detail",
                (Section::Listing, "files.design" | "startup.listing") => "settings.groups.layout",
                (
                    Section::Listing,
                    "settings.list.show_hidden"
                    | "settings.list.dim_hidden"
                    | "files.dot_files"
                    | "settings.list.show_system",
                ) => "settings.groups.hidden",
                (Section::Listing, _) => "settings.groups.display",
                (Section::Startup, "startup.ask" | "startup.server" | "startup.use_question") => {
                    "settings.groups.session"
                }
                (Section::Startup, _) => "settings.groups.layout",
                (Section::Tabs, "tabs.options.double_click" | "settings.tabs.legacy") => {
                    "settings.groups.input"
                }
                (Section::Tabs, _) => "settings.groups.display",
                (Section::Marking, "selection.right_button" | "settings.context_menu.title") => {
                    "settings.groups.mouse"
                }
                (Section::Marking, _) => "settings.groups.keys",
                (
                    Section::Navigation,
                    "settings.list.show_path_bar" | "settings.list.crumb_bar",
                ) => "settings.groups.path",
                (Section::Navigation, key)
                    if key == "settings.list.show_status"
                        || key.starts_with("settings.status.") =>
                {
                    "settings.groups.status"
                }
                (Section::Transfers, key) if key.starts_with("transfer.sound.") => {
                    "settings.groups.sound"
                }
                (Section::Transfers, key) if key.starts_with("transfer.notice.") => {
                    "settings.groups.notice"
                }
                (Section::Files, "viewer.document.formats") => "viewer.document.formats",
                (Section::Files, _) => "settings.groups.display",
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
            || label("startup.no_server"),
            |id| {
                self.profiles
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| label("snapshot.missing"))
            },
        );
        let owner = cx.weak_entity();
        let profiles = self.profiles.clone();
        Field::new(
            "startup.server",
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_1()
                .child(label("startup.server"))
                .child(
                    Button::new("startup.server")
                        .label(name)
                        .dropdown_caret(true)
                        .dropdown_menu(move |mut menu, _, _| {
                            for (id, name) in std::iter::once((None, label("startup.no_server")))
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
        let inline = matches!(
            key,
            "settings.style.row_role"
                | "font.family"
                | "font.weight"
                | "colors.ink"
                | "colors.fill"
        );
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
                .map_or_else(|| label("import.default"), |(key, _)| label(key));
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
                    "settings.language",
                    [("settings.english", "en"), ("settings.russian", "ru")],
                    draft.language,
                    |p, v| p.draft.language = v,
                    cx,
                ),
                self.choice(
                    "settings.theme",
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
                            "startup.ask",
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
                            "startup.use_question",
                            [
                                ("startup.mode.files", WorkMode::Files),
                                ("startup.mode.ssh", WorkMode::Ssh),
                                ("startup.mode.both", WorkMode::Both),
                                ("startup.mode.local", WorkMode::Local),
                                ("startup.mode.local_both", WorkMode::LocalBoth),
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
                        "startup.navigation_question",
                        [
                            ("navigation.mode.panels", Navigation::Panels),
                            ("navigation.mode.tree", Navigation::Tree),
                            ("navigation.mode.columns", Navigation::Columns),
                        ],
                        draft.startup.navigation,
                        |p, v| p.draft.startup.navigation = v,
                        cx,
                    )
                    .hint("layout.launch_hint", cx),
                    self.check(
                        "settings.reset_layout",
                        self.reset_layout,
                        |p, v| p.reset_layout = v,
                        cx,
                    ),
                ]);
                fields
            }
            Section::Tabs => vec![
                self.check(
                    "settings.tabs.show",
                    draft.show_tabs,
                    |p, v| p.draft.show_tabs = v,
                    cx,
                ),
                self.check(
                    "tabs.options.bottom",
                    draft.tab_bar.bottom,
                    |p, v| p.draft.tab_bar.bottom = v,
                    cx,
                ),
                self.check(
                    "tabs.options.hide_single",
                    draft.tab_bar.hide_single,
                    |p, v| p.draft.tab_bar.hide_single = v,
                    cx,
                ),
                self.choice(
                    "tabs.options.width",
                    [
                        ("tabs.options.equal", crate::settings::TabWidth::Equal),
                        ("tabs.options.fixed", crate::settings::TabWidth::Fixed),
                        ("tabs.options.fit", crate::settings::TabWidth::Title),
                    ],
                    draft.tab_bar.width,
                    |p, v| p.draft.tab_bar.width = v,
                    cx,
                ),
                self.choice(
                    "tabs.options.double_click",
                    [
                        ("tabs.options.ignore", crate::settings::DoubleClick::None),
                        ("tabs.close", crate::settings::DoubleClick::Close),
                        ("tabs.duplicate", crate::settings::DoubleClick::Duplicate),
                        ("tabs.detach", crate::settings::DoubleClick::Move),
                    ],
                    draft.tab_bar.double_click,
                    |p, v| p.draft.tab_bar.double_click = v,
                    cx,
                ),
                self.check(
                    "settings.tabs.legacy",
                    draft.legacy_pane_keys,
                    |p, v| p.draft.legacy_pane_keys = v,
                    cx,
                ),
            ],
            Section::Icons => self.icon_fields(cx),
            Section::Listing => {
                let columns = self.columns().local;
                let mut fields = vec![
                    self.pane_check("files.view.compact", |o| &mut o.compact, cx),
                    self.pane_check("files.view.exact", |o| &mut o.exact_bytes, cx),
                    self.pane_check("files.brackets", |o| &mut o.brackets, cx),
                    self.pane_check("files.suffix_dir", |o| &mut o.trailing_separator, cx),
                    self.choice(
                        "files.design",
                        FileDesign::ALL.map(|design| (design.label_key(), design)),
                        self.options().design,
                        |p, v| p.edit(|o| o.design = v),
                        cx,
                    ),
                    self.choice(
                        "startup.listing",
                        [
                            ("menu.items.detailed", (FileLayout::List, false)),
                            ("menu.items.brief", (FileLayout::List, true)),
                            ("files.view.small_icons", (FileLayout::SmallIcons, false)),
                            ("files.view.large_icons", (FileLayout::LargeIcons, false)),
                            ("files.view.gallery", (FileLayout::Gallery, false)),
                        ],
                        (columns.layout, columns.brief),
                        |p, (layout, brief)| p.set_listing(layout, brief),
                        cx,
                    ),
                    self.pane_check("settings.list.show_hidden", |o| &mut o.show_hidden, cx),
                    self.pane_check(
                        "settings.list.dim_hidden",
                        |o| &mut o.selection.dim_hidden,
                        cx,
                    ),
                ];
                if cfg!(windows) {
                    fields.push(self.pane_check("files.dot_files", |o| &mut o.show_dots, cx));
                    fields.push(self.pane_check(
                        "settings.list.show_system",
                        |o| &mut o.show_system,
                        cx,
                    ));
                }
                fields.push(self.units_field(cx));
                fields
            }
            Section::Selection => vec![
                self.choice(
                    "settings.style.row_role",
                    [
                        ("settings.style.cursor_row", Role::Cursor),
                        ("settings.style.marked_row", Role::Marked),
                        ("settings.style.both_row", Role::Both),
                    ],
                    self.role,
                    |p, v| p.role = v,
                    cx,
                ),
                self.style_choice(
                    "font.family",
                    [("font.ui", false), ("font.monospace", true)],
                    |s| &mut s.mono,
                    cx,
                ),
                self.style_choice(
                    "font.weight",
                    [
                        ("font.normal", Weight::Normal),
                        ("font.semibold", Weight::Semibold),
                        ("font.bold", Weight::Bold),
                    ],
                    |s| &mut s.weight,
                    cx,
                ),
                self.style_choice(
                    "colors.ink",
                    [
                        ("colors.main", Ink::Text),
                        ("colors.accent", Ink::Link),
                        ("colors.muted", Ink::Muted),
                    ],
                    |s| &mut s.ink,
                    cx,
                ),
                self.style_choice(
                    "colors.fill",
                    [
                        ("colors.plain", Fill::Plain),
                        ("colors.subtle", Fill::Subtle),
                        ("colors.highlight", Fill::Highlight),
                    ],
                    |s| &mut s.fill,
                    cx,
                ),
            ],
            Section::Marking => vec![
                self.choice(
                    "selection.right_button",
                    [
                        ("selection.right_menu", false),
                        ("selection.right_marks", true),
                    ],
                    self.options().right_button_marks,
                    |p, v| p.edit(|o| o.right_button_marks = v),
                    cx,
                )
                .hint("selection.right_marks_hint", cx),
                #[cfg(windows)]
                self.choice(
                    "settings.context_menu.title",
                    [
                        ("settings.context_menu.shell", true),
                        ("settings.context_menu.app", false),
                    ],
                    self.options().system_context_menu,
                    |p, v| p.edit(|o| o.system_context_menu = v),
                    cx,
                )
                .hint("settings.context_menu.hint", cx),
                self.choice(
                    "usage.folder.space",
                    [
                        (
                            "usage.folder.space_mark_measure",
                            FolderSpace::MarkAndMeasure,
                        ),
                        ("usage.folder.space_mark", FolderSpace::Mark),
                        ("usage.folder.space_measure", FolderSpace::Measure),
                    ],
                    self.options().folder_space,
                    |p, v| p.edit(|o| o.folder_space = v),
                    cx,
                )
                .hint("selection.range_hint", cx),
                self.pane_check(
                    "usage.auto_measure_remote",
                    |o| &mut o.auto_measure_remote,
                    cx,
                ),
            ],
            Section::Navigation => vec![
                self.pane_check("settings.list.show_path_bar", |o| &mut o.show_path, cx),
                self.pane_check("settings.list.crumb_bar", |o| &mut o.breadcrumbs, cx),
                self.pane_check("settings.list.show_status", |o| &mut o.status_bar, cx),
                self.pane_check("settings.status.name", |o| &mut o.status_fields.name, cx),
                self.pane_check(
                    "settings.status.counts",
                    |o| &mut o.status_fields.counts,
                    cx,
                ),
                self.pane_check("settings.status.total", |o| &mut o.status_fields.total, cx),
                self.pane_check("settings.status.size", |o| &mut o.status_fields.size, cx),
                self.pane_check(
                    "settings.status.metadata",
                    |o| &mut o.status_fields.metadata,
                    cx,
                ),
                self.pane_check("settings.status.hints", |o| &mut o.status_fields.hints, cx),
                self.pane_check("navigation.parent_at_root", |o| &mut o.parent_at_root, cx),
                self.choice(
                    "navigation.left_key",
                    [("navigation.first_row", false), ("navigation.root", true)],
                    self.options().left_to_root,
                    |p, value| p.edit(|o| o.left_to_root = value),
                    cx,
                )
                .hint("navigation.left_hint", cx),
                self.choice(
                    "pane.navigation",
                    [
                        ("import.default", None),
                        ("navigation.mode.panels", Some(Navigation::Panels)),
                        ("navigation.mode.tree", Some(Navigation::Tree)),
                        ("navigation.mode.columns", Some(Navigation::Columns)),
                    ],
                    self.options().navigation,
                    |p, v| p.edit(|o| o.navigation = v),
                    cx,
                ),
            ],
            Section::Drives => vec![
                self.choice(
                    "drives.labels",
                    [
                        (
                            if cfg!(target_os = "macos") {
                                "drives.format.id"
                            } else {
                                "drives.format.let"
                            },
                            DriveLabels::Letter,
                        ),
                        (
                            if cfg!(target_os = "macos") {
                                "drives.format.id_name"
                            } else {
                                "drives.format.let_name"
                            },
                            DriveLabels::LetterName,
                        ),
                        ("drives.format.icon_name", DriveLabels::IconName),
                    ],
                    self.options().drive_labels,
                    |p, v| p.edit(|o| o.drive_labels = v),
                    cx,
                ),
                self.pane_check("settings.drives.bar", |o| &mut o.drive_bar, cx),
                self.pane_check("settings.drives.selector", |o| &mut o.drive_selector, cx),
                self.pane_check("settings.drives.always_root", |o| &mut o.always_root, cx)
                    .hint("settings.drives.root_hint", cx),
            ],
            Section::Transfers => self.transfer_page(cx),
            Section::Bars => self.bar_page(cx),
            Section::Columns => self.column_page(cx),
            Section::Servers => self.server_page(cx),
            Section::Import => self.import_page(cx),
            Section::Files => self.viewer_fields(cx),
            Section::Associations => vec![
                self.check(
                    "viewer.document.plugins",
                    draft.viewers.external,
                    |p, value| p.draft.viewers.external = value,
                    cx,
                ),
                Field {
                    keys: vec![
                        "associations.editor",
                        "associations.extensions",
                        "associations.add",
                        "associations.program",
                        "associations.text",
                        "associations.blocks",
                        "associations.syntax",
                        "viewer.document.plugins",
                        "associations.hint",
                        "associations.pick",
                        "terminal.local.program_path",
                    ],
                    element: self.associations.clone().into_any_element(),
                },
            ],
            Section::Terminal => {
                use terminal::Bell;
                let owner = cx.weak_entity();
                let selected = draft.terminal_font.clone();
                let name = selected
                    .clone()
                    .unwrap_or_else(|| label("terminal.options.default"));
                let mut fields = vec![
                    Field::new(
                        "terminal.options.font",
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(label("terminal.options.font"))
                            .child(
                                Button::new("terminal.options.font")
                                    .small()
                                    .w_full()
                                    .accessibility_label(format!(
                                        "{} · {name}",
                                        label("terminal.options.font")
                                    ))
                                    .label(name)
                                    .dropdown_caret(true)
                                    .dropdown_menu(move |mut menu, _, cx| {
                                        let names = terminal::Appearance::installed(cx);
                                        for value in
                                            std::iter::once(None).chain(names.into_iter().map(Some))
                                        {
                                            let owner = owner.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(value.clone().unwrap_or_else(
                                                    || label("terminal.options.default"),
                                                ))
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
                        "terminal.options.alerts",
                        [
                            ("terminal.options.visual", Bell::Visual),
                            ("terminal.options.audio", Bell::Audio),
                            ("terminal.options.both", Bell::Both),
                            ("terminal.options.none", Bell::Off),
                        ],
                        draft.terminal_bell,
                        |p, mode| p.draft.terminal_bell = mode,
                        cx,
                    ),
                    Field::new(
                        "terminal.options.test",
                        Button::new("terminal.options.test")
                            .small()
                            .label(label("terminal.options.test"))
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
                        "terminal.colors.title",
                        Scheme::ALL.map(|s| (terminal::scheme_label(s), s)),
                        draft.scheme,
                        |p, v| p.draft.scheme = v,
                        cx,
                    )
                    .hint("terminal.colors.hint", cx),
                    Field::new(
                        "terminal.colors.custom",
                        terminal::custom_button(
                            draft.scheme,
                            |p, scheme| p.draft.scheme = scheme,
                            cx,
                        ),
                    ),
                ];
                if self.session.is_some() {
                    fields.push(self.check(
                        "settings.session",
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
