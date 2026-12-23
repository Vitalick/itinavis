use super::*;

impl Editor {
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
        let owner = cx.weak_entity();
        let current = self.current.family.clone();
        let family = Button::new("design-family")
            .small()
            .dropdown_caret(true)
            .label(
                current
                    .clone()
                    .unwrap_or_else(|| label("terminal.options.default")),
            )
            .accessibility_label(label("terminal.options.font"))
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut m, win, cx| {
                for name in
                    std::iter::once(None).chain(Appearance::installed(cx).into_iter().map(Some))
                {
                    let owner = owner.clone();
                    let title = name
                        .clone()
                        .unwrap_or_else(|| label("terminal.options.default"));
                    m = m.item(PopupMenuItem::new(title).checked(name == current).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |e, cx| {
                                e.current.family.clone_from(&name);
                                e.error = None;
                                cx.notify();
                            });
                        },
                    ));
                }
                m.scrollable(true).max_h(win.viewport_size().height * 0.55)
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

        let font =
            group("terminal.options.font", cx)
                .child(row().flex_wrap().child(family).child(weight).when(
                    font_panel::AVAILABLE,
                    |d| {
                        d.child(
                            Button::new("terminal.design.change")
                                .small()
                                .label(label("terminal.design.change"))
                                .on_click(cx.listener(Self::open_font_panel)),
                        )
                    },
                ))
                .child(
                    row()
                        .flex_wrap()
                        .child(label("terminal.font_size.title"))
                        .child(self.number(0, "terminal.font_size.title"))
                        .child(label("terminal.font_size.unit"))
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
        let fields: [(&str, FaceField); 3] = [
            ("terminal.design.italic", |f| &mut f.italic),
            ("terminal.design.underline", |f| &mut f.underline),
            ("terminal.design.strike", |f| &mut f.strike),
        ];
        let shapes = fields.map(|(key, field)| {
            Checkbox::new(key)
                .label(label(key))
                .checked(*field(&mut self.current.style.face.clone()))
                .on_change(cx.listener(move |e, v, _, cx| {
                    *field(&mut e.current.style.face) = *v;
                    cx.notify();
                }))
        });
        let styles = group("terminal.design.style", cx)
            .child(row().gap_3().flex_wrap().children(shapes))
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
                    .child(self.number(index, key))
            }),
        );
        column().gap_3().child(font).child(styles).child(spacing)
    }
}
