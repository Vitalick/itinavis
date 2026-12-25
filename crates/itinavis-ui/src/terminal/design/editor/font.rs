use super::*;
use gpui_kit::component::{
    Icon, IndexPath,
    select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
};

#[derive(Clone)]
pub(super) struct FontFamily(Option<String>);

impl SelectItem for FontFamily {
    type Value = Option<String>;

    fn value(&self) -> &Self::Value {
        &self.0
    }

    fn title(&self) -> SharedString {
        self.0
            .clone()
            .unwrap_or_else(|| label("terminal.options.default"))
            .into()
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let family = self.0.as_deref().unwrap_or(FONT);
        // Select measures its item content intrinsically, so a percentage
        // width alone would put every sample immediately after its own name.
        let title = self.title();
        row()
            .w(rems(23.))
            .max_w_full()
            .child(
                div()
                    .id("family-name")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(title.clone())
                    .tooltip(move |win, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(win, cx)
                    }),
            )
            .child(
                div()
                    .id(self.0.as_ref().map_or_else(
                        || SharedString::from("system-font-sample"),
                        |family| format!("font-sample-{family}").into(),
                    ))
                    .test_support()
                    .w(rems(10.))
                    .flex_shrink_0()
                    .font_family(family.to_owned())
                    .whitespace_nowrap()
                    .child(FONT_SAMPLE),
            )
    }
}

pub(super) type FontPicker = Entity<SelectState<SearchableVec<FontFamily>>>;

impl Editor {
    pub(super) fn new_font_picker(
        &self,
        installed: Vec<String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> FontPicker {
        let fonts: Vec<_> = std::iter::once(FontFamily(None))
            .chain(installed.into_iter().map(|name| FontFamily(Some(name))))
            .collect();
        let selected = fonts.iter().position(|font| font.0 == self.current.family);
        let picker = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(fonts),
                selected.map(IndexPath::new),
                win,
                cx,
            )
            .searchable(true)
        });
        cx.subscribe(&picker, |editor, _, event, cx| {
            // None inside the selected item means the system font. Filtering,
            // cancelling and a list with no selection never modify the draft.
            if let SelectEvent::Confirm(Some(family)) = event {
                editor.current.family.clone_from(family);
                editor.error = None;
                cx.notify();
            }
        })
        .detach();
        picker
    }

    pub(super) fn sync_font_picker(&self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = &self.font_picker {
            picker.update(cx, |state, cx| {
                state.set_selected_value(&self.current.family, win, cx);
                cx.notify();
            });
        }
    }

    fn open_font_panel(&mut self, _: &ClickEvent, win: &mut Window, cx: &mut Context<Self>) {
        self.font_panel = None;
        let (tx, rx) = async_channel::unbounded();
        self.font_panel = font_panel::open(&self.current, tx);
        if self.font_panel.is_none() {
            self.error = Some("terminal.design.panel_error");
            cx.notify();
            return;
        }
        cx.spawn_in(win, async move |owner, cx| {
            while let Ok(choice) = rx.recv().await {
                if owner
                    .update_in(cx, |e, win, cx| {
                        let mut face = e.current.style.face;
                        face.weight = choice.weight;
                        face.italic = choice.italic;
                        if Appearance::resolve(Some(&choice.family), face, cx).is_none() {
                            e.error = Some("terminal.design.fixed");
                            cx.notify();
                            return;
                        }
                        e.current.family = Some(choice.family);
                        e.sync_font_picker(win, cx);
                        e.current.style.face = face;
                        e.current.size = choice.size;
                        e.error = None;
                        e.numbers[0]
                            .update(cx, |n, cx| n.set_value(choice.size.to_string(), win, cx));
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn font_editor(&self, cx: &Context<Self>) -> Div {
        let picker = self
            .font_picker
            .as_ref()
            .expect("Font tab creates its picker on entry");
        let family = itinavis_ui_components::field_style(Select::new(picker), cx)
            .id("design-family")
            .accessibility_id("design-family")
            .small()
            .menu_width(rems(27.))
            .menu_max_h(rems(16.))
            .search_placeholder(label("terminal.design.font_search"))
            .placeholder(self.current.family.clone().unwrap_or_default())
            .accessibility_label(label("terminal.options.font"))
            .empty(|_, cx| {
                div()
                    .id("design-font-empty")
                    .test_support()
                    .p_3()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("terminal.design.font_empty"))
            });
        let owner = cx.weak_entity();
        let face = self.current.style.face;
        let weights = [
            (300, "terminal.design.light"),
            (400, "terminal.design.regular"),
            (500, "terminal.design.medium"),
            (600, "terminal.design.semibold"),
            (700, "terminal.design.bold"),
        ];
        let weight = Button::new("design-weight")
            .small()
            .dropdown_caret(true)
            .accessibility_label(label("terminal.design.weight"))
            .label(
                weights
                    .iter()
                    .find(|(w, _)| *w == face.weight)
                    .map(|(_, key)| label(key))
                    .unwrap_or_else(|| face.weight.to_string()),
            )
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                for (w, key) in weights {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label(key))
                            .checked(w == face.weight)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |e, cx| {
                                    e.current.style.face.weight = w;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

        let font = group("terminal.options.font", cx)
            .child(
                row()
                    .flex_wrap()
                    .child(div().flex_1().min_w(rems(11.)).child(family))
                    .when(font_panel::AVAILABLE, |d| {
                        d.child(
                            Button::new("terminal.design.change")
                                .small()
                                .label(label("terminal.design.change"))
                                .on_click(cx.listener(Self::open_font_panel)),
                        )
                    }),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(row().child(label("terminal.design.weight")).child(weight))
                    .child(
                        row()
                            .child(label("terminal.font_size.title"))
                            .child(self.number(0, "terminal.font_size.title", cx))
                            .child(label("terminal.font_size.unit")),
                    )
                    .child(
                        Button::new("terminal.font_size.restore")
                            .small()
                            .ghost()
                            .label(label("terminal.font_size.restore"))
                            .on_click(cx.listener(|e, _, win, cx| {
                                e.current.size = FontSize::system_default();
                                e.numbers[0].update(cx, |n, cx| {
                                    n.set_value(e.current.size.to_string(), win, cx)
                                });
                                cx.notify();
                            })),
                    ),
            );
        type FaceField = fn(&mut Face) -> &mut bool;
        let fields: [(&str, assets::IconName, FaceField); 3] = [
            ("terminal.design.italic", assets::IconName::Italic, |f| {
                &mut f.italic
            }),
            (
                "terminal.design.underline",
                assets::IconName::Underline,
                |f| &mut f.underline,
            ),
            (
                "terminal.design.strike",
                assets::IconName::Strikethrough,
                |f| &mut f.strike,
            ),
        ];
        let mut displayed = face;
        let shapes = fields.map(|(key, icon, field)| {
            let checked = *field(&mut displayed);
            Button::new(key)
                .small()
                .icon(icon)
                .label(label(key))
                .accessibility_label(label(key))
                .selected(checked)
                .toggled(checked)
                .child(
                    Icon::new(IconName::Check)
                        .xsmall()
                        .when(!checked, |i| i.invisible()),
                )
                .on_click(cx.listener(move |e, _, _, cx| {
                    let enabled = field(&mut e.current.style.face);
                    *enabled = !*enabled;
                    cx.notify();
                }))
        });
        let styles = group("terminal.design.style", cx)
            .child(row().flex_wrap().children(shapes))
            .child(self.check("terminal.design.smooth", |o| &mut o.smooth, cx));
        let spacing = group("terminal.design.spacing", cx).children(
            [
                (1, "terminal.design.characters"),
                (2, "terminal.design.lines"),
            ]
            .map(|(index, key)| {
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(label(key))
                    .child(self.number(index, key, cx))
            }),
        );
        column().gap_4().child(font).child(styles).child(spacing)
    }
}

#[cfg(test)]
mod tests {
    use super::{Design, Editor, Scope, Settings, label};
    use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};

    #[gpui_kit::test]
    async fn font_search_keeps_the_committed_value_until_confirmation(cx: &mut TestAppContext) {
        let (window, editor) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, |win, cx| {
                    cx.new(|cx| {
                        let settings = Settings::default();
                        let design = Design::application(&settings);
                        let mut editor = Editor::new(design, &settings, Scope::Settings, win, cx);
                        editor.font_picker = Some(editor.new_font_picker(
                            vec!["First Mono".into(), "Second Mono".into()],
                            win,
                            cx,
                        ));
                        editor.show_font(win, cx);
                        editor
                    })
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(880.), px(760.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("design-family", cx);
            win.render_frame(cx);
            let a = win.find("font-sample-First Mono");
            let b = win.find("font-sample-Second Mono");
            assert!(a.visible() && b.visible());
            assert_eq!(a.bounds().left(), b.bounds().left());
            win.input("zzzzz", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("design-font-empty").visible());
            assert_eq!(editor.read(cx).snapshot().0.family, None);
            win.press("secondary-a", cx);
            win.press("backspace", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("font-sample-First Mono").visible());
            assert_eq!(editor.read(cx).snapshot().0.family, None);
            win.input("eCON", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("font-sample-Second Mono").visible());
            assert!(win.try_find("font-sample-First Mono").is_none());
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(
                editor.read(cx).snapshot().0.family.as_deref(),
                Some("Second Mono")
            );
            assert_eq!(win.find("design-family").value(), Some("Second Mono"));
            win.click("design-family", cx);
            win.input("first", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.press("escape", cx);
            win.render_frame(cx);
            assert_eq!(
                editor.read(cx).snapshot().0.family.as_deref(),
                Some("Second Mono")
            );
            assert_eq!(win.find("design-family").focused(), Some(true));
            win.click("design-family", cx);
            win.render_frame(cx);
            win.click("system-font-sample", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(editor.read(cx).snapshot().0.family, None);
            assert_eq!(
                win.find("design-family").value(),
                Some(label("terminal.options.default").as_str())
            );
        })
        .unwrap();
    }
}
