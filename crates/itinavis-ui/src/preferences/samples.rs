use super::*;
use gpui_kit::component::Icon;
use itinavis_files_ui::format_size;

impl Preferences {
    pub(super) fn sample(&self, win: &Window, cx: &App) -> Option<Div> {
        let sample = match self.section {
            Section::General => {
                let t = self.draft.appearance.preview(win);
                div()
                    .flex()
                    .flex_col()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(t.border)
                    .overflow_hidden()
                    .bg(t.background)
                    .text_color(t.foreground)
                    .child(div().bg(t.list_head).px_3().py_1().child("Itinavis"))
                    .child(div().bg(t.list_active).px_3().py_1().child("Itinavis.txt"))
                    .child(div().px_3().py_1().child("> _"))
                    .when(self.draft.buttons, |d| {
                        d.child(
                            div()
                                .bg(t.button)
                                .px_3()
                                .py_1()
                                .flex()
                                .justify_between()
                                .text_color(t.button_foreground)
                                .children((2..=8).map(|key| format!("F{key}"))),
                        )
                    })
            }
            Section::Selection => return Some(self.selection_sample(cx)),
            Section::Listing => self.list_sample(cx),
            Section::Icons => self.icon_sample(win, cx),
            Section::Tabs => {
                let keys = "Ctrl+T  /  Ctrl+W";
                let shift = "Ctrl+Shift+T  /  Ctrl+Shift+W";
                let (tabs, panes) = if self.draft.legacy_pane_keys {
                    (shift, keys)
                } else {
                    (keys, shift)
                };
                return Some(
                    div().flex().flex_col().gap_3().children(
                        [
                            ("pref_tab_keys", tabs),
                            ("pref_pane_keys", panes),
                            ("pref_switch_tabs", "Ctrl+Tab  /  Ctrl+Shift+Tab"),
                        ]
                        .map(|(key, shortcut)| {
                            div()
                                .flex()
                                .gap_3()
                                .flex_wrap()
                                .justify_between()
                                .child(label(key))
                                .child(
                                    div()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(itinavis::shortcut(shortcut)),
                                )
                        }),
                    ),
                );
            }
            Section::Terminal => {
                let appearance = terminal::Appearance::preferred(&self.draft, cx);
                let palette = appearance.palette(self.draft.scheme, cx);
                div()
                    .border_2()
                    .border_color(if self.preview_bell {
                        cx.theme().warning
                    } else {
                        cx.theme().border
                    })
                    .child(terminal::preview_with(&appearance, &palette, cx))
            }
            _ => return None,
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label("pref_preview")),
                )
                .child(sample),
        )
    }

    fn list_sample(&self, cx: &App) -> Div {
        let o = self.options();
        let row = |folder, text: &'static str, hidden, bytes| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .h_8()
                .when(o.compact, |d| d.h_6())
                .child(o.icons.sample(folder, 1., cx))
                .child(o.selection.name(text.into(), false, false, hidden, cx))
                .when_some(bytes, |d, bytes| d.child(format_size(bytes, o.exact_bytes)))
        };
        let folder = if o.brackets { "[Itinavis]" } else { "Itinavis" };
        div()
            .bg(cx.theme().colors.list)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius)
            .child(row(true, folder, false, None))
            .when(o.show_hidden, |d| {
                d.child(row(false, ".gitignore", true, Some(1224)))
            })
            .child(row(false, "Itinavis.txt", false, Some(18620)))
    }

    fn selection_sample(&self, cx: &App) -> Div {
        let options = self.options();
        let selection = options.selection;
        let selected = self.role != Role::Marked;
        let marked = self.role != Role::Cursor;
        div()
            .flex()
            .gap_3()
            .children(
                [("active_sample", true), ("inactive_sample", false)].map(|(key, active)| {
                    let name = selection.name("Itinavis.txt".into(), selected, marked, false, cx);
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(label(key)),
                        )
                        .child(
                            selection
                                .row(div(), selected, marked, active, cx)
                                .id(key)
                                .test_support()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_3()
                                .h_8()
                                .when(options.compact, |d| d.h_6())
                                .when(marked, |d| d.child(Icon::new(IconName::Check).small()))
                                .child(name),
                        )
                }),
            )
    }
}
