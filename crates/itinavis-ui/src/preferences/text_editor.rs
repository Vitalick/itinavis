use super::*;
use crate::{
    controls::Checkbox,
    editor::EditorAppearance,
    text_font::{self, FontPicker},
};
use gpui_kit::component::{
    color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
    input::EditorState,
    menu::PopupMenuItem,
    select::{Select, SelectEvent},
};
use itinavis_ui_components::DropdownMenu;

type ColorField = fn(&mut EditorAppearance) -> &mut Option<u32>;
const COLORS: [(&str, ColorField); 6] = [
    ("terminal.design.text", |a| &mut a.foreground),
    ("terminal.design.background", |a| &mut a.background),
    ("terminal.design.selection", |a| &mut a.selection),
    ("editor.appearance.keyword", |a| &mut a.keyword),
    ("editor.appearance.string", |a| &mut a.string),
    ("editor.appearance.comment", |a| &mut a.comment),
];

pub(super) struct EditorControls {
    sample: Entity<EditorState>,
    pub(super) focus: FocusHandle,
    colors: Vec<Entity<ColorPickerState>>,
    family: FontPicker,
}

const SAMPLE: &str = "// ->  !=  ===\nfn label(n: i32) -> &'static str {\n    if n != 0 { \"ready\" }\n    else { \"idle\" }\n}";

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_2()
}

impl Preferences {
    fn text_setting(&self, key: &'static str, control: impl IntoElement, cx: &App) -> AnyElement {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let control = control.into_any_element();
        if !query.is_empty() && label(key).to_lowercase().contains(&query) {
            Self::highlight_setting(control, key, cx)
        } else {
            control
        }
    }

    fn text_family(&self, editor: bool, win: &mut Window, cx: &mut Context<Self>) -> FontPicker {
        let family = if editor {
            &self.draft.editor.family
        } else {
            &self.draft.viewers.text_font
        };
        let picker = text_font::picker(family, terminal::Appearance::installed(win, cx), win, cx);
        cx.subscribe(&picker, move |form, _, event, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                if editor {
                    form.draft.editor.family.clone_from(value);
                } else {
                    form.draft.viewers.text_font.clone_from(value);
                }
                cx.notify();
            }
        })
        .detach();
        picker
    }

    fn editor_controls(&self, win: &mut Window, cx: &mut Context<Self>) -> EditorControls {
        let focus = cx.focus_handle();
        let sample = cx.new(|cx| {
            let mut s = EditorState::new(win, cx)
                .searchable(false)
                .line_number(true)
                .soft_wrap(true)
                .default_value(SAMPLE);
            itinavis_viewer_ui::highlight_editor(std::path::Path::new("sample.rs"), &mut s, cx);
            let start = SAMPLE.find("label").unwrap();
            s.set_selected_range(start..start + 5, cx);
            s.set_selection_focus(Some(focus.clone()), cx);
            s
        });
        let palette = self.draft.editor.colors(cx);
        let syntax = |name| {
            palette
                .highlight_styles
                .style(name)
                .and_then(|s| s.color)
                .unwrap_or(palette.foreground)
        };
        let colors = [
            palette.foreground,
            palette.background,
            palette.selection,
            syntax("keyword"),
            syntax("string"),
            syntax("comment"),
        ]
        .into_iter()
        .zip(COLORS)
        .map(|(color, (_, field))| {
            let picker =
                cx.new(|cx| ColorPickerState::new(win, cx).default_value(color.opacity(1.)));
            cx.subscribe(
                &picker,
                move |form, _, ColorPickerEvent::Change(value), cx| {
                    *field(&mut form.draft.editor) = value.map(terminal::packed);
                    cx.notify();
                },
            )
            .detach();
            picker
        })
        .collect();
        EditorControls {
            sample,
            focus,
            colors,
            family: self.text_family(true, win, cx),
        }
    }

    fn font_control(
        &self,
        picker: &FontPicker,
        editor: bool,
        win: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let enabled = if editor {
            self.draft.editor.ligatures
        } else {
            self.draft.viewers.ligatures
        };
        let family = if editor {
            &self.draft.editor.family
        } else {
            &self.draft.viewers.text_font
        };
        let id = if editor { "editor-font" } else { "viewer-font" };
        let mut sample = font(
            family
                .clone()
                .map(SharedString::from)
                .unwrap_or_else(|| cx.theme().mono_font_family.clone()),
        );
        if editor {
            sample.weight = FontWeight(f32::from(self.draft.editor.weight.clamp(100, 900)));
            if self.draft.editor.italic {
                sample.style = FontStyle::Italic;
            }
        }
        let select = itinavis_ui_components::field_style(Select::new(picker), cx)
            .id(id)
            .accessibility_id(id)
            .accessibility_label(label("font.family"))
            .small()
            .menu_width(rems(27.))
            .menu_max_h(rems(16.))
            .search_placeholder(label("terminal.design.font_search"))
            .placeholder(
                family
                    .clone()
                    .unwrap_or_else(|| label("terminal.options.default")),
            );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.text_setting("font.family", select, cx))
            .child(self.text_setting(
                "editor.appearance.ligatures",
                text_font::ligatures(
                    sample,
                    enabled,
                    win,
                    cx.listener(move |form, value, _, cx| {
                        if editor {
                            form.draft.editor.ligatures = *value;
                        } else {
                            form.draft.viewers.ligatures = *value;
                        }
                        cx.notify();
                    }),
                ),
                cx,
            ))
    }

    pub(super) fn viewer_font(&mut self, win: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.viewer_picker.is_none() {
            self.viewer_picker = Some(self.text_family(false, win, cx));
        }
        let key = "editor.appearance.viewer_font";
        let group = crate::controls::settings_group(key, false, cx).child(self.font_control(
            self.viewer_picker.as_ref().unwrap(),
            false,
            win,
            cx,
        ));
        self.text_setting(key, group, cx)
    }

    fn font_number(
        &self,
        key: &'static str,
        field: fn(&mut EditorAppearance) -> &mut u16,
        choices: &'static [u16],
        cx: &Context<Self>,
    ) -> AnyElement {
        let current = *field(&mut self.draft.editor.clone());
        let owner = cx.weak_entity();
        let control = row().justify_between().child(label(key)).child(
            Button::new(key)
                .small()
                .dropdown_caret(true)
                .label(current.to_string())
                .accessibility_label(label(key))
                .dropdown_menu(move |mut menu, _, _| {
                    for &value in choices {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(value.to_string())
                                .checked(current == value)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |form, cx| {
                                        *field(&mut form.draft.editor) = value;
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu.scrollable(true)
                }),
        );
        self.text_setting(key, control, cx)
    }

    pub(super) fn editor_page(&mut self, win: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.editor_controls.is_none() {
            self.editor_controls = Some(self.editor_controls(win, cx));
        }
        let controls = self.editor_controls.as_ref().unwrap();
        let style = &self.draft.editor;
        let group = |name| crate::controls::settings_group(name, false, cx);
        let fonts = group("editor.appearance.font")
            .child(self.font_control(&controls.family, true, win, cx))
            .child(self.font_number(
                "terminal.font_size.title",
                |a| &mut a.size,
                &[
                    8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 24, 26, 28, 30, 32, 36,
                    40, 44, 48,
                ],
                cx,
            ))
            .child(self.font_number(
                "terminal.design.weight",
                |a| &mut a.weight,
                &[300, 400, 500, 600, 700, 800],
                cx,
            ))
            .child(
                self.text_setting(
                    "terminal.design.italic",
                    Checkbox::new("terminal.design.italic")
                        .label(label("terminal.design.italic"))
                        .checked(style.italic)
                        .on_change(cx.listener(|form, value, _, cx| {
                            form.draft.editor.italic = *value;
                            cx.notify();
                        })),
                    cx,
                ),
            )
            .child(self.font_number(
                "terminal.design.lines",
                |a| &mut a.line_spacing,
                &[
                    100, 110, 120, 125, 130, 140, 150, 160, 175, 180, 200, 225, 250,
                ],
                cx,
            ));
        let colors =
            group("terminal.design.colors").children(COLORS.iter().zip(&controls.colors).map(
                |((key, _), picker)| {
                    let control = row()
                        .child(
                            ColorPicker::new(picker)
                                .small()
                                .accessibility_id(*key)
                                .accessibility_label(label(key)),
                        )
                        .child(label(key));
                    self.text_setting(key, control, cx)
                },
            ));
        let sample = div()
            .id("editor-code-sample")
            .test_support()
            .w_full()
            .h(rems(12.))
            .child(style.render_editor(&controls.sample, true, cx));
        div().flex().flex_col().gap_3().child(sample).child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(div().flex_1().min_w(rems(15.)).child(self.text_setting(
                    "editor.appearance.font",
                    fonts,
                    cx,
                )))
                .child(div().flex_1().min_w(rems(13.)).child(self.text_setting(
                    "terminal.design.colors",
                    colors,
                    cx,
                ))),
        )
    }
}
