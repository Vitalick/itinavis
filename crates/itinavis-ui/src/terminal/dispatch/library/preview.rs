use super::*;
use gpui_kit::component::tooltip::Tooltip;

impl Library {
    // Keep the title and insertion controls fixed. Only the tree and the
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
        let unavailable = match owner.as_ref().map(|w| w.read(cx)) {
            Some(w) if !w.settings.command => Some("menu.requires.command"),
            Some(w) if w.command_insert_target(cx).is_some() => None,
            _ => Some("snippet.no_target"),
        };
        let needs_value = parameterized && self.variable.read(cx).value().is_empty();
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
                        cx.listener(|s, _, win, cx| s.edit_command(CommandEditor::Edit, win, cx)),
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
                        s.selected = None;
                        s.status = None;
                        win.focus(&s.filter.focus_handle(cx), cx);
                        cx.notify();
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
                Button::new("snippet.insert")
                    .small()
                    .w_full()
                    .label(label("snippet.insert"))
                    .disabled(self.busy || unavailable.is_some() || needs_value)
                    .tooltip(label(unavailable.unwrap_or("snippet.review")))
                    .primary()
                    .on_click(cx.listener(Self::insert)),
            )
    }
}
