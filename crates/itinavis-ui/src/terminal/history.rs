use super::*;
use crate::controls::Checkbox;
use itinavis_terminal::history::{History, Hit, Query};

#[derive(Default)]
pub(super) struct Search {
    query: Query,
    hit: Option<Hit>,
    task: Option<Task<()>>,
}

struct HistorySearchForm {
    input: Entity<InputState>,
    pattern: bool,
    case_sensitive: bool,
}

impl Render for HistorySearchForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                Input::new(&self.input)
                    .id("history-query")
                    .cleanable(true)
                    .aria_label(label("terminal.history.find")),
            )
            .child(
                Checkbox::new("term-regex")
                    .label(label("terminal.history.pattern"))
                    .checked(self.pattern)
                    .on_change(cx.listener(|f, on, _, cx| {
                        f.pattern = *on;
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("term-case")
                    .label(label("terminal.history.case"))
                    .checked(self.case_sensitive)
                    .on_change(cx.listener(|f, on, _, cx| {
                        f.case_sensitive = *on;
                        cx.notify();
                    })),
            )
            .child(label("terminal.history.find_hint"))
    }
}

impl Shell {
    pub(super) fn find_dialog(&self, win: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let query = &self.search.query;
        let input = cx.new(|cx| InputState::new(win, cx).default_value(query.text.clone()));
        let form = cx.new(|_| HistorySearchForm {
            input: input.clone(),
            pattern: query.pattern,
            case_sensitive: query.case_sensitive,
        });
        let owner = cx.weak_entity();
        let epoch = self.epoch;
        win.open_alert_dialog(cx, move |d, _, _| {
            let form = form.clone();
            let owner = owner.clone();
            d.confirm()
                .title(label("terminal.history.find"))
                .footer(commands::buttons("common.find"))
                .child(form.clone())
                .on_ok(move |_, _, cx| {
                    let f = form.read(cx);
                    let text = f.input.read(cx).value().to_string();
                    if text.is_empty() {
                        return false;
                    }
                    let query = Query {
                        text,
                        pattern: f.pattern,
                        case_sensitive: f.case_sensitive,
                    };
                    let _ = owner.update(cx, |s, cx| {
                        if s.locked() || s.epoch != epoch {
                            return;
                        }
                        s.search = Search {
                            query,
                            ..Default::default()
                        };
                        s.find_again(true, cx);
                    });
                    true
                })
        });
        win.on_next_frame(move |win, cx| input.update(cx, |f, cx| f.focus(win, cx)));
    }

    pub(super) fn find_again(&mut self, backward: bool, cx: &mut Context<Self>) {
        if self.locked() || self.search.query.text.is_empty() {
            return;
        }
        let history = History::capture(self.parser.screen_mut());
        let query = self.search.query.clone();
        let previous = self.search.hit.clone();
        let job =
            cx.background_spawn(async move { history.find(&query, previous.as_ref(), backward) });
        self.search.task = Some(cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |s, cx| {
                if s.locked() {
                    return;
                }
                s.error = match result {
                    Ok(Some(hit)) => {
                        s.pointer.selected = hit.select(s.parser.screen_mut());
                        s.search.hit = Some(hit);
                        s.pointer
                            .selected
                            .is_none()
                            .then(|| label("terminal.history.stale"))
                    }
                    Ok(None) => Some(label("terminal.history.no_match")),
                    Err(error) => Some(error.to_string()),
                };
                cx.notify();
            });
        }));
    }

    fn copy_history(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let history = History::capture(self.parser.screen_mut());
        cx.write_to_clipboard(ClipboardItem::new_string(history.text()));
    }

    pub(super) fn clear_history(&mut self, cx: &mut Context<Self>) {
        if self.locked() || self.parser.screen().alternate_screen() {
            return;
        }
        // Preserve the live screen, cursor, bracketed paste and input modes.
        self.parser.screen_mut().set_scrollback(0);
        let state = self.parser.screen().state_formatted();
        let (rows, cols) = self.parser.screen().size();
        let directory = std::mem::take(self.parser.callbacks_mut());
        self.parser = vt100::Parser::new_with_callbacks(rows, cols, self.scrollback, directory);
        self.parser.process(&state);
        self.display.invalidate();
        self.search = Search::default();
        self.pointer.selected = None;
        cx.notify();
    }

    pub(super) fn history_menu(
        menu: gpui_kit::component::menu::PopupMenu,
        owner: &WeakEntity<Self>,
        alternate: bool,
    ) -> gpui_kit::component::menu::PopupMenu {
        let find = owner.clone();
        let copy = owner.clone();
        let clear = owner.clone();
        menu.separator()
            .item(
                shortcut_item("terminal.history.find", "Ctrl+Shift+H").on_click(
                    move |_, win, cx| {
                        let _ = find.update(cx, |s, cx| s.find_dialog(win, cx));
                    },
                ),
            )
            .item(
                PopupMenuItem::new(label("terminal.history.copy")).on_click(move |_, _, cx| {
                    let _ = copy.update(cx, |s, cx| s.copy_history(cx));
                }),
            )
            .item(
                PopupMenuItem::new(label("terminal.history.clear"))
                    .disabled(alternate)
                    .on_click(move |_, _, cx| {
                        let _ = clear.update(cx, |s, cx| s.clear_history(cx));
                    }),
            )
    }
}
