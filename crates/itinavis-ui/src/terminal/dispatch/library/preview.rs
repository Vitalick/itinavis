use super::*;
use gpui_kit::component::tooltip::Tooltip;

impl Library {
    // Keep the title and run button fixed. Only the tree and the
    // read-only textarea share the remaining height and scroll independently.
    pub(super) fn command_preview(&self, panel: Div, key: &CommandKey, cx: &Context<Self>) -> Div {
        let title = key.caption(&key.name);
        let toggle_label = label(if self.show_preview {
            "snippet.hide_text"
        } else {
            "snippet.show_text"
        });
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
                    .when_some(
                        self.selection().and_then(|(_, cmd)| cmd.tooltip(&title)),
                        |d, tip| d.tooltip(move |win, cx| Tooltip::new(tip.clone()).build(win, cx)),
                    ),
            )
            .child(
                Button::new("snippet.toggle-preview")
                    .small()
                    .ghost()
                    .icon(crate::assets::IconName::Eye)
                    .selected(self.show_preview)
                    .toggled(self.show_preview)
                    .tooltip(toggle_label.clone())
                    .accessibility_label(toggle_label)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.show_preview = !s.show_preview;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("snippet.edit")
                    .small()
                    .ghost()
                    .icon(crate::assets::IconName::Pencil)
                    .tooltip(format!(
                        "{} · {}",
                        label("snippet.edit"),
                        itinavis::shortcut("Alt+Enter")
                    ))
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
            .when(self.show_preview, |panel| {
                panel.child(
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
            })
            .child(
                Button::new("snippet.run")
                    .small()
                    .w_full()
                    .icon(crate::assets::IconName::Play)
                    .label(label("snippet.run"))
                    .disabled(self.busy || no_tabs)
                    .primary()
                    .on_click(
                        cx.listener(|s, _, win, cx| s.use_selected(SavedAction::Run, win, cx)),
                    ),
            )
    }
}
