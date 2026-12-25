use super::*;
use gpui_kit::component::tooltip::Tooltip;

impl Library {
    // Keep the title and run button fixed. Only the tree and the
    // read-only textarea share the remaining height and scroll independently.
    pub(super) fn command_preview(
        &self,
        panel: Div,
        key: &CommandKey,
        command: &Command,
        cx: &Context<Self>,
    ) -> Div {
        let title = key.caption(&key.name);
        let parameterized = command.body().contains(PARAMETER);
        let owner = self.owner.upgrade();
        let no_tabs = owner.is_none_or(|w| w.read(cx).files.is_empty());
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .child(
                div()
                    .id("snippet.title")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .aria_label(title.clone())
                    .child(title.clone())
                    .tooltip(move |win, cx| Tooltip::new(title.clone()).build(win, cx)),
            )
            .child(
                Button::new("snippet.edit")
                    .small()
                    .ghost()
                    .icon(crate::assets::IconName::Pencil)
                    .tooltip(label("snippet.edit"))
                    .accessibility_label(label("snippet.edit"))
                    .disabled(self.busy)
                    .on_click(
                        cx.listener(|s, _, win, cx| s.edit_command(s.selected.clone(), win, cx)),
                    ),
            )
            .child(
                Button::new("snippet.back")
                    .small()
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip(label("snippet.back"))
                    .accessibility_label(label("snippet.back"))
                    .on_click(cx.listener(|s, _, win, cx| {
                        s.back_to_list(cx);
                        win.focus(&s.filter.focus_handle(cx), cx);
                    })),
            );
        panel
            .child(header)
            .child(
                div()
                    .id("snippet.preview")
                    .test_support()
                    .min_h_0()
                    .flex_1()
                    .max_h(rems(12.))
                    .font_family(FONT)
                    .child(
                        Textarea::new(&self.preview)
                            .readonly(true)
                            .small()
                            .h(relative(1.))
                            .aria_label(label("command.title")),
                    ),
            )
            .when(parameterized, |panel| {
                panel
                    .when_some(command.prompt(), |panel, prompt| {
                        let prompt = prompt.to_owned();
                        panel.child(
                            div()
                                .id("snippet.prompt-label")
                                .test_support()
                                .flex_shrink_0()
                                .text_xs()
                                .truncate()
                                .aria_label(prompt.clone())
                                .child(prompt.clone())
                                .tooltip(move |win, cx| {
                                    Tooltip::new(prompt.clone()).build(win, cx)
                                }),
                        )
                    })
                    .child(
                        Input::new(&self.variable)
                            .id("snippet.value")
                            .small()
                            .aria_label(
                                command
                                    .prompt()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| label("snippet.param")),
                            ),
                    )
            })
            .child(
                Button::new("snippet.run")
                    .small()
                    .w_full()
                    .icon(crate::assets::IconName::Play)
                    .label(label("snippet.run"))
                    .disabled(self.busy || no_tabs)
                    .primary()
                    .on_click(cx.listener(|s, _, win, cx| s.run_selected(win, cx))),
            )
    }
}
