use super::*;
use gpui_kit::base::actions::{Cancel, Confirm};
use gpui_kit::component::{dialog::DialogFooter, input::TextareaState};
use itinavis_ui_components::Textarea;

impl Shell {
    pub(super) fn paste(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.closed || self.locked() {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|clip| clip.text()) else {
            return;
        };
        let text = clipboard_text(&text);
        if text.is_empty() {
            return;
        }
        win.focus(&self.focus, cx);
        // A trailing newline can execute even a single command.
        if !text.contains('\n') {
            self.send_paste(&text, cx);
            return;
        }

        let editor = cx.new(|cx| TextareaState::new(win, cx).rows(8).default_value(text));
        let owner = cx.weak_entity();
        let epoch = self.epoch;
        let title = self.title.clone();
        let paste = cx.focus_handle().tab_stop(true);
        let focus = paste.clone();
        win.open_alert_dialog(cx, move |dialog, win, cx| {
            let cancel = focus.clone();
            let accept = focus.clone();
            let owner = owner.clone();
            let draft = editor.clone();
            let height = (win.viewport_size().height * 0.39).min(win.rem_size() * 18.);
            dialog
                .confirm()
                .title(label("terminal.paste.title"))
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 42.))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.clone()),
                )
                .child(
                    div()
                        .id("paste-editor")
                        .test_support()
                        .font_family(FONT)
                        .child(
                            Textarea::new(&editor)
                                .h(height)
                                .aria_label(label("terminal.paste.text")),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("terminal.paste.confirm")),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("cancel")
                                .label(label("common.cancel"))
                                .on_click(move |_, win, cx| {
                                    cancel.dispatch_action(&Cancel, win, cx)
                                }),
                        )
                        .child(
                            Button::new("ok")
                                .primary()
                                .label(label("terminal.paste.title"))
                                .track_focus(&accept)
                                .on_click(move |_, win, cx| {
                                    accept.dispatch_action(&Confirm { secondary: false }, win, cx)
                                }),
                        ),
                )
                .on_ok(move |_, _, cx| {
                    let field = draft.read(cx);
                    if field.is_composing() {
                        return false;
                    }
                    // Edits can include another paste. Filter the final contents too.
                    let text = clipboard_text(&field.value());
                    let _ = owner.update(cx, |s, cx| {
                        if s.epoch == epoch {
                            s.send_paste(&text, cx);
                        }
                    });
                    true
                })
        });
        paste.focus(win, cx);
    }

    fn send_paste(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.closed || self.locked() || text.is_empty() {
            return;
        }
        let text = if self.parser.screen().bracketed_paste() {
            format!("\x1b[200~{text}\x1b[201~")
        } else {
            text.replace('\n', "\r")
        };
        self.send(text.into_bytes(), cx);
    }
}
