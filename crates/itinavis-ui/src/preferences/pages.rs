use super::*;
use crate::{settings::Appearance, view::WorkMode};
use gpui_kit::component::checkbox::Checkbox;
use itinavis_files_ui::{Fill, Ink, Navigation, RowStyle, SelectionStyle, Weight};
use itinavis_terminal::Scheme;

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
        let vertical = matches!(
            key,
            "navigation_question"
                | "terminal_colors"
                | "pane_navigation"
                | "tab_double_click"
                | "use_question"
        );
        let inline = matches!(
            key,
            "row_role" | "family" | "weight" | "ink" | "fill" | "left_key"
        );
        let radios = if vertical {
            RadioGroup::vertical(key)
        } else {
            RadioGroup::horizontal(key)
        };
        let row = div()
            .flex()
            .gap_2()
            .when(inline, |d| d.items_center())
            .when(!inline, |d| d.flex_col())
            .child(
                div()
                    .when(inline, |d| {
                        d.w(rems(6.5))
                            .flex_shrink_0()
                            .text_color(cx.theme().muted_foreground)
                    })
                    .when(!inline, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(label(key)),
            )
            .child(
                radios
                    .selected_index(choices.iter().position(|(_, v)| *v == selected))
                    .children(choices.map(|(key, _)| Radio::new(key).label(label(key))))
                    .on_change(cx.listener(move |form, ix: &usize, _, cx| {
                        change(form, choices[*ix].1);
                        cx.notify();
                    })),
            );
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
                    |p, v| p.draft.appearance = v,
                    cx,
                ),
                self.check("buttons", draft.buttons, |p, v| p.draft.buttons = v, cx),
                self.check("cmdline", draft.command, |p, v| p.draft.command = v, cx),
            ],
            Section::Startup => vec![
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
                    |p, v| p.draft.startup.mode = v,
                    cx,
                ),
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
                ),
                self.check(
                    "two_panes",
                    draft.startup.dual,
                    |p, v| p.draft.startup.dual = v,
                    cx,
                )
                .hint("next_launch_hint", cx),
                self.check(
                    "pref_layout",
                    draft.restore_layout,
                    |p, v| p.draft.restore_layout = v,
                    cx,
                )
                .hint("pref_layout_hint", cx),
                self.check(
                    "pref_reset_layout",
                    self.reset_layout,
                    |p, v| p.reset_layout = v,
                    cx,
                ),
            ],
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
            Section::Listing => {
                let mut fields = vec![
                    self.pane_check("compact", |o| &mut o.compact, cx),
                    self.pane_check("exact", |o| &mut o.exact_bytes, cx),
                    self.pane_check("brackets", |o| &mut o.brackets, cx),
                    self.pane_check("suffix_dir", |o| &mut o.trailing_separator, cx),
                    self.pane_check("hidden_badge", |o| &mut o.hidden_overlay, cx),
                    self.pane_check("show_hidden", |o| &mut o.show_hidden, cx),
                    self.pane_check("dim_hidden", |o| &mut o.selection.dim_hidden, cx),
                ];
                if cfg!(windows) {
                    fields.push(self.pane_check("dot_files", |o| &mut o.show_dots, cx));
                    fields.push(self.pane_check("show_system", |o| &mut o.show_system, cx));
                }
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
            Section::Navigation => vec![
                self.pane_check("show_path_bar", |o| &mut o.show_path, cx),
                self.pane_check("crumb_bar", |o| &mut o.breadcrumbs, cx),
                self.pane_check("show_status", |o| &mut o.status_bar, cx),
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
            Section::Files => vec![
                Field::new(
                    "plugins",
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label("pref_viewers")),
                        )
                        .child(Button::new("plugins").label(label("plugins")).on_click(
                            cx.listener(|p, _, _, cx| {
                                p.error = itinavis_viewer::ensure_plugin_config()
                                    .and_then(|path| commands::edit(&path))
                                    .err()
                                    .map(|e| format!("{} · {e}", label("plugin_error")));
                                cx.notify();
                            }),
                        )),
                )
                .hint("pref_viewer_hint", cx),
            ],
            Section::Terminal => {
                let mut fields = vec![
                    self.choice(
                        "terminal_colors",
                        Scheme::ALL.map(|s| (s.key(), s)),
                        draft.scheme,
                        |p, v| p.draft.scheme = v,
                        cx,
                    )
                    .hint("new_session_colors", cx),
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
