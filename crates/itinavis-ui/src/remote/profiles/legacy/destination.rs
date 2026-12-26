//! The same destination editor serves profile and command details. The
//! folder is fixed by the XML hierarchy. Editing only affects this preview.
use super::*;
use gpui_kit::{
    TestSupportExt,
    component::input::{InputState, TextareaState},
};
use itinavis_ui_components::{Input, Textarea};

pub(super) struct LegacyImportDestination {
    owner: WeakEntity<LegacyImportPreview>,
    entry: Entry,
    folder: String,
    name: Option<Entity<InputState>>,
    error: Option<&'static str>,
}

impl LegacyImportPreview {
    pub(super) fn destination(
        &self,
        entry: Entry,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<LegacyImportDestination> {
        let (group, name) = entry.destination(&self.plan);
        let owner = cx.weak_entity();
        let folder = if group.is_empty() {
            label("legacy.xml.root")
        } else {
            group.to_owned()
        };
        let name = entry
            .state(&self.plan)
            .selectable
            .then(|| cx.new(|cx| InputState::new(win, cx).default_value(name.to_owned())));
        cx.new(|_| LegacyImportDestination {
            owner,
            entry,
            folder,
            name,
            error: None,
        })
    }

    pub(super) fn review_command(&self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        let command = &self.plan.commands[i];
        let title = command.name.clone();
        let reason = command.reason;
        let destination = self.destination(Entry::Command(i), win, cx);
        let text = cx.new(|cx| {
            TextareaState::new(win, cx)
                .soft_wrap(false)
                .default_value(command.body.clone())
        });
        win.open_dialog(cx, move |dialog, win, cx| {
            crate::controls::import_dialog_layout(dialog, 0.06, win, cx)
                .title(label("legacy.review.title"))
                .width((win.viewport_size().width * 0.94).min(win.rem_size() * 46.))
                .child(div().text_sm().child(title.clone()))
                .when_some(reason, |d, key| d.child(div().text_sm().child(label(key))))
                .child(destination.clone())
                .child(
                    div().id("legacy-command-preview").test_support().child(
                        Textarea::new(&text)
                            .readonly(true)
                            .aria_label(label("command.title"))
                            .h((win.viewport_size().height * 0.36).min(win.rem_size() * 18.)),
                    ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("legacy.xml.commands_hint")),
                )
        });
    }
}

impl Render for LegacyImportDestination {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_sm()
            .child(format!(
                "{} · {}",
                label("legacy.xml.destination"),
                self.folder
            ))
            .when_some(self.name.as_ref(), |d, field| {
                let field = field.clone();
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().min_w_0().flex_1().child(
                                Input::new(&field)
                                    .id("legacy-name")
                                    .small()
                                    .aria_label(label("legacy.xml.new_name")),
                            ),
                        )
                        .child(
                            Button::new("legacy-rename")
                                .small()
                                .label(label("common.rename"))
                                .on_click(cx.listener(move |editor, _, win, cx| {
                                    let name = field.read(cx).value().trim().to_owned();
                                    let entry = editor.entry;
                                    let result = editor.owner.update(cx, |preview, cx| {
                                        preview.plan.rename(&preview.before, entry, &name)?;
                                        cx.notify();
                                        win.close_dialog(cx);
                                        if let Entry::Server(i) = entry
                                            && preview.plan.rows[i].reason.is_some()
                                        {
                                            preview.review(i, win, cx);
                                        }
                                        Ok(())
                                    });
                                    if let Ok(Err(key)) = result {
                                        editor.error = Some(key);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new("legacy-skip")
                                .small()
                                .label(label("legacy.xml.skip"))
                                .on_click(cx.listener(|editor, _, win, cx| {
                                    let _ = editor.owner.update(cx, |preview, cx| {
                                        preview.mark_entries([editor.entry], false, false, cx);
                                    });
                                    win.close_dialog(cx);
                                })),
                        ),
                )
            })
            .when_some(self.error, |d, key| {
                d.child(
                    div()
                        .id("legacy-name-error")
                        .test_support()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(label(key)),
                )
            })
    }
}
