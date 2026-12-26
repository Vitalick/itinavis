mod actions;
mod font;
use gpui_kit::component::menu::PopupMenuItem;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Colors,
    Font,
    Cursor,
}

fn group(key: &str, cx: &App) -> Div {
    crate::controls::settings_group(key, false, cx)
}
use super::*;
use crate::controls::{Checkbox, Radio, RadioGroup};
use gpui_kit::component::{
    color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
    input::NumberInput,
    scroll::ScrollableElement,
};
use itinavis_ui_components::DropdownMenu;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Application,
    Settings,
    Tab,
    Server,
}

pub(crate) fn open(
    current: Design,
    settings: &Settings,
    scope: Scope,
    win: &mut Window,
    cx: &mut App,
    apply: impl Fn(Design, Profiles, bool, &mut Window, &mut App) + 'static,
) {
    let form = cx.new(|cx| Editor::new(current, settings, scope, win, cx));
    let apply = Rc::new(apply);
    win.open_dialog(cx, move |dialog, win, cx| {
        let apply = apply.clone();
        let body = form.clone();
        let editor = form.clone();
        crate::controls::workspace_dialog(dialog, win, cx, 60., 46.)
            .overlay_closable(false)
            .title(label("terminal.design.title"))
            .content(move |body_div, _, _| body_div.min_h_0().overflow_hidden().child(body.clone()))
            .footer(
                div()
                    .id("design-footer")
                    .test_support()
                    .w_full()
                    .child(commands::buttons("common.apply")),
            )
            .on_ok(move |_, win, cx| {
                let edit = editor.read(cx);
                let (design, profiles) = edit.snapshot();
                let remember = edit.remember;
                apply(design, profiles, remember, win, cx);
                true
            })
    });
}

const FG: usize = 0;
const BG: usize = 1;
const BOLD: usize = 2;
const SELECTION: usize = 3;
const CURSOR: usize = 4;
const ANSI: usize = 5;

pub(crate) struct Editor {
    initial: Design,
    current: Design,
    profiles: Profiles,
    editing: Option<String>,
    scope: Scope,
    remember: bool,
    colors: Vec<Entity<ColorPickerState>>,
    display: frame::Display,
    sample: Option<([u32; 16], vt100::Parser)>,
    page: Page,
    font_picker: Option<crate::text_font::FontPicker>,
    font_panel: Option<font_panel::Panel>,
    encodings: encoding::Menu,
    selected_design: Design,
    compact_list: bool,
    error: Option<&'static str>,
    numbers: Vec<Entity<InputState>>,
    name: Option<Entity<InputState>>,
}

fn column() -> Div {
    div().flex().flex_col().min_w_0()
}
fn row() -> Div {
    div().flex().items_center().gap_2().min_w_0()
}
impl Editor {
    pub(crate) fn selected_server_profile(&self) -> Option<&str> {
        self.editing.as_deref().filter(|name| {
            self.scope == Scope::Server && self.profiles.get(*name).is_some_and(Option::is_some)
        })
    }

    pub(crate) fn snapshot(&self) -> (Design, Profiles) {
        let mut profiles = self.profiles.clone();
        if let Some(name) = &self.editing
            && self.current != self.selected_design
        {
            profiles.insert(name.clone(), Some(self.current.clone()));
        }
        (self.current.clone(), profiles)
    }
    pub(crate) fn applied(&mut self, cx: &mut Context<Self>) {
        self.initial = self.current.clone();
        cx.notify();
    }
    pub(crate) fn new(
        current: Design,
        settings: &Settings,
        scope: Scope,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let profiles = settings.terminal_profiles.clone();
        let mut editor = Self {
            editing: profiles
                .entries(&current)
                .into_iter()
                .find(|(_, d)| scope != Scope::Server && *d == current)
                .map(|(n, _)| n),
            selected_design: current.clone(),
            encodings: settings.terminal_encodings.clone(),
            initial: current.clone(),
            current,
            profiles,
            scope,
            remember: scope == Scope::Application,
            colors: Vec::new(),
            display: Default::default(),
            sample: None,
            page: Page::Colors,
            font_picker: None,
            font_panel: None,
            compact_list: false,
            error: None,
            numbers: Vec::new(),
            name: None,
        };
        editor.sync(win, cx);
        editor
    }

    pub(crate) fn set_encodings(&mut self, menu: &encoding::Menu, cx: &mut Context<Self>) {
        self.font_panel = None;
        self.encodings.clone_from(menu);
        cx.notify();
    }

    fn sync(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.sync_font_picker(win, cx);
        let d = &self.current;
        let palette = d.appearance(cx).palette(d.scheme, cx);
        let style = &d.style;
        let text = style.options.text;
        let fg = style
            .colors
            .foreground
            .unwrap_or(palette.plain().foreground());
        let ansi = palette.ansi_colors();
        let colors = [
            fg,
            style
                .colors
                .background
                .unwrap_or_else(|| palette.plain().background()),
            text.bold_color.unwrap_or(fg),
            text.selection.unwrap_or(ansi[4]),
            text.cursor.unwrap_or(fg),
        ];
        self.colors = colors
            .into_iter()
            .chain(ansi)
            .enumerate()
            .map(|(index, c)| {
                let field = cx.new(|cx| ColorPickerState::new(win, cx).default_value(rgb(c)));
                cx.subscribe_in(
                    &field,
                    win,
                    move |editor, field, ColorPickerEvent::Change(value), win, cx| {
                        if let Some(value) = *value {
                            let color = packed(value);
                            if value.a != 1. {
                                field.update(cx, |field, cx| field.set_value(rgb(color), win, cx));
                            }
                            let style = &mut editor.current.style;
                            match index {
                                FG => style.colors.foreground = Some(color),
                                BG => style.colors.background = Some(color),
                                BOLD => style.options.text.bold_color = Some(color),
                                SELECTION => style.options.text.selection = Some(color),
                                CURSOR => style.options.text.cursor = Some(color),
                                _ => style.colors.ansi.get_or_insert(ansi)[index - ANSI] = color,
                            }
                            cx.notify();
                        }
                    },
                )
                .detach();
                field
            })
            .collect();

        self.numbers = [
            (d.size, 8, 96),
            (style.options.character_spacing, 80, 200),
            (style.options.line_spacing, 75, 200),
            (u16::from(style.options.opacity), 0, 100),
            (u16::from(style.options.text.background_opacity), 0, 100),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (v, lo, hi))| {
            let field = cx.new(|cx| {
                InputState::new(win, cx)
                    .default_value(v.to_string())
                    .validate(|s, _| s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit()))
                    .min(f64::from(lo))
                    .max(f64::from(hi))
                    .step(1.)
            });
            cx.subscribe(&field, move |editor, field, event, cx| {
                if matches!(event, InputEvent::Change)
                    && let Ok(value) = field.read(cx).value().parse::<u16>()
                {
                    let value = value.clamp(lo, hi);
                    let d = &mut editor.current;
                    match index {
                        0 => d.size = value,
                        1 => d.style.options.character_spacing = value,
                        2 => d.style.options.line_spacing = value,
                        3 => d.style.options.opacity = value as u8,
                        _ => d.style.options.text.background_opacity = value as u8,
                    }
                    cx.notify();
                }
            })
            .detach();
            field
        })
        .collect();
        cx.notify();
    }

    fn number(&self, index: usize, key: &'static str, cx: &App) -> impl IntoElement + use<> {
        div().id(key).test_support().w(rems(6.)).child(
            itinavis_ui_components::field_style(NumberInput::new(&self.numbers[index]), cx)
                .small()
                .accessibility_label(label(key)),
        )
    }

    fn select(
        &mut self,
        name: Option<String>,
        d: Design,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.font_panel = None;
        self.name = None;
        if let Some(old) = self.editing.take()
            && self.current != self.selected_design
        {
            self.profiles.insert(old, Some(self.current.clone()));
        }
        self.selected_design = d.clone();
        self.editing = name;
        self.current = d;
        self.compact_list = false;
        self.sync(win, cx);
    }

    fn save_as(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("terminal.design.name"))
                .validate(|s, _| s.chars().count() <= 80 && !s.contains(char::is_control))
        });
        cx.subscribe(&name, |editor, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                editor.save_name(cx);
            }
        })
        .detach();
        self.compact_list = true;
        self.name = Some(name.clone());
        name.update(cx, |field, cx| field.focus(win, cx));
        cx.notify();
    }

    fn save_name(&mut self, cx: &mut Context<Self>) {
        let Some(name) = &self.name else {
            return;
        };
        let value = name.read(cx).value().trim().to_owned();
        if value.is_empty()
            || self.profiles.contains_key(&value)
            || presets::choices(&self.current)
                .iter()
                .any(|(n, _)| n == &value || presets::display_name(n) == value)
        {
            self.error = Some("terminal.design.unique");
        } else {
            self.profiles
                .insert(value.clone(), Some(self.current.clone()));
            self.selected_design = self.current.clone();
            self.editing = Some(value);
            self.error = None;
            self.name = None;
            self.compact_list = false;
        }
        cx.notify();
    }

    fn delete_profile(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.editing.take() else {
            return;
        };
        let entries = self.profiles.entries(&self.current);
        let pos = entries
            .iter()
            .position(|(key, _)| *key == id)
            .unwrap_or_default();
        self.profiles.remove_profile(&id, &self.current);
        let entries = self.profiles.entries(&self.current);
        if let Some((id, d)) = entries.get(pos).or_else(|| entries.last()) {
            self.select(Some(id.clone()), d.clone(), win, cx);
        } else {
            self.select(None, Design::application(&Settings::default()), win, cx);
        }
    }

    fn restore_profiles(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.profiles.clear();
        let default = Design::application(&Settings::default());
        let id = self
            .profiles
            .entries(&default)
            .into_iter()
            .find(|(_, d)| *d == default)
            .map(|(n, _)| n);
        self.select(id, default, win, cx);
    }

    fn profiles(&self, cx: &Context<Self>) -> Div {
        let active = self.editing.clone();
        let mut list = column().gap_0p5().p_1();
        let entries = self.profiles.entries(&self.current);
        let mut selected = false;
        let mut marked = false;
        for (i, (id, mut d)) in entries.into_iter().enumerate() {
            let name = presets::display_name(&id);
            if active.as_ref() == Some(&id) {
                d = self.current.clone();
            }
            let palette = d.scheme.styled_palette(
                packed(cx.theme().foreground),
                packed(cx.theme().background),
                cx.theme().is_dark(),
                d.style.options.surface(d.style.colors),
                d.style.options.text,
            );
            let fg = palette.plain().foreground();
            let bg = palette.plain().background();
            let sample = div()
                .w(rems(2.6))
                .h(rems(1.8))
                .flex_shrink_0()
                .rounded_sm()
                .bg(rgb(bg))
                .border_1()
                .border_color(cx.theme().border)
                .flex()
                .items_center()
                .justify_center()
                .font_family(FONT)
                .text_xs()
                .text_color(rgb(fg))
                .child("Aa")
                .child(
                    div()
                        .ml_0p5()
                        .w_1()
                        .h_3()
                        .bg(rgb(d.style.options.text.cursor.unwrap_or(fg))),
                );

            let chosen = !selected
                && if let Some(n) = &active {
                    n == &id
                } else {
                    d == self.current
                };
            selected |= chosen;
            let is_default = matches!(self.scope, Scope::Application | Scope::Settings)
                && !marked
                && d == self.initial;
            marked |= is_default;
            let title = column()
                .flex_1()
                .overflow_hidden()
                .child(div().truncate().child(name.clone()))
                .when(is_default, |el| {
                    el.child(div().text_xs().child(label("terminal.design.default")))
                });
            list = list.child(
                Button::new(SharedString::from(format!("design-profile-{i}")))
                    .ghost()
                    .w_full()
                    .h(rems(2.65))
                    .px_2()
                    .accessibility_label(name)
                    .selected(chosen)
                    .child(row().w_full().child(sample).child(title))
                    .on_click(cx.listener(move |editor, _, win, cx| {
                        if chosen {
                            editor.compact_list = false;
                            cx.notify();
                        } else {
                            editor.select(Some(id.clone()), d.clone(), win, cx);
                        }
                    })),
            );
        }
        let save = "terminal.design.save";
        let delete = "terminal.design.delete";
        column()
            .w(rems(15.))
            .flex_shrink_0()
            .h_full()
            .border_1()
            .border_color(cx.theme().border)
            .rounded_md()
            .child(
                div()
                    .id("design-profiles")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(list),
            )
            .when_some(self.name.as_ref(), |d, name| {
                d.child(
                    column()
                        .p_1()
                        .gap_1()
                        .child(
                            Input::new(name)
                                .small()
                                .id("design-name")
                                .aria_label(label("terminal.design.name")),
                        )
                        .child(
                            row()
                                .child(
                                    Button::new("design-save")
                                        .small()
                                        .primary()
                                        .label(label("editor.save"))
                                        .on_click(cx.listener(|e, _, _, cx| e.save_name(cx))),
                                )
                                .child(
                                    Button::new("design-discard")
                                        .small()
                                        .ghost()
                                        .label(label("common.cancel"))
                                        .on_click(cx.listener(|e, _, _, cx| {
                                            e.name = None;
                                            e.error = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            })
            .child(
                row()
                    .gap_0p5()
                    .p_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Button::new(save)
                            .small()
                            .ghost()
                            .label("+")
                            .tooltip(label(save))
                            .accessibility_label(label(save))
                            .on_click(cx.listener(|e, _, win, cx| e.save_as(win, cx))),
                    )
                    .child(
                        Button::new(delete)
                            .small()
                            .ghost()
                            .label("−")
                            .tooltip(label(delete))
                            .accessibility_label(label(delete))
                            .disabled(active.is_none())
                            .on_click(cx.listener(|e, _, win, cx| e.delete_profile(win, cx))),
                    )
                    .child(
                        Button::new("design-actions")
                            .small()
                            .ghost()
                            .label("•••")
                            .accessibility_label(label("terminal.design.actions"))
                            .dropdown_caret(true)
                            .dropdown_menu_with_anchor(Anchor::BottomLeft, self.actions(cx)),
                    )
                    .when(self.scope != Scope::Server, |row| {
                        row.child(
                            Button::new("design-default")
                                .small()
                                .ghost()
                                .label(label("terminal.design.set_default"))
                                .disabled(
                                    self.current == self.initial
                                        && matches!(
                                            self.scope,
                                            Scope::Application | Scope::Settings
                                        ),
                                )
                                .on_click(cx.listener(Self::make_default)),
                        )
                    }),
            )
    }

    fn check(
        &self,
        key: &'static str,
        field: fn(&mut Options) -> &mut bool,
        cx: &Context<Self>,
    ) -> Checkbox {
        let checked = *field(&mut self.current.style.options.clone());
        Checkbox::new(key)
            .label(label(key))
            .checked(checked)
            .on_change(cx.listener(move |e, value, _, cx| {
                *field(&mut e.current.style.options) = *value;
                cx.notify();
            }))
    }

    fn swatch(&self, index: usize, key: &'static str) -> Div {
        row()
            .child(
                ColorPicker::new(&self.colors[index])
                    .anchor(match index {
                        BG => Anchor::TopLeft,
                        CURSOR => Anchor::BottomRight,
                        _ => Anchor::TopRight,
                    })
                    .small()
                    .accessibility_id(key)
                    .accessibility_label(label(key)),
            )
            .child(label(key))
    }

    fn choose_image(&mut self, _: &ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(label("terminal.design.image").into()),
        });
        cx.spawn_in(win, async move |owner, cx| {
            let Ok(Ok(Some(mut paths))) = prompt.await else {
                return;
            };
            let Some(path) = paths.pop() else {
                return;
            };
            let valid = cx
                .background_executor()
                .spawn(async move {
                    if !supported_image(&path)
                        || !path.is_file()
                        || image::image_dimensions(&path).is_err()
                    {
                        None
                    } else {
                        Some(path)
                    }
                })
                .await;
            let _ = owner.update(cx, |e, cx| {
                e.error = if let Some(path) = valid {
                    e.current.style.options.image = Some(path);
                    e.current.style.options.solid_colors = false;
                    None
                } else {
                    Some("terminal.design.image_error")
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn tabs(&self, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let menu = self.encodings.clone();
        let active = self.current.style.options.encoding;
        let tabs = [
            (
                Page::Colors,
                "terminal.design.colors",
                assets::IconName::Palette,
            ),
            (Page::Font, "terminal.design.font", assets::IconName::Type),
            (
                Page::Cursor,
                "terminal.design.cursor",
                assets::IconName::TextCursor,
            ),
        ];
        row()
            .gap_1()
            .flex_wrap()
            .flex_shrink_0()
            .children(tabs.map(|(page, key, icon)| {
                Button::new(key)
                    .small()
                    .ghost()
                    .icon(icon)
                    .label(label(key))
                    .accessibility_label(label(key))
                    .selected(page == self.page)
                    .toggled(page == self.page)
                    .when(page == self.page, |b| b.font_weight(FontWeight::SEMIBOLD))
                    .on_click(cx.listener(move |e, _, win, cx| e.show_page(page, win, cx)))
            }))
            .child(div().flex_1())
            .child(
                Button::new("profile-encoding")
                    .small()
                    .dropdown_caret(true)
                    .label(active.name())
                    .tooltip(label("terminal.encoding.title"))
                    .accessibility_label(label("terminal.encoding.title"))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut m, win, _| {
                        for id in active.choices(&menu) {
                            let owner = owner.clone();
                            m = m.item(
                                PopupMenuItem::new(id.name())
                                    .checked(id == active)
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |e, cx| {
                                            e.current.style.options.encoding = id;
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        m.scrollable(true).max_h(win.viewport_size().height * 0.5)
                    }),
            )
    }

    fn show_page(&mut self, page: Page, win: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.font_panel = None;
        self.error = None;
        if page == Page::Font && self.font_picker.is_none() {
            self.font_picker = Some(self.new_font_picker(Appearance::installed(win, cx), win, cx));
        }
        cx.notify();
    }

    pub(crate) fn show_font(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.compact_list = false;
        self.show_page(Page::Font, win, cx);
    }

    fn controls(&self, win: &Window, cx: &Context<Self>) -> Div {
        let opt = &self.current.style.options;
        let image_name = opt
            .image
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| {
                if opt.solid_colors {
                    "Solid Colors".into()
                } else {
                    label("terminal.design.image")
                }
            });
        if self.page == Page::Font {
            return self.font_editor(win, cx);
        }
        if self.page == Page::Cursor {
            return self.cursor_editor(cx);
        }
        let mut content = column().gap_3().child(
            group("terminal.design.background", cx)
                .child(
                    row()
                        .flex_wrap()
                        .child(self.swatch(BG, "terminal.design.fill"))
                        .child(self.number(4, "terminal.design.strength", cx))
                        .child("%")
                        .child(div().w_2())
                        .child(
                            Button::new("design-image")
                                .small()
                                .max_w(rems(17.))
                                .label(image_name)
                                .on_click(cx.listener(Self::choose_image)),
                        )
                        .when(opt.image.is_some() || opt.solid_colors, |d| {
                            d.child(
                                Button::new("design-clear-image")
                                    .small()
                                    .ghost()
                                    .label(label("terminal.design.remove"))
                                    .on_click(cx.listener(|e, _, _, cx| {
                                        e.current.style.options.image = None;
                                        e.current.style.options.solid_colors = false;
                                        e.error = None;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .when(opt.image.is_some() || opt.solid_colors, |d| {
                    d.child(
                        row()
                            .child(label("terminal.design.opacity"))
                            .child(self.number(3, "terminal.design.opacity", cx)),
                    )
                }),
        );
        let options = column()
            .flex_1()
            .gap_1p5()
            .child(self.check("terminal.design.use_bold", |o| &mut o.text.bold, cx))
            .child(self.check("terminal.design.blink_text", |o| &mut o.text.blink, cx))
            .child(self.check("terminal.design.ansi", |o| &mut o.text.ansi, cx))
            .child(self.check(
                "terminal.design.bright_bold",
                |o| &mut o.text.bright_bold,
                cx,
            ));
        let ink = column()
            .gap_1()
            .child(self.swatch(FG, "terminal.design.text"))
            .child(self.swatch(BOLD, "terminal.design.bold"))
            .child(self.swatch(SELECTION, "terminal.design.selection"));
        content = content.child(
            group("terminal.design.text", cx).child(div().flex().gap_2().child(options).child(ink)),
        );
        let mut ansi = group("terminal.design.palette", cx);
        for (bank, key) in ["terminal.design.normal", "terminal.design.bright"]
            .iter()
            .enumerate()
        {
            ansi = ansi.child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .children((0..8).map(|i| {
                        let index = bank * 8 + i;
                        ColorPicker::new(&self.colors[ANSI + index])
                            .anchor(Anchor::BottomLeft)
                            .small()
                            .accessibility_label(format!("ANSI {index}"))
                            .accessibility_id(format!("design-ansi-{index}"))
                    }))
                    .child(div().ml_2().text_sm().child(label(key))),
            );
        }
        content.child(ansi.child(self.check(
            "terminal.design.dynamic",
            |o| &mut o.text.dynamic,
            cx,
        )))
    }

    fn cursor_editor(&self, cx: &Context<Self>) -> Div {
        let opt = &self.current.style.options;
        let shapes = [
            (Cursor::Block, "terminal.design.block"),
            (Cursor::Underline, "terminal.design.underline"),
            (Cursor::Bar, "terminal.design.bar"),
        ];
        group("terminal.design.cursor", cx)
            .child(
                row()
                    .justify_between()
                    .child(
                        RadioGroup::vertical("design-cursor")
                            .selected_index(
                                shapes.iter().position(|(shape, _)| *shape == opt.cursor),
                            )
                            .children(shapes.map(|(_, key)| Radio::new(key).label(label(key))))
                            .on_change(cx.listener(move |e, i: &usize, _, cx| {
                                e.current.style.options.cursor = shapes[*i].0;
                                cx.notify();
                            })),
                    )
                    .child(self.swatch(CURSOR, "terminal.design.cursor")),
            )
            .child(self.check("terminal.design.blink_cursor", |o| &mut o.blink_cursor, cx))
    }
}

fn preview(ansi: &[u32; 16]) -> vt100::Parser {
    let mut parser = vt100::Parser::new(6, 64, 0);
    parser.process(b"\x1b[32muser@host\x1b[0m \x1b[36m~/src\x1b[0m $ \x1b[1mls -F\x1b[0m\r\n\
        \x1b[34massets/\x1b[0m  README.md  \x1b[32mbuild*\x1b[0m  \x1b[31mlog.tar\x1b[0m  \x1b[35mlink@\x1b[0m\r\n\
        Aa -> != ===  \x1b[1mBold\x1b[0m  \x1b[3mItalic\x1b[0m  \x1b[4mUnderline\x1b[0m  \x1b[2mDim\x1b[0m  \x1b[5mBlink\x1b[0m\r\n");
    for (base, offset) in [(40, 0), (100, 8)] {
        parser.process(b"ANSI  ");
        for i in 0..8 {
            let [_, r, g, b] = ansi[offset + i].to_be_bytes();
            let brightness = 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b);
            let ink = if brightness > 128000 { 0 } else { 255 };
            parser.process(
                format!(
                    "\x1b[{};38;2;{ink};{ink};{ink}m {:02} \x1b[0m",
                    base + i,
                    offset + i
                )
                .as_bytes(),
            );
        }
        parser.process(b"\r\n");
    }
    parser.process(b"\x1b[32muser@host\x1b[0m \x1b[36m~/src\x1b[0m $ ");
    parser
}

fn sample_selection() -> Selection {
    Selection::new((1, 9), (1, 17), false)
}

impl Render for Editor {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = win.viewport_size().width
            < win.rem_size()
                * if self.scope == Scope::Settings {
                    65.
                } else {
                    48.
                };
        let app = self.current.appearance(cx);
        let palette = app.palette(self.current.scheme, cx);
        let ansi = palette.ansi_colors();
        let sample_screen = match &mut self.sample {
            Some((colors, parser)) if *colors == ansi => parser.screen(),
            slot => slot.insert((ansi, preview(&ansi))).1.screen(),
        };
        // Keep the command, output and example styles above the font controls.
        // The two ANSI rows remain visible on the Colors tab at this height.
        let preview_rows =
            if self.page == Page::Font && win.viewport_size().height < win.rem_size() * 46. {
                3
            } else {
                sample_screen.size().0
            };
        let sample = self
            .display
            .view(
                sample_screen,
                crate::terminal::frame::CursorState::Active,
                &palette,
                Some(sample_selection()),
                &app,
                win,
            )
            .relative()
            .w_full()
            .h(app.metrics().1.to_pixels(win.rem_size()) * f32::from(preview_rows))
            .max_h((win.viewport_size().height * 0.28).min(win.rem_size() * 13.))
            .flex_shrink_0();
        self.display
            .animate(win.is_window_active(), &app.options, cx);
        let details = column()
            .gap_3()
            .flex_1()
            .h_full()
            .child(
                div()
                    .id("terminal-code-sample")
                    .test_support()
                    .bg(rgb(palette.plain().background()))
                    .rounded_md()
                    .p_2()
                    .overflow_hidden()
                    .flex_shrink_0()
                    .child(sample),
            )
            .child(self.tabs(cx))
            .when_some(self.error, |d, key| {
                d.child(div().text_color(cx.theme().danger).child(label(key)))
            })
            .child(
                div()
                    .id(("design-details", self.page as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(self.controls(win, cx).pr_3().pb_3()),
            );
        column()
            .size_full()
            .gap_2()
            .text_sm()
            .when(compact, |d| {
                d.child(
                    Button::new("design-switch")
                        .small()
                        .label(label(if self.compact_list {
                            "terminal.design.back"
                        } else {
                            "terminal.design.choose"
                        }))
                        .on_click(cx.listener(|e, _, _, cx| {
                            e.compact_list = !e.compact_list;
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .when(!compact || self.compact_list, |d| {
                        d.child(self.profiles(cx).when(compact, |d| d.w_full()))
                    })
                    .when(!compact || !self.compact_list, |d| d.child(details)),
            )
            .when(self.scope == Scope::Tab, |d| {
                d.child(
                    Checkbox::new("remember-scheme")
                        .checked(self.remember)
                        .label(label("layout.remember_colors"))
                        .on_change(cx.listener(|e, v, _, cx| {
                            e.remember = *v;
                            cx.notify();
                        })),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Design, Settings, presets, preview, sample_selection};
    use vt100::Color;

    #[test]
    fn preset_palettes_keep_distinct_normal_and_bright_colors() {
        let base = Design::application(&Settings::default());
        let choices = presets::choices(&base);
        let pick = |name: &str| &choices.iter().find(|(n, _)| n == name).unwrap().1.style;
        let ansi = |name| pick(name).colors.ansi.unwrap();
        assert_eq!(ansi("Basic"), ansi("Ocean"));
        assert_eq!(
            (ansi("Clear Dark")[4], ansi("Clear Light")[4]),
            (0x6d96b4, 0x5685a8)
        );
        assert_eq!(ansi("Clear Dark")[12], 0x67b5ed);
        assert!(!pick("Clear Dark").options.text.dynamic);
        assert!(pick("Homebrew").options.blink_cursor);
        assert_eq!(pick("Grass").options.text.bold_color, Some(0xffb03b));
        assert_eq!(pick("Red Sands").options.cursor, super::Cursor::Underline);
    }

    #[test]
    fn deleted_presets_stay_deleted_until_restored() {
        let mut settings = Settings::default();
        let base = Design::application(&settings);
        let profiles = &mut settings.terminal_profiles;
        let entries = profiles.entries(&base);
        profiles.insert("Mine".into(), Some(base.clone()));
        for (name, _) in &entries {
            profiles.remove_profile(name, &base);
        }
        let mut stored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(
            stored.terminal_profiles.entries(&base),
            [("Mine".to_string(), base.clone())]
        );
        stored.terminal_profiles.clear();
        assert_eq!(stored.terminal_profiles.entries(&base), entries);
    }

    #[test]
    fn preview_shows_every_ansi_slot_and_a_real_selection() {
        let sample = preview(&[0xdddddd; 16]);
        let screen = sample.screen();
        assert_eq!(sample_selection().text(screen), "README.md");
        for i in 0..16u16 {
            let cell = screen.cell(3 + i / 8, 6 + 4 * (i % 8)).unwrap();
            assert_eq!(cell.bgcolor(), Color::Idx(i as u8));
        }
        let row = screen.rows(0, 64).nth(2).unwrap();
        assert!(row.contains("-> != ==="));
        let bold = row.find("Bold").unwrap() as u16;
        assert!(screen.cell(2, bold).unwrap().bold());
        assert_eq!(screen.cursor_position().0, 5);
    }

    #[test]
    fn silver_and_solid_are_separate_presets_with_the_same_font_size() {
        let base = Design::application(&Settings::default());
        let choices = presets::choices(&base);
        let pick = |name: &str| choices.iter().find(|(n, _)| n == name).unwrap().1.clone();
        let gray = pick("Silver Aerogel");
        let pink = pick("Solid Colors");
        assert_eq!(gray.style.colors.background, Some(0x929292));
        assert_eq!(pink.style.colors.background, Some(0xffffff));
        assert_eq!(
            pink.style.options.surface(pink.style.colors).background,
            Some(0xf1d8dd)
        );
        assert_eq!(gray.size, base.size);
        assert_eq!(pink.size, base.size);
    }
}
