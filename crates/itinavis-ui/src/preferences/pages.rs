use super::*;
use crate::controls::Checkbox;
use crate::startup::FolderMode;
use crate::{settings::Appearance, view::WorkMode};
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_files_ui::{DriveLabels, FileDesign, FileLayout, FolderSpace};
use itinavis_files_ui::{Fill, Ink, Navigation, RowStyle, SelectionStyle, Weight};
use itinavis_terminal::Scheme;
use itinavis_ui_components::DropdownMenu;

#[derive(IntoElement)]
struct ScrollSpeedSlider(Entity<SliderState>);

impl RenderOnce for ScrollSpeedSlider {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::base::{Slider, SliderIndicator, SliderTrack};
        use std::cell::Cell;

        // Let the track receive presses on the thumb too, so dragging always
        // focuses the slider for subsequent arrow keys.
        let state = win.use_keyed_state(("scroll-speed", self.0.entity_id()), cx, |_, cx| {
            (cx.focus_handle().tab_stop(true), Cell::new(false))
        });
        let focus = state.read(cx).0.clone();
        let press = state.clone();
        let slider = self.0.clone();
        // Fast drags may only deliver the final position on mouse-up.
        let finish = move |event: &MouseUpEvent, win: &mut Window, cx: &mut App| {
            if event.button == MouseButton::Left && state.read(cx).1.replace(false) {
                slider.update(cx, |state, cx| {
                    state.update_value_by_position(
                        Axis::Horizontal,
                        event.position,
                        false,
                        win,
                        cx,
                    );
                });
            }
        };
        let value = relative(self.0.read(cx).percentage().end);
        let color = cx.theme().tokens.slider_bar;
        let thumb = div()
            .id("scroll-speed-thumb")
            .test_support()
            .absolute()
            .left(value)
            .ml(-rems(0.5))
            .top(-rems(0.3125))
            .size_4()
            .rounded_full()
            .border_1()
            .border_color(color.opacity(0.5))
            .bg(cx.theme().tokens.slider_thumb)
            .when(focus.is_focused(win), |d| {
                d.border_2().border_color(cx.theme().ring)
            });
        Slider::new(&self.0)
            .track_focus(&focus)
            .accessibility_label(label("terminal.options.scroll_speed"))
            .flex_1()
            .min_w_0()
            .px_2()
            .child(
                SliderTrack::new(&self.0)
                    .capture_any_mouse_down(move |event, _, cx| {
                        if event.button == MouseButton::Left {
                            press.read(cx).1.set(true);
                        }
                    })
                    .capture_any_mouse_up(finish.clone())
                    .on_mouse_up_out(MouseButton::Left, finish)
                    .flex()
                    .items_center()
                    .h_6()
                    .w_full()
                    .child(
                        SliderIndicator::new(&self.0)
                            .relative()
                            .w_full()
                            .h_1p5()
                            .rounded_full()
                            .bg(color.opacity(0.2))
                            .child(div().h_full().w(value).rounded_full().bg(color))
                            .child(thumb),
                    ),
            )
    }
}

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
                (Section::Tabs, key) if key.starts_with("settings.tabs.confirm_") => {
                    "settings.tabs.confirmations"
                }
                (Section::Tabs, _) => "settings.groups.display",
                (Section::Marking, key)
                    if key == "selection.right_button"
                        || key.starts_with("settings.context_menu.") =>
                {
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

    #[cfg(target_os = "macos")]
    fn mac_context_menu(&self, cx: &Context<Self>) -> Field {
        self.choice(
            "settings.context_menu.mac_title",
            [
                ("settings.context_menu.app", false),
                ("settings.context_menu.macos", true),
            ],
            self.options().system_context_menu,
            |p, v| p.edit(|o| o.system_context_menu = v),
            cx,
        )
        .hint("settings.context_menu.mac_hint", cx)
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

    fn terminal_font_size_field(&self, cx: &Context<Self>) -> Field {
        use gpui_kit::component::input::NumberInput;

        let title = "terminal.font_size.title";
        let reset = "terminal.font_size.restore";
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(label(title))
            .child(
                div().id(title).test_support().w(rems(7.)).child(
                    NumberInput::new(&self.terminal_font_size)
                        .small()
                        .accessibility_label(label(title))
                        .placeholder(FontSize::DEFAULT.to_string()),
                ),
            )
            .child(label("terminal.font_size.unit"))
            .child(
                Button::new(reset)
                    .small()
                    .ghost()
                    .label(label(reset))
                    .on_click(cx.listener(|form, _, win, cx| {
                        form.set_terminal_font_size(FontSize::DEFAULT, win, cx);
                    })),
            );
        Field {
            keys: vec![title, reset],
            element: row.into_any_element(),
        }
    }

    fn scroll_speed_field(&self, cx: &Context<Self>) -> Field {
        let speed = self.draft.terminal_scroll_speed;
        let manual = speed != ScrollSpeed::System;
        let title = "terminal.options.scroll_speed";
        let modes = ["terminal.options.system", "terminal.options.manual"];
        let mode = RadioGroup::horizontal(title)
            .selected_index(Some(usize::from(manual)))
            .children(modes.map(|key| Radio::new(key).label(label(key))))
            .on_change(cx.listener(|form, index: &usize, _, cx| {
                form.draft.terminal_scroll_speed = if *index == 0 {
                    ScrollSpeed::System
                } else {
                    ScrollSpeed::Percent(form.scroll_speed.read(cx).value().end() as u16)
                };
                cx.notify();
            }));
        let row = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(title)),
            )
            .child(mode)
            .when(manual, |row| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(ScrollSpeedSlider(self.scroll_speed.clone()))
                        .child(
                            div()
                                .w_12()
                                .text_right()
                                .child(format!("{}%", speed.percent())),
                        ),
                )
            });
        Field {
            keys: vec![title, modes[0], modes[1]],
            element: row.into_any_element(),
        }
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
                self.check(
                    "settings.tabs.confirm_close_tab",
                    draft.confirm_close_tab,
                    |p, v| p.draft.confirm_close_tab = v,
                    cx,
                ),
                self.check(
                    "settings.tabs.confirm_close_window",
                    draft.confirm_close_window,
                    |p, v| p.draft.confirm_close_window = v,
                    cx,
                ),
                self.check(
                    "settings.tabs.confirm_quit",
                    draft.confirm_quit,
                    |p, v| p.draft.confirm_quit = v,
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
                #[cfg(target_os = "macos")]
                self.mac_context_menu(cx),
                #[cfg(any(windows, target_os = "linux"))]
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
                .hint(
                    if cfg!(target_os = "linux") {
                        "settings.context_menu.linux_hint"
                    } else {
                        "settings.context_menu.hint"
                    },
                    cx,
                ),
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
                    self.terminal_font_size_field(cx),
                    self.scroll_speed_field(cx),
                    self.check(
                        "terminal.options.alerts",
                        draft.terminal_bell == Bell::Audio,
                        |p, enabled| {
                            p.draft.terminal_bell = if enabled { Bell::Audio } else { Bell::Off }
                        },
                        cx,
                    ),
                    Field::new(
                        "terminal.options.test",
                        Button::new("terminal.options.test")
                            .small()
                            .label(label("terminal.options.test"))
                            .disabled(draft.terminal_bell == Bell::Off)
                            .on_click(cx.listener(|p, _, _, cx| p.draft.terminal_bell.ring(cx))),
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
