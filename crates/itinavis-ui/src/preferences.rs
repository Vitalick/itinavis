//! Edit pane preferences without changing a running workspace until Apply.
use super::*;
use gpui_kit::component::{
    checkbox::Checkbox,
    radio::{Radio, RadioGroup},
};
use itinavis_files_ui::{Fill, Ink, PaneOptions, RowStyle, SelectionStyle, Weight};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    General,
    Listing,
    Selection,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Cursor,
    Marked,
    Both,
}

struct Preferences {
    section: Section,
    role: Role,
    options: PaneOptions,
    buttons: bool,
    command: bool,
    serial: bool,
    error: Option<String>,
}

impl Preferences {
    fn style(&mut self) -> &mut RowStyle {
        let selection = &mut self.options.selection;
        match self.role {
            Role::Cursor => &mut selection.cursor,
            Role::Marked => &mut selection.marked,
            Role::Both => &mut selection.both,
        }
    }

    fn check(
        &mut self,
        key: &'static str,
        field: fn(&mut Self) -> &mut bool,
        cx: &Context<Self>,
    ) -> Checkbox {
        Checkbox::new(key)
            .label(label(key))
            .checked(*field(self))
            .on_change(cx.listener(move |form, value, _, cx| {
                *field(form) = *value;
                cx.notify();
            }))
    }

    fn choice<T: Copy + PartialEq + 'static, const N: usize>(
        &mut self,
        key: &'static str,
        choices: [(&'static str, T); N],
        field: fn(&mut Self) -> &mut T,
        cx: &Context<Self>,
    ) -> Div {
        let value = *field(self);
        div()
            .flex()
            .gap_2()
            .items_center()
            .child(
                div()
                    .w(rems(7.))
                    .flex_shrink_0()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(key)),
            )
            .child(
                RadioGroup::horizontal(key)
                    .selected_index(choices.iter().position(|(_, v)| *v == value))
                    .children(choices.map(|(key, _)| Radio::new(key).label(label(key))))
                    .on_change(cx.listener(move |form, ix: &usize, _, cx| {
                        *field(form) = choices[*ix].1;
                        cx.notify();
                    })),
            )
    }

    fn selection(&mut self, cx: &Context<Self>) -> Div {
        let selection = self.options.selection;
        let selected = self.role != Role::Marked;
        let marked = self.role != Role::Cursor;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.choice(
                "row_role",
                [
                    ("cursor_row", Role::Cursor),
                    ("marked_row", Role::Marked),
                    ("both_row", Role::Both),
                ],
                |p| &mut p.role,
                cx,
            ))
            .child(self.choice(
                "family",
                [("ui_font", false), ("mono_font", true)],
                |p| &mut p.style().mono,
                cx,
            ))
            .child(self.choice(
                "weight",
                [
                    ("normal", Weight::Normal),
                    ("semibold", Weight::Semibold),
                    ("bold", Weight::Bold),
                ],
                |p| &mut p.style().weight,
                cx,
            ))
            .child(self.choice(
                "ink",
                [
                    ("main_ink", Ink::Text),
                    ("accent_ink", Ink::Link),
                    ("muted_ink", Ink::Muted),
                ],
                |p| &mut p.style().ink,
                cx,
            ))
            .child(self.choice(
                "fill",
                [
                    ("plain", Fill::Plain),
                    ("subtle", Fill::Subtle),
                    ("highlight", Fill::Highlight),
                ],
                |p| &mut p.style().fill,
                cx,
            ))
            .child(div().flex().gap_3().children(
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
                                .when(self.options.compact, |d| d.h_6())
                                .when(marked, |d| {
                                    d.child(gpui_kit::component::Icon::new(IconName::Check).small())
                                })
                                .child(name),
                        )
                }),
            ))
            .child(
                Button::new("reset-selection")
                    .small()
                    .ghost()
                    .label(label("reset_selection"))
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.options.selection = SelectionStyle {
                            dim_hidden: p.options.selection.dim_hidden,
                            ..Default::default()
                        };
                        cx.notify();
                    })),
            )
    }
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.section {
            Section::General => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.check("buttons", |p| &mut p.buttons, cx))
                .child(self.check("cmdline", |p| &mut p.command, cx))
                .child(self.check("serial", |p| &mut p.serial, cx))
                .child(
                    Button::new("plugins")
                        .label(label("plugins"))
                        .on_click(cx.listener(|p, _, _, cx| {
                            p.error = itinavis_viewer::ensure_plugin_config()
                                .and_then(|path| commands::edit(&path))
                                .err()
                                .map(|e| format!("{} · {e}", label("plugin_error")));
                            cx.notify();
                        })),
                )
                .when_some(self.error.clone(), |d, error| {
                    d.child(div().text_color(cx.theme().danger).child(error))
                }),
            Section::Listing => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(self.check("compact", |p| &mut p.options.compact, cx))
                .child(self.check("exact", |p| &mut p.options.exact_bytes, cx))
                .child(self.check("brackets", |p| &mut p.options.brackets, cx))
                .child(self.check("show_hidden", |p| &mut p.options.show_hidden, cx))
                .child(self.check("dim_hidden", |p| &mut p.options.selection.dim_hidden, cx))
                .when(cfg!(windows), |d| {
                    d.child(self.check("show_system", |p| &mut p.options.show_system, cx))
                })
                .child(self.check("parent_at_root", |p| &mut p.options.parent_at_root, cx))
                .child(self.choice(
                    "left_key",
                    [("first_row", false), ("root", true)],
                    |p| &mut p.options.left_to_root,
                    cx,
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("left_hint")),
                ),
            Section::Selection => self.selection(cx),
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .child(
                div().flex().gap_1().children(
                    [
                        ("general", Section::General),
                        ("file_list", Section::Listing),
                        ("selection", Section::Selection),
                    ]
                    .map(|(key, section)| {
                        Button::new(key)
                            .small()
                            .ghost()
                            .label(label(key))
                            .selected(self.section == section)
                            .toggled(self.section == section)
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.section = section;
                                cx.notify();
                            }))
                    }),
                ),
            )
            .child(body)
    }
}

impl Workspace {
    pub(super) fn apply_options(&mut self, cx: &mut Context<Self>) {
        for slot in self.files.values() {
            slot.pane
                .update(cx, |p, cx| p.set_options(self.settings.options, cx));
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub(super) fn preferences(&self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let draft = cx.new(|_| Preferences {
            options: self.settings.options,
            buttons: self.settings.buttons,
            command: self.settings.command,
            serial: self.settings.serial,
            section: Section::General,
            role: Role::Cursor,
            error: None,
        });
        window.open_alert_dialog(cx, move |dialog, win, _| {
            let form = draft.clone();
            let owner = owner.clone();
            dialog
                .confirm()
                .width(win.rem_size() * 38.)
                .title(label("settings"))
                .button_props(commands::buttons("apply"))
                .child(form.clone())
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        let p = form.read(cx);
                        w.settings.options = p.options;
                        w.settings.buttons = p.buttons;
                        w.settings.command = p.command;
                        w.settings.serial = p.serial;
                        w.schedule_transfers(win, cx);
                        w.apply_options(cx);
                    });
                    true
                })
        });
    }
}
